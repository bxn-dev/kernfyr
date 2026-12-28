use std::fs;

use anyhow::{Context, Result, ensure};
use updater_link::{Packages, Removal, package_name};

use super::{INVALID, base, command, run};

pub(super) fn parse(text: &str) -> Result<Removal> {
    let mut fields = text.split_whitespace();
    let package = fields.next().context(INVALID)?;
    let (name, arch) = package.split_once(':').unwrap_or((package, ""));
    let version = fields
        .next()
        .and_then(|s| s.strip_prefix('['))
        .and_then(|s| s.strip_suffix(']'))
        .context(INVALID)?;
    ensure!(package_name(name) && !version.is_empty(), INVALID);
    Ok(Removal {
        name: name.into(),
        arch: arch.into(),
        version: version.into(),
    })
}

pub(super) async fn validate(packages: &mut Packages) -> Result<()> {
    let installed = run(
        command("dpkg-query").args([
            "-W",
            "-f=${Package}|${Architecture}|${Version}|${db:Status-Status}|${Essential}|${Protected}|${Priority}\\n",
        ]),
        "Paketentfernungen nicht prüfbar.",
    )
    .await?;
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease")?;
    check(packages, &installed, kernel.trim())
}

fn check(packages: &mut Packages, installed: &str, kernel: &str) -> Result<()> {
    for removal in &mut packages.removals {
        // APT's simulation omits the native architecture and "all". Resolve
        // against dpkg, never guess which instance the hook may remove.
        let mut candidates = installed.lines().filter_map(|line| {
            let mut fields = line.split('|');
            let (name, arch, version, status) = (
                fields.next()?,
                fields.next()?,
                fields.next()?,
                fields.next()?,
            );
            (name == removal.name
                && status == "installed"
                && version == removal.version
                && (removal.arch.is_empty() || arch == removal.arch))
                .then_some((arch, fields))
        });
        let (arch, mut flags) = candidates.next().context(INVALID)?;
        ensure!(candidates.next().is_none(), INVALID);
        ensure!(
            flags.next() == Some("no")
                && flags.next() == Some("no")
                && flags.next().is_some_and(|p| p != "required")
                && !critical(&removal.name, kernel)
                && !packages.held.iter().any(|name| base(name) == removal.name),
            "Entfernung von {} blockiert: geschütztes oder gehaltenes Paket.",
            removal.name
        );
        removal.arch = arch.to_owned();
    }
    packages
        .removals
        .sort_by(|a, b| (&a.name, &a.arch).cmp(&(&b.name, &b.arch)));
    Ok(())
}

fn critical(name: &str, kernel: &str) -> bool {
    matches!(
        name,
        "apt"
            | "dpkg"
            | "systemd"
            | "systemd-sysv"
            | "openssh-server"
            | "sudo"
            | "libssl3"
            | "libssl3t64"
            | "proxmox-ve"
            | "proxmox-backup-server"
            | "proxmox-backup"
            | "proxmox-backup-client"
            | "openmediavault"
            | "openmediavault-keyring"
            | "salt-minion"
            | "pve-manager"
            | "pve-cluster"
            | "qemu-server"
            | "pve-container"
            | "proxmox-default-kernel"
            | "proxmox-kernel-helper"
            | "raspberrypi-sys-mods"
            | "raspberrypi-bootloader"
            | "raspberrypi-kernel"
            | "raspi-firmware"
            | "rpi-eeprom"
            | "linux-image-rpi-v8"
            | "linux-image-rpi-2712"
            | "linux-image-arm64"
            | "linux-image-amd64"
            | "linux-generic"
            | "linux-virtual"
            | "grub-pc"
            | "grub-efi-amd64"
            | "grub-efi-arm64"
            | "systemd-boot"
    ) || name.contains(kernel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use updater_link::AptMethod;

    fn plan() -> Packages {
        super::super::parse(
            "0 upgraded, 0 newly installed, 1 to remove and 0 not upgraded.\nRemv hello [2.10-5]",
            "",
            AptMethod::Autoremove,
        )
        .unwrap()
    }

    #[test]
    fn resolve_only_exact_unambiguous_unprotected_instances() {
        let row = "hello|all|2.10-5|installed|no|no|optional";
        let mut approved = plan();
        check(&mut approved, row, "7.0-pve").unwrap();
        assert_eq!(approved.removals[0].arch, "all");
        for invalid in [
            row.replace("2.10-5", "2.10-6"),
            row.replace("installed", "config-files"),
            row.replace("no|no", "yes|no"),
            row.replace("no|no", "no|yes"),
            row.replace("optional", "required"),
            format!("{row}\n{}", row.replace("|all|", "|armhf|")),
        ] {
            assert!(check(&mut plan(), &invalid, "7.0-pve").is_err());
        }
        let mut held = plan();
        held.held.push("hello:amd64".into());
        assert!(check(&mut held, row, "7.0-pve").is_err());
        for package in [
            "proxmox-ve",
            "proxmox-backup-server",
            "openmediavault",
            "pve-manager",
            "raspi-firmware",
            "proxmox-kernel-7.0-pve-signed",
            "openssh-server",
            "libssl3t64",
        ] {
            assert!(critical(package, "7.0-pve"));
        }
        assert!(!critical("proxmox-kernel-6.0-pve-signed", "7.0-pve"));
    }
}
