use std::fs;

use anyhow::{Context, Result, bail, ensure};

use super::{INVALID, Operation, command, run};

#[derive(Debug, PartialEq, Eq)]
enum Distribution {
    Debian,
    Ubuntu,
    Proxmox,
    RaspberryPi,
}

pub struct Platform {
    pub name: String,
    distribution: Distribution,
    codename: String,
}

impl Platform {
    pub async fn detect() -> Result<Self> {
        let release = fs::read_to_string("/etc/os-release")?;
        // PVE and 64-bit Raspberry Pi OS both identify as Debian. Inspect
        // installed packages, not the kernel (a container shares its host's).
        let installed = run(
            command("dpkg-query").args(["-W", "-f=${Package} ${Version} ${db:Status-Status}\\n"]),
            "Systempakete nicht lesbar.",
        )
        .await?;
        let pi_image = fs::read_to_string("/etc/rpi-issue")
            .is_ok_and(|s| s.starts_with("Raspberry Pi reference"));
        Self::identify(&release, &installed, pi_image)
    }

    fn identify(release: &str, installed: &str, pi_image: bool) -> Result<Self> {
        let field = |key| {
            release
                .lines()
                .filter_map(|line| line.split_once('='))
                .find(|(name, _)| *name == key)
                .map(|(_, value)| value.trim_matches(['"', '\'']))
                .context("Betriebssystem nicht erkennbar.")
        };
        let version = |name| {
            installed.lines().find_map(|line| {
                let (package, version) = line.strip_suffix(" installed")?.split_once(' ')?;
                (package == name).then_some(version)
            })
        };
        let codename = field("VERSION_CODENAME")?;
        let pretty = field("PRETTY_NAME")?;
        let (distribution, name) = match (field("ID")?, codename) {
            ("ubuntu", "jammy" | "noble" | "resolute" | "stonking") => {
                (Distribution::Ubuntu, pretty.to_owned())
            }
            (id @ ("debian" | "raspbian"), "bookworm" | "trixie") => {
                let debian = if codename == "bookworm" { 12 } else { 13 };
                match (version("proxmox-ve"), version("pve-manager")) {
                    (Some(meta), Some(manager)) => {
                        let major = if debian == 12 { "8." } else { "9." };
                        ensure!(
                            manager.starts_with(major) && meta.starts_with(major),
                            "Proxmox- und Debian-Version passen nicht zusammen."
                        );
                        (
                            Distribution::Proxmox,
                            format!("Proxmox VE {manager} (Debian {debian})"),
                        )
                    }
                    (None, None)
                        if id == "raspbian"
                            || (pi_image && version("raspberrypi-sys-mods").is_some()) =>
                    {
                        (
                            Distribution::RaspberryPi,
                            format!("Raspberry Pi OS {debian} ({codename})"),
                        )
                    }
                    (None, None) => (Distribution::Debian, pretty.to_owned()),
                    _ => bail!("Proxmox unvollständig. proxmox-ve und pve-manager lokal prüfen."),
                }
            }
            _ => bail!(
                "Unterstützt: Debian 12/13, Ubuntu 22.04/24.04/26.04/26.10, Proxmox VE 8/9 und Raspberry Pi OS 12/13."
            ),
        };
        Ok(Self {
            name,
            distribution,
            codename: codename.to_owned(),
        })
    }

    pub fn upgrade(&self) -> Operation {
        match self.distribution {
            Distribution::Debian | Distribution::Ubuntu => Operation::Upgrade,
            Distribution::Proxmox | Distribution::RaspberryPi => Operation::FullUpgrade,
        }
    }

    // RELEASE is the configured source, not SUITE (e.g. "oldstable").
    // Ubuntu's -updates and -security pockets share their base Codename.
    pub(super) fn check_sources(&self, indexes: &str) -> Result<()> {
        let codename = self.codename.as_str();
        let allowed = |s: &str| {
            matches!(
                s.strip_prefix(codename),
                Some("" | "-updates" | "-security" | "-backports")
            )
        };
        let mut base = false;
        let mut vendor = false;
        for line in indexes.lines().filter_map(|l| l.strip_prefix("Packages|")) {
            let fields: Vec<_> = line.split('|').collect();
            let &[release, name, site, origin, suite, component] = fields.as_slice() else {
                bail!(INVALID);
            };
            // Docker CE publishes Suite but no Codename.
            if release == codename
                && name == "$(CODENAME)"
                && origin == "Docker"
                && suite == codename
                && self.docker_archive(site)
            {
                continue;
            }
            ensure!(
                allowed(release) && allowed(name),
                "Fremde oder wechselnde Paketquelle. Nur Quellen für {codename} mit festem Codenamen verwenden."
            );
            if release == codename && name == codename {
                base |= match self.distribution {
                    Distribution::Ubuntu => origin == "Ubuntu",
                    Distribution::RaspberryPi => matches!(origin, "Raspbian" | "Debian"),
                    _ => origin == "Debian",
                };
                vendor |= match self.distribution {
                    // The Ceph and backup archives also use Origin: Proxmox.
                    Distribution::Proxmox => {
                        origin == "Proxmox"
                            && matches!(
                                component,
                                "pve-enterprise" | "pve-no-subscription" | "pve-test" | "pvetest"
                            )
                    }
                    Distribution::RaspberryPi => origin == "Raspberry Pi Foundation",
                    _ => true,
                };
            }
        }
        ensure!(
            base,
            "Keine aktive Basis-Paketquelle für {codename} gefunden."
        );
        ensure!(vendor, "Paketquelle für {} fehlt.", self.name);
        Ok(())
    }

    fn docker_archive(&self, site: &str) -> bool {
        match site.strip_prefix("https://download.docker.com/linux/") {
            Some("ubuntu") => self.distribution == Distribution::Ubuntu,
            Some("debian") => self.distribution != Distribution::Ubuntu,
            Some("raspbian") => self.distribution == Distribution::RaspberryPi,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEBIAN: &str =
        "Packages|bookworm|bookworm|https://deb.debian.org/debian|Debian|oldstable|main";

    fn system(id: &str, codename: &str, packages: &str, pi: bool) -> Result<Platform> {
        Platform::identify(
            &format!("ID={id}\nVERSION_CODENAME=\"{codename}\"\nPRETTY_NAME=\"{id} test\""),
            packages,
            pi,
        )
    }

    #[test]
    fn detect_vendor_images_without_misclassifying_containers() {
        for (code, major) in [("bookworm", 8), ("trixie", 9)] {
            let installed =
                format!("pve-manager {major}.3.1 installed\nproxmox-ve {major}.1 installed");
            let pve = system("debian", code, &installed, false).unwrap();
            assert!(matches!(pve.upgrade(), Operation::FullUpgrade));
            assert!(pve.name.starts_with("Proxmox VE"));
            assert!(system("debian", code, "pve-manager 8.0 installed", false).is_err());
            let pi = "raspberrypi-sys-mods 1:20260914 installed";
            for (id, marker) in [("raspbian", false), ("debian", true)] {
                let os = system(id, code, pi, marker).unwrap();
                assert!(matches!(os.upgrade(), Operation::FullUpgrade));
                assert!(os.name.starts_with("Raspberry Pi OS"));
            }
            for packages in [
                "pve-manager 9.0 config-files",
                "pve-headers 7.0 installed",
                pi,
            ] {
                let guest = system("debian", code, packages, false).unwrap();
                assert!(matches!(guest.upgrade(), Operation::Upgrade));
            }
        }
        assert!(system("debian", "bullseye", "", false).is_err());
        assert!(system("linuxmint", "noble", "", false).is_err());
    }

    #[test]
    fn ubuntu_supports_fixed_release_pockets_and_its_docker_archive() {
        for code in ["jammy", "noble", "resolute", "stonking"] {
            let ubuntu = system("ubuntu", code, "", false).unwrap();
            assert!(matches!(ubuntu.upgrade(), Operation::Upgrade));
            let indexes = format!(
                "Packages|{code}|{code}|mirror|Ubuntu|{code}|main\n\
                Packages|{code}-security|{code}|mirror|Ubuntu|{code}-security|main\n\
                Packages|{code}|$(CODENAME)|https://download.docker.com/linux/ubuntu|Docker|{code}|stable"
            );
            ubuntu.check_sources(&indexes).unwrap();
            assert!(
                ubuntu
                    .check_sources(&indexes.replace("/ubuntu", "/debian"))
                    .is_err()
            );
            assert!(
                ubuntu
                    .check_sources(&format!("{indexes}\n{DEBIAN}"))
                    .is_err()
            );
        }
    }

    #[test]
    fn vendor_and_base_sources_are_required() {
        let pve = system(
            "debian",
            "bookworm",
            "proxmox-ve 8.0 installed\npve-manager 8.1 installed",
            false,
        )
        .unwrap();
        let pi = system("raspbian", "bookworm", "", true).unwrap();
        let ceph = "Packages|bookworm|bookworm|mirror|Proxmox|oldstable|no-subscription";
        assert!(pve.check_sources(&format!("{DEBIAN}\n{ceph}")).is_err());
        for (os, origin, component) in [
            (&pve, "Proxmox", "pve-no-subscription"),
            (&pve, "Proxmox", "pve-enterprise"),
            (&pi, "Raspberry Pi Foundation", "main"),
        ] {
            let vendor = format!("Packages|bookworm|bookworm|mirror|{origin}|stable|{component}");
            os.check_sources(&format!("{DEBIAN}\n{vendor}")).unwrap();
            assert!(os.check_sources(DEBIAN).is_err());
            assert!(os.check_sources(&vendor).is_err());
        }
        let docker = "Packages|bookworm|$(CODENAME)|https://download.docker.com/linux/raspbian|Docker|bookworm|stable";
        let raspi = "Packages|bookworm|bookworm|mirror|Raspberry Pi Foundation|oldstable|main";
        pi.check_sources(&format!("{DEBIAN}\n{raspi}\n{docker}"))
            .unwrap();
        assert!(
            system("debian", "bookworm", "", false)
                .unwrap()
                .check_sources(&format!("{DEBIAN}\n{docker}"))
                .is_err()
        );
    }

    #[test]
    fn moving_and_mixed_releases_are_rejected() {
        let debian = system("debian", "bookworm", "", false).unwrap();
        let base = format!(
            "{DEBIAN}\nPackages|bookworm-security|bookworm-security|mirror|Debian|oldstable-security|main"
        );
        debian.check_sources(&base).unwrap();
        for extra in [
            "stable|bookworm",
            "bookworm|trixie",
            "testing|testing",
            "bookworm|",
        ] {
            assert!(
                debian
                    .check_sources(&format!(
                        "{base}\nPackages|{extra}|mirror|Debian|stable|main"
                    ))
                    .is_err()
            );
        }
        assert!(debian.check_sources("").is_err());
    }

    #[test]
    fn docker_archive_requires_matching_site_release_suite_and_a_debian_source() {
        let debian = system("debian", "bookworm", "", false).unwrap();
        let docker = "Packages|bookworm|$(CODENAME)|https://download.docker.com/linux/debian|Docker|bookworm|stable";
        debian
            .check_sources(&format!("{DEBIAN}\n{docker}"))
            .unwrap();
        assert!(debian.check_sources(docker).is_err());
        for invalid in [
            docker.replace("download.docker.com", "example.org"),
            docker.replacen("bookworm", "stable", 1),
            docker.replace("Docker|bookworm", "Docker|trixie"),
            docker.replace("Docker", "Other"),
        ] {
            assert!(
                debian
                    .check_sources(&format!("{DEBIAN}\n{invalid}"))
                    .is_err()
            );
        }
    }
}
