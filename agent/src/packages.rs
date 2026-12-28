mod platform;
mod removals;

use std::collections::{BTreeSet, HashMap};
use std::io::BufRead;
use std::process::{Output, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use tokio::process::{Child, Command};
use updater_link::{AptMethod, Package, Packages, Plan, Selection, now, package_name};
use uuid::Uuid;

pub use platform::Platform;

const INVALID: &str = "APT-Paketplan nicht eindeutig. Bitte lokal prüfen.";
const MAX_PLAN: usize = 192 * 1024;
const MAX_MATCHES: usize = 50;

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
    check_output(output, failure)
}

fn check_output(output: Output, failure: &str) -> Result<String> {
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

pub async fn refresh() -> Result<Platform> {
    let platform = Platform::detect().await?;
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
            "$(IDENTIFIER)|$(RELEASE)|$(CODENAME)|$(SITE)|$(ORIGIN)|$(SUITE)|$(COMPONENT)",
        ]),
        "Paketquellen nicht lesbar.",
    )
    .await?;
    platform.check_sources(&indexes)?;
    Ok(platform)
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
    Upgrade,
    FullUpgrade,
    Selected(Vec<String>),
    Add(String),
    Autoremove,
}

impl Operation {
    fn method(&self) -> AptMethod {
        match self {
            Self::Upgrade => AptMethod::Upgrade,
            Self::FullUpgrade => AptMethod::FullUpgrade,
            Self::Selected(_) => AptMethod::Selected,
            Self::Add(_) => AptMethod::Install,
            Self::Autoremove => AptMethod::Autoremove,
        }
    }

    fn arguments<'a>(&self, apt: &'a mut Command) -> &'a mut Command {
        // Do not let a local apt.conf fold the optional cleanup into the update.
        apt.arg("--no-purge");
        if !matches!(self, Self::Autoremove) {
            apt.args(["-o", "APT::Get::AutomaticRemove=false"]);
        }
        match self {
            Self::Upgrade => apt.args(["--with-new-pkgs", "--no-remove", "upgrade"]),
            Self::FullUpgrade => apt.arg("dist-upgrade"),
            Self::Autoremove => apt.arg("autoremove"),
            // Explicit install requests can turn auto dependencies into
            // manual ones. Mark-Auto preserves existing flags on upgrades.
            Self::Selected(names) => apt
                .args(["--only-upgrade", "--mark-auto", "--no-remove", "install"])
                .args(names),
            Self::Add(name) => apt.args(["--no-remove", "install", name]),
        }
    }

    pub async fn simulate(&self) -> Result<Plan> {
        if matches!(self, Self::Autoremove) {
            // A failed update must not turn cleanup into an implicit repair.
            audit().await?;
            run(
                command("apt-get").arg("check"),
                "Defekte Abhängigkeiten. apt-get check lokal prüfen.",
            )
            .await?;
        }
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
        let mut packages = parse(&simulation, &holds, self.method())?;
        if !packages.removals.is_empty() {
            removals::validate(&mut packages).await?;
        }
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

fn parse(text: &str, holds: &str, method: AptMethod) -> Result<Packages> {
    let mut updates = Vec::new();
    let mut removals = Vec::new();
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
            !line.starts_with("Purg "),
            "Löschen von Konfigurationen blockiert."
        );
        if let Some(remove) = line.strip_prefix("Remv ") {
            ensure!(
                matches!(method, AptMethod::FullUpgrade | AptMethod::Autoremove),
                "Paketentfernung blockiert."
            );
            removals.push(removals::parse(remove)?);
        }
        if let Some((up, rest)) = line.split_once(" upgraded, ") {
            let (new, rest) = rest.split_once(" newly installed, ").context(INVALID)?;
            let (removed, rest) = rest.split_once(" to remove and ").context(INVALID)?;
            let skipped = rest.strip_suffix(" not upgraded.").context(INVALID)?;
            ensure!(summary.is_none(), INVALID);
            summary = Some((
                up.parse::<usize>()?,
                new.parse::<usize>()?,
                removed.parse::<usize>()?,
                skipped.parse::<usize>()?,
            ));
        }
        if let Some(install) = line.strip_prefix("Inst ") {
            ensure!(
                method != AptMethod::Autoremove,
                "Bereinigung würde Pakete installieren."
            );
            let (before, after) = install.split_once(" (").context(INVALID)?;
            let (name, from) = match before.split_once(" [") {
                Some((name, version)) => (
                    name,
                    Some(version.strip_suffix(']').context(INVALID)?.to_owned()),
                ),
                None => (before, None),
            };
            let to = after.split_whitespace().next().context(INVALID)?;
            // A vendor release migration is not an ordinary package upgrade.
            if matches!(base(name), "openmediavault" | "proxmox-backup-server") {
                ensure!(
                    from.as_deref()
                        .and_then(|v| v.split_once('.'))
                        .is_some_and(|(major, _)| to
                            .split_once('.')
                            .is_some_and(|(next, _)| next == major)),
                    "Erstinstallation oder Versionswechsel der Appliance lokal durchführen."
                );
            }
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
                security: after.contains("Debian-Security")
                    || after
                        .split_whitespace()
                        .any(|s| s.trim_end_matches(',').ends_with("-security")),
            });
        }
    }
    let upgraded = updates.iter().filter(|p| p.from.is_some()).count();
    // `install` and `autoremove` count other pending upgrades without listing them.
    let system = matches!(method, AptMethod::Upgrade | AptMethod::FullUpgrade);
    ensure!(
        summary.is_some_and(|(up, new, removed, skipped)| {
            up == upgraded
                && new == updates.len() - upgraded
                && removed == removals.len()
                && (!system || skipped == kept.len())
        }),
        INVALID
    );
    updates.sort_by(|a, b| (&a.name, &a.arch).cmp(&(&b.name, &b.arch)));
    Ok(Packages {
        updates,
        method,
        removals,
        kept: kept.difference(&held).cloned().collect(),
        held: held.into_iter().collect(),
    })
}

pub async fn autoclean() -> Result<()> {
    run(
        command("apt-get").arg("autoclean").stdout(Stdio::null()),
        "Veraltete APT-Downloads konnten nicht entfernt werden.",
    )
    .await?;
    Ok(())
}

pub struct Transaction(Child);

impl Transaction {
    pub fn start(operation: &Operation) -> Result<Self> {
        Self::spawn(operation.arguments(command("apt-get").args([
            "--assume-yes",
            "-o",
            "APT::Get::allow-Downgrades=false",
            "-o",
            "APT::Get::allow-Change-Held-Packages=false",
            "-o",
            "APT::Get::allow-Remove-Essential=false",
            "-o",
            "APT::Get::AllowUnauthenticated=false",
            "-o",
            "DPkg::Options::=--force-confold",
            "-o",
            "DPkg::Pre-Install-Pkgs::=/usr/local/sbin/updater-agent guard",
            "-o",
            "DPkg::Tools::options::/usr/local/sbin/updater-agent::Version=3",
        ])))
    }

    fn spawn(command: &mut Command) -> Result<Self> {
        let process = command
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .context("APT konnte nicht gestartet werden.")?;
        Ok(Self(process))
    }

    pub async fn finish(self) -> Result<()> {
        let output = self
            .0
            .wait_with_output()
            .await
            .context("APT-Ergebnis fehlt.")?;
        check_output(
            output,
            "Installation gestoppt. Paketplan und /var/log/apt/term.log auf dem Gast prüfen.",
        )?;
        Ok(())
    }
}

/// Check the actual transaction under APT's lock, not just its simulation.
/// See apt.conf(5), DPkg::Pre-Install-Pkgs, protocol version 3.
pub fn guard(input: impl BufRead, approved: &Packages) -> Result<()> {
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
        .updates
        .iter()
        .map(|p| {
            let name = p.name.split(':').next().unwrap_or(&p.name);
            (
                format!("{name}:{}", p.arch),
                (p.from.as_deref().unwrap_or("-"), p.to.as_str()),
            )
        })
        .collect();
    let mut removals: HashMap<_, _> = approved
        .removals
        .iter()
        .map(|p| (format!("{}:{}", p.name, p.arch), p.version.as_str()))
        .collect();
    ensure!(
        approved.pending()
            && remaining.len() == approved.updates.len()
            && removals.len() == approved.removals.len(),
        INVALID
    );
    for line in lines {
        let line = line?;
        let fields: Vec<_> = line.split_whitespace().collect();
        let [name, old, old_arch, _, direction, new, arch, _, action] = fields.as_slice() else {
            bail!(INVALID);
        };
        if *action == "**REMOVE**" {
            ensure!(
                *direction == ">"
                    && *new == "-"
                    && *arch == "-"
                    && removals.remove(&format!("{name}:{old_arch}")) == Some(*old),
                INVALID
            );
            continue;
        }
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
    ensure!(remaining.is_empty() && removals.is_empty(), INVALID);
    Ok(())
}

pub async fn verify(expected: &Packages) -> Result<()> {
    audit().await?;
    let output = run(
        command("dpkg-query").args([
            "-W",
            "-f=${Package}:${Architecture} ${Version} ${db:Status-Status}\\n",
        ]),
        "Installation nicht verifizierbar. Gast lokal prüfen.",
    )
    .await?;
    let installed: HashMap<_, _> = output
        .lines()
        .filter_map(|line| line.strip_suffix(" installed")?.split_once(' '))
        .collect();
    for p in &expected.updates {
        let name = p.name.split(':').next().unwrap_or(&p.name);
        ensure!(
            installed.get(identifier(p).as_str()) == Some(&p.to.as_str()),
            "Zielversion von {name} nicht bestätigt. Bitte lokal prüfen."
        );
    }
    for p in &expected.removals {
        ensure!(
            !installed.contains_key(format!("{}:{}", p.name, p.arch).as_str()),
            "Entfernung von {} nicht bestätigt. Bitte lokal prüfen.",
            p.name
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_appliance_packages_cannot_change_release_via_apt() {
        for name in ["openmediavault", "proxmox-backup-server:amd64"] {
            let plan = format!(
                "1 upgraded, 0 newly installed, 0 to remove and 0 not upgraded.\nInst {name} [4.1] (4.2 mirror [amd64])"
            );
            assert!(parse(&plan, "", AptMethod::FullUpgrade).is_ok());
            assert!(parse(&plan.replace("4.2", "5.0"), "", AptMethod::FullUpgrade).is_err());
            let first_install = plan
                .replace(" [4.1]", "")
                .replace("1 upgraded, 0", "0 upgraded, 1");
            assert!(parse(&first_install, "", AptMethod::Install).is_err());
        }
    }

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

    #[tokio::test]
    async fn only_a_started_process_counts_as_an_update_attempt() {
        assert!(Transaction::spawn(&mut command("/dev/null/apt-get")).is_err());
        let started = Transaction::spawn(command("/bin/sh").args(["-c", "exit 1"])).unwrap();
        assert!(started.finish().await.is_err());
    }

    #[test]
    fn simulation_splits_new_dependencies_holds_and_kept_back() {
        let plan = parse(SIMULATION, "held\n", AptMethod::Upgrade).unwrap();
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
            assert!(parse(invalid, "", AptMethod::Upgrade).is_err());
        }
        assert!(parse(SIMULATION, "dep", AptMethod::Upgrade).is_err());
        assert!(
            parse(
                &format!("{SIMULATION}\nRemv foo"),
                "held",
                AptMethod::Upgrade
            )
            .is_err()
        );
    }

    #[test]
    fn guard_refuses_changed_versions_downgrades_removals_and_extra_packages() {
        let approved = parse(SIMULATION, "held", AptMethod::Upgrade).unwrap();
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
        assert!(parse(&simulation, "", AptMethod::Upgrade).is_err());
        assert!(parse(&simulation, "libx", AptMethod::Selected).is_err());
        assert!(parse(&simulation, "libx:amd64", AptMethod::Selected).is_err());
        let list = parse(&simulation, "", AptMethod::Selected).unwrap().updates;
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
    fn ubuntu_phasing_and_security_pockets_are_recognized() {
        let text = "The following upgrades have been deferred due to phasing:\n  slow\n\
            1 upgraded, 0 newly installed, 0 to remove and 1 not upgraded.\n\
            Inst dpkg [1.2] (1.3 Ubuntu:24.04/noble-updates, Ubuntu:24.04/noble-security [amd64])";
        let plan = parse(text, "", AptMethod::Upgrade).unwrap();
        assert_eq!(plan.kept, ["slow"]);
        assert!(plan.updates[0].security);
    }

    #[test]
    fn removal_must_match_simulation_method_count_architecture_version_and_hook() {
        let input = "0 upgraded, 0 newly installed, 1 to remove and 0 not upgraded.\nRemv hello:amd64 [2.10-5]";
        for method in [AptMethod::Upgrade, AptMethod::Selected, AptMethod::Install] {
            assert!(parse(input, "", method).is_err());
        }
        assert!(parse(SIMULATION, "", AptMethod::Autoremove).is_err());
        assert!(parse(&input.replace("Remv", "Purg"), "", AptMethod::FullUpgrade).is_err());
        assert!(
            parse(
                &input.replace("1 to remove", "2 to remove"),
                "",
                AptMethod::FullUpgrade
            )
            .is_err()
        );
        let transaction = "VERSION 3\n\nhello 2.10-5 amd64 none > - - none **REMOVE**\n";
        for method in [AptMethod::FullUpgrade, AptMethod::Autoremove] {
            let plan = parse(input, "", method).unwrap();
            guard(transaction.as_bytes(), &plan).unwrap();
            for invalid in [
                transaction.replace("2.10-5", "2.10-6"),
                transaction.replace("amd64", "arm64"),
                transaction.replace("hello", "other"),
                transaction.replace(" > ", " < "),
                "VERSION 3\n\n".into(),
                format!("{transaction}hello 2.10-5 amd64 none > - - none **REMOVE**\n"),
            ] {
                assert!(guard(invalid.as_bytes(), &plan).is_err());
            }
        }
    }
}
