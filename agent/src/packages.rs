use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::BufRead;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use tokio::process::Command;
use updater_link::{Package, Packages, Plan, Selection, now, package_name};
use uuid::Uuid;

const UPGRADE: &[&str] = &["--with-new-pkgs", "--no-remove", "upgrade"];
const INVALID: &str = "APT-Paketplan nicht eindeutig. Bitte lokal prüfen.";
const MAX_PLAN: usize = 192 * 1024;
const MAX_MATCHES: usize = 50;

pub fn release_info(key: &str) -> Result<String> {
    let file = fs::read_to_string("/etc/os-release")?;
    file.lines()
        .filter_map(|line| line.split_once('='))
        .find(|(name, _)| *name == key)
        .map(|(_, value)| value.trim_matches(['"', '\'']).to_owned())
        .context("Debian-Version nicht erkennbar.")
}

fn command(program: &str) -> Command {
    let mut command = Command::new(program);
    command
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .env("HOME", "/root")
        .env("LC_ALL", "C")
        .env("DEBIAN_FRONTEND", "noninteractive")
        .env("NEEDRESTART_MODE", "l")
        .stdin(Stdio::null());
    command
}

async fn run(command: &mut Command, failure: &str) -> Result<String> {
    let output = command
        .output()
        .await
        .context("Paketwerkzeug konnte nicht gestartet werden.")?;
    if !output.status.success() {
        // APT's raw output can contain private repository URLs and credentials.
        let err = String::from_utf8_lossy(&output.stderr);
        if err.contains("Could not get lock") || err.contains("Unable to acquire") {
            bail!("Paketverwaltung belegt. Später erneut suchen.");
        }
        if err.contains("Packages need to be removed") {
            bail!("APT verlangt Paketentfernungen. Bitte lokal prüfen.");
        }
        bail!("{failure}");
    }
    String::from_utf8(output.stdout).context(INVALID)
}

async fn audit() -> Result<()> {
    let message = "dpkg meldet Probleme. Auf dem Gast mit dpkg --audit prüfen.";
    ensure!(
        run(command("dpkg").arg("--audit"), message)
            .await?
            .trim()
            .is_empty(),
        message
    );
    Ok(())
}

pub async fn refresh() -> Result<()> {
    ensure!(
        release_info("ID")? == "debian",
        "Nur Debian-Gäste werden unterstützt."
    );
    let codename = release_info("VERSION_CODENAME")?;
    ensure!(
        matches!(codename.as_str(), "bookworm" | "trixie"),
        "Debian 12 oder 13 erforderlich."
    );
    audit().await?;
    run(
        command("apt-get")
            .args([
                "update",
                "--error-on=any",
                "-o",
                "Acquire::Retries=1",
                "-o",
                "Acquire::http::Timeout=30",
                "-o",
                "Acquire::AllowReleaseInfoChange::Codename=false",
            ])
            .stdout(Stdio::null()),
        "Paketquellen nicht aktualisiert. Auf dem Gast apt-get update prüfen.",
    )
    .await?;
    let indexes = run(
        command("apt-get").args([
            "indextargets",
            "--format",
            "$(IDENTIFIER)|$(RELEASE)|$(CODENAME)|$(SITE)|$(ORIGIN)|$(SUITE)",
        ]),
        "Paketquellen nicht lesbar.",
    )
    .await?;
    check_sources(&indexes, &codename)
}

// Inspect APT's effective indexes, including deb822 and legacy sources. Never
// follow a moving release name or install from another Debian release.
fn check_sources(indexes: &str, codename: &str) -> Result<()> {
    let mut found = false;
    for line in indexes.lines().filter_map(|l| l.strip_prefix("Packages|")) {
        // RELEASE is the configured source, not SUITE (e.g. "oldstable").
        let mut fields = line.splitn(3, '|');
        let release = fields.next().context(INVALID)?;
        let name = fields.next().context(INVALID)?;
        // Docker CE publishes Suite but no Codename. Keep the exception
        // specific to Docker's Debian archive and this guest's fixed release.
        if release == codename
            && name == "$(CODENAME)"
            && fields.next().is_some_and(|source| {
                source.strip_prefix("https://download.docker.com/linux/debian|Docker|")
                    == Some(codename)
            })
        {
            continue;
        }
        let allowed = |s: &str| {
            matches!(
                s.strip_prefix(codename),
                Some("" | "-updates" | "-security" | "-backports")
            )
        };
        ensure!(
            allowed(release) && allowed(name),
            "Fremde oder wechselnde Paketquelle. Nur Quellen für {codename} mit festem Codenamen verwenden."
        );
        found = true;
    }
    ensure!(found, "Keine aktiven Debian-Paketquellen gefunden.");
    Ok(())
}

pub async fn installed() -> Result<Vec<String>> {
    let output = run(
        command("dpkg-query").args(["-W", "-f=${Package} ${db:Status-Status}\\n"]),
        "Paketbestand nicht lesbar.",
    )
    .await?;
    let mut names: Vec<_> = output
        .lines()
        .filter_map(|line| line.strip_suffix(" installed"))
        .filter(|name| package_name(name))
        .map(str::to_owned)
        .collect();
    names.sort_unstable();
    names.dedup();
    Ok(names)
}

pub async fn search(prefix: &str) -> Result<Vec<String>> {
    ensure!(package_name(prefix), INVALID);
    let mut cache = command("apt-cache");
    cache.kill_on_drop(true).args(["pkgnames", prefix]);
    let output = tokio::time::timeout(
        Duration::from_secs(5),
        run(&mut cache, "APT-Suche fehlgeschlagen."),
    )
    .await??;
    let mut matches: Vec<_> = output
        .lines()
        .filter(|name| name.starts_with(prefix) && package_name(name))
        .map(str::to_owned)
        .collect();
    matches.sort_unstable();
    matches.dedup();
    matches.truncate(MAX_MATCHES);
    Ok(matches)
}

pub enum Operation {
    Full,
    Selected(Vec<String>),
    Add(String),
}

impl Operation {
    fn arguments<'a>(&self, apt: &'a mut Command) -> &'a mut Command {
        match self {
            Self::Full => apt.args(UPGRADE),
            // Explicit install requests can turn auto dependencies into
            // manual ones. Mark-Auto preserves existing flags on upgrades.
            Self::Selected(names) => apt
                .args(["--only-upgrade", "--mark-auto", "--no-remove", "install"])
                .args(names),
            Self::Add(name) => apt.args(["--no-remove", "install", name]),
        }
    }

    pub async fn simulate(&self) -> Result<Plan> {
        if let Self::Add(name) = self {
            // apt-get can interpret a missing name as a pattern or a modifier.
            ensure!(
                search(name).await?.first() == Some(name),
                "Paket in den Paketquellen nicht gefunden."
            );
        }
        let holds = run(command("apt-mark").arg("showhold"), "Holds nicht lesbar.").await?;
        let simulation = run(
            self.arguments(command("apt-get").arg("--simulate")),
            "APT-Simulation fehlgeschlagen. Paket und Abhängigkeiten prüfen.",
        )
        .await?;
        let packages = parse(&simulation, &holds, matches!(self, Self::Full))?;
        ensure!(
            serde_json::to_vec(&packages)?.len() <= MAX_PLAN,
            "Paketplan zu groß. Gast lokal prüfen."
        );
        if let Self::Add(name) = self {
            ensure!(
                packages
                    .updates
                    .iter()
                    .any(|p| base(&p.name) == name && p.from.is_none()),
                "Paket bereits installiert oder nicht direkt installierbar."
            );
        }
        Ok(Plan {
            id: Uuid::new_v4(),
            checked: now(),
            packages,
        })
    }
}

fn base(name: &str) -> &str {
    name.split(':').next().unwrap_or(name)
}

fn identifier(p: &Package) -> String {
    format!("{}:{}", base(&p.name), p.arch)
}

pub async fn selected(full: &Plan, scope: &Selection) -> Result<Option<(Operation, Plan)>> {
    let wanted: Vec<_> = full
        .packages
        .updates
        .iter()
        .filter(|p| p.from.is_some() && scope.package(&p.name))
        .collect();
    if wanted.is_empty() {
        return Ok(None);
    }
    let operation = Operation::Selected(wanted.iter().map(|p| identifier(p)).collect());
    let plan = operation.simulate().await?;
    validate_selection(&wanted, &plan.packages.updates, scope)?;
    Ok(Some((operation, plan)))
}

fn validate_selection(wanted: &[&Package], actual: &[Package], scope: &Selection) -> Result<()> {
    // New dependencies are allowed. Never silently upgrade another installed
    // package or add a dependency that is explicitly excluded by this rule.
    let mut expected: HashMap<_, _> = wanted.iter().map(|p| (identifier(p), *p)).collect();
    for package in actual {
        if package.from.is_some() {
            ensure!(
                expected
                    .remove(&identifier(package))
                    .is_some_and(|p| p.from == package.from && p.to == package.to),
                "Zusätzliches oder abweichendes Upgrade für {} nötig. Paketauswahl prüfen.",
                package.name
            );
        } else if matches!(scope, Selection::Except(_)) {
            ensure!(
                scope.package(&package.name),
                "Ausgenommene Abhängigkeit {} nötig.",
                package.name
            );
        }
    }
    ensure!(
        expected.is_empty(),
        "APT kann die Auswahl nicht vollständig aktualisieren."
    );
    Ok(())
}

fn parse(text: &str, holds: &str, full: bool) -> Result<Packages> {
    let mut updates = Vec::new();
    let held: BTreeSet<_> = holds.split_whitespace().map(str::to_owned).collect();
    let mut kept = BTreeSet::new();
    let mut reading_kept = false;
    let mut summary = None;
    for line in text.lines() {
        if reading_kept && line.starts_with("  ") {
            kept.extend(line.split_whitespace().map(str::to_owned));
            continue;
        }
        reading_kept = line.ends_with("kept back:") || line.ends_with("deferred due to phasing:");
        ensure!(
            !line.starts_with("Remv ") && !line.starts_with("Purg "),
            "Paketentfernung blockiert."
        );
        if let Some((up, rest)) = line.split_once(" upgraded, ") {
            let (new, rest) = rest.split_once(" newly installed, ").context(INVALID)?;
            let skipped = rest
                .strip_prefix("0 to remove and ")
                .and_then(|s| s.strip_suffix(" not upgraded."))
                .context(INVALID)?;
            summary = Some((
                up.parse::<usize>()?,
                new.parse::<usize>()?,
                skipped.parse::<usize>()?,
            ));
        }
        if let Some(install) = line.strip_prefix("Inst ") {
            let (before, after) = install.split_once(" (").context(INVALID)?;
            let (name, from) = match before.split_once(" [") {
                Some((name, version)) => (
                    name,
                    Some(version.strip_suffix(']').context(INVALID)?.to_owned()),
                ),
                None => (before, None),
            };
            let to = after.split_whitespace().next().context(INVALID)?;
            let arch = after
                .split_once(" [")
                .and_then(|(_, s)| s.split_once("])"))
                .context(INVALID)?
                .0;
            ensure!(
                package_name(base(name))
                    && name.split_once(':').is_none_or(|(_, a)| a == arch)
                    && !arch.is_empty()
                    && arch.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'),
                INVALID
            );
            ensure!(
                !held.contains(base(name)) && !held.contains(&format!("{}:{arch}", base(name))),
                "Gehaltenes Paket im Updateplan. Bitte lokal prüfen."
            );
            updates.push(Package {
                name: name.to_owned(),
                arch: arch.to_owned(),
                from,
                to: to.to_owned(),
                security: after.contains("Debian-Security") || after.contains("-security/"),
            });
        }
    }
    let upgraded = updates.iter().filter(|p| p.from.is_some()).count();
    // `install` counts all other pending upgrades without listing them.
    ensure!(
        summary.is_some_and(|(up, new, skipped)| {
            up == upgraded && new == updates.len() - upgraded && (!full || skipped == kept.len())
        }),
        INVALID
    );
    updates.sort_by(|a, b| (&a.name, &a.arch).cmp(&(&b.name, &b.arch)));
    Ok(Packages {
        updates,
        kept: kept.difference(&held).cloned().collect(),
        held: held.into_iter().collect(),
    })
}

pub async fn install(operation: &Operation) -> Result<()> {
    run(
        operation
            .arguments(command("apt-get").args([
                "--assume-yes",
                "-o",
                "APT::Get::allow-Downgrades=false",
                "-o",
                "APT::Get::allow-Change-Held-Packages=false",
                "-o",
                "APT::Get::AllowUnauthenticated=false",
                "-o",
                "DPkg::Options::=--force-confold",
                "-o",
                "DPkg::Pre-Install-Pkgs::=/usr/local/sbin/updater-agent guard",
                "-o",
                "DPkg::Tools::options::/usr/local/sbin/updater-agent::Version=3",
            ]))
            .stdout(Stdio::null()),
        "Installation gestoppt. Paketplan und /var/log/apt/term.log auf dem Gast prüfen.",
    )
    .await?;
    Ok(())
}

/// Check the actual transaction under APT's lock, not just its simulation.
/// See apt.conf(5), DPkg::Pre-Install-Pkgs, protocol version 3.
pub fn guard(input: impl BufRead, approved: &[Package]) -> Result<()> {
    let mut lines = input.lines();
    ensure!(
        lines.next().transpose()?.as_deref() == Some("VERSION 3"),
        INVALID
    );
    loop {
        if lines.next().context(INVALID)??.is_empty() {
            break;
        }
    }
    let mut remaining: HashMap<_, _> = approved
        .iter()
        .map(|p| {
            let name = p.name.split(':').next().unwrap_or(&p.name);
            (
                format!("{name}:{}", p.arch),
                (p.from.as_deref().unwrap_or("-"), p.to.as_str()),
            )
        })
        .collect();
    ensure!(
        !remaining.is_empty() && remaining.len() == approved.len(),
        INVALID
    );
    for line in lines {
        let line = line?;
        let fields: Vec<_> = line.split_whitespace().collect();
        let [name, old, _, _, direction, new, arch, _, action] = fields.as_slice() else {
            bail!(INVALID);
        };
        if *action == "**CONFIGURE**" {
            continue;
        }
        ensure!(
            *direction == "<"
                && action.ends_with(".deb")
                && remaining.remove(&format!("{name}:{arch}")) == Some((*old, *new)),
            INVALID
        );
    }
    ensure!(remaining.is_empty(), INVALID);
    Ok(())
}

pub async fn verify(expected: &[Package]) -> Result<()> {
    audit().await?;
    let output = run(
        command("dpkg-query").args([
            "-W",
            "-f=${Package}:${Architecture} ${Version} ${db:Status-Status}\\n",
        ]),
        "Installation nicht verifizierbar. Gast lokal prüfen.",
    )
    .await?;
    let installed: HashSet<_> = output.lines().collect();
    for p in expected {
        let name = p.name.split(':').next().unwrap_or(&p.name);
        let entry = format!("{name}:{} {} installed", p.arch, p.to);
        ensure!(
            installed.contains(entry.as_str()),
            "Zielversion von {name} nicht bestätigt. Bitte lokal prüfen."
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIMULATION: &str = "The following packages have been kept back:
  app held
1 upgraded, 1 newly installed, 0 to remove and 2 not upgraded.
Inst dep (1.2 Debian:12.0/oldstable [all])
Inst libx:amd64 [1:1.0] (1:1.1 Debian-Security:12/oldstable-security [amd64])
Conf dep (1.2 Debian:12.0/oldstable [all])";
    const TRANSACTION: &str = "VERSION 3\nkey=value\n\n\
dep - - none < 1.2 all foreign /cache/dep_1.2_all.deb\n\
libx 1:1.0 amd64 same < 1:1.1 amd64 same /cache/libx.deb\n\
dep - - none < 1.2 all foreign **CONFIGURE**\n";

    #[test]
    fn simulation_splits_new_dependencies_holds_and_kept_back() {
        let plan = parse(SIMULATION, "held\n", true).unwrap();
        assert_eq!(plan.held, ["held"]);
        assert_eq!(plan.kept, ["app"]);
        assert!(plan.updates[0].from.is_none());
        assert_eq!(plan.updates[1].from.as_deref(), Some("1:1.0"));
        assert!(plan.updates[1].security);
    }

    #[test]
    fn unexpected_apt_output_is_not_a_clean_bill_of_health() {
        for invalid in [
            "",
            "Remv dep",
            "1 upgraded, 0 newly installed, 0 to remove and 0 not upgraded.",
        ] {
            assert!(parse(invalid, "", true).is_err());
        }
        assert!(parse(SIMULATION, "dep", true).is_err());
        assert!(parse(&format!("{SIMULATION}\nRemv foo"), "held", true).is_err());
    }

    #[test]
    fn guard_refuses_changed_versions_downgrades_removals_and_extra_packages() {
        let approved = parse(SIMULATION, "held", true).unwrap().updates;
        guard(TRANSACTION.as_bytes(), &approved).unwrap();
        for change in [
            TRANSACTION.replace("1:1.1", "1:1.2"),
            TRANSACTION.replace(" < ", " > "),
            TRANSACTION.replace("/cache/libx.deb", "**REMOVE**"),
            TRANSACTION.replace("amd64", "arm64"),
            format!("{TRANSACTION}x - - none < 1 all none /cache/x.deb\n"),
            "VERSION 3\n\n".into(),
        ] {
            assert!(guard(change.as_bytes(), &approved).is_err());
        }
    }

    #[test]
    fn partial_upgrade_allows_new_dependencies_but_not_other_upgrades_or_exclusions() {
        let simulation = SIMULATION.replace("  app held", "");
        assert!(parse(&simulation, "", true).is_err());
        assert!(parse(&simulation, "libx", false).is_err());
        assert!(parse(&simulation, "libx:amd64", false).is_err());
        let list = parse(&simulation, "", false).unwrap().updates;
        let wanted = [&list[1]];
        let only = Selection::Only(["libx".into()].into());
        validate_selection(&wanted, &list, &only).unwrap();
        assert!(
            validate_selection(&wanted, &list, &Selection::Except(["dep".into()].into())).is_err()
        );
        assert!(validate_selection(&wanted, &[], &only).is_err());
        let mut extra = list.clone();
        extra[0].from = Some("1.0".into());
        assert!(validate_selection(&wanted, &extra, &only).is_err());
        extra[1].to = "9".into();
        assert!(validate_selection(&wanted, &extra[1..], &only).is_err());
    }

    #[test]
    fn moving_and_mixed_releases_are_rejected() {
        let base = "Packages|bookworm|bookworm\nPackages|bookworm-security|bookworm-security\nPackages|bookworm-updates|bookworm-updates";
        check_sources(base, "bookworm").unwrap();
        check_sources(&base.replace("bookworm", "trixie"), "trixie").unwrap();
        for extra in [
            "stable|bookworm",
            "bookworm|trixie",
            "testing|testing",
            "bookworm|",
        ] {
            assert!(check_sources(&format!("{base}\nPackages|{extra}"), "bookworm").is_err());
        }
        assert!(check_sources("", "bookworm").is_err());
    }

    #[test]
    fn docker_archive_requires_matching_site_release_suite_and_a_debian_source() {
        let debian = "Packages|bookworm|bookworm|https://deb.debian.org/debian|Debian|oldstable";
        let docker = "Packages|bookworm|$(CODENAME)|https://download.docker.com/linux/debian|Docker|bookworm";
        check_sources(&format!("{debian}\n{docker}"), "bookworm").unwrap();
        assert!(check_sources(docker, "bookworm").is_err());
        for invalid in [
            docker.replace("download.docker.com", "example.org"),
            docker.replacen("bookworm", "stable", 1),
            docker.replace("Docker|bookworm", "Docker|trixie"),
            docker.replace("Docker", "Other"),
        ] {
            assert!(check_sources(&format!("{debian}\n{invalid}"), "bookworm").is_err());
        }
    }
}
