use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;
use std::process::Stdio;

use base64::{Engine, engine::general_purpose::STANDARD};
use hyper::Method;
use semver::Version;
use serde_json::{Value, json};
use tempfile::{Builder, TempDir};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use uuid::Uuid;

use super::{Access, Component, Failure, Inventory, Result, Status, client::Endpoint, text};

pub(super) async fn unraid(access: &Access, scan: bool) -> Result<Inventory> {
    let response = access
        .endpoint()
        .request(
            Method::POST,
            "/graphql",
            Some(("x-api-key", &access.secret)),
            json!({"query":"query Kernfyr { info { system { uuid } versions { core { unraid } } } }"}).to_string(),
        )
        .await?;
    let data: Value = serde_json::from_slice(&response).map_err(|_| Failure::Invalid)?;
    if data.get("errors").is_some() {
        return Err(Failure::Failed);
    }
    let info = &data["data"]["info"];
    let uuid = Uuid::parse_str(text(&info["system"]["uuid"])?).map_err(|_| Failure::Invalid)?;
    if uuid.is_nil() || uuid.is_max() {
        return Err(Failure::Invalid);
    }
    let installed = text(&info["versions"]["core"]["unraid"])?;
    let mut item = Component::new("system", "Unraid", installed);
    if scan {
        // Compare locally. Never send the NAS address, key or version to the feed.
        let feed = Endpoint::public("releases.unraid.net")
            .request(Method::GET, "/os?branch=stable", None, String::new())
            .await?;
        let feed: Value = serde_json::from_slice(&feed).map_err(|_| Failure::Invalid)?;
        unraid_version(&mut item, text(&feed["version"])?)?;
    }
    Ok(Inventory::new("unraid", &uuid.to_string(), item))
}

fn unraid_version(item: &mut Component, latest: &str) -> Result<()> {
    let current = Version::parse(&item.installed).map_err(|_| Failure::Invalid)?;
    let stable = Version::parse(latest).map_err(|_| Failure::Invalid)?;
    if !stable.pre.is_empty() || !stable.build.is_empty() {
        return Err(Failure::Invalid);
    }
    item.latest = Some(latest.into());
    item.status = if !current.pre.is_empty() || !current.build.is_empty() || current > stable {
        Status::Unknown
    } else if current == stable {
        Status::Current
    } else {
        Status::Advisory
    };
    Ok(())
}

fn credentials() -> Result<TempDir> {
    Builder::new()
        .permissions(Permissions::from_mode(0o700))
        .tempdir()
        .map_err(|_| Failure::Storage)
}

const TEXT_LIMIT: u64 = 256 * 1024;

async fn bounded(stream: impl AsyncRead + Unpin, limit: u64) -> Result<Vec<u8>> {
    let mut result = Vec::new();
    let size = stream
        .take(limit + 1)
        .read_to_end(&mut result)
        .await
        .map_err(|_| Failure::Invalid)?;
    if size as u64 > limit {
        return Err(Failure::Invalid);
    }
    Ok(result)
}

async fn run(command: &mut Command, limit: u64) -> Result<(i32, Vec<u8>)> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| Failure::Connection)?;
    let stdout = child.stdout.take().ok_or(Failure::Connection)?;
    let stderr = child.stderr.take().ok_or(Failure::Connection)?;
    let (output, errors, status) =
        tokio::try_join!(bounded(stdout, limit), bounded(stderr, TEXT_LIMIT), async {
            child.wait().await.map_err(|_| Failure::Connection)
        })?;
    let errors = String::from_utf8_lossy(&errors);
    if errors.contains("Host key verification failed") {
        return Err(Failure::Trust);
    }
    if errors.contains("Permission denied") || errors.contains("Authentication failure") {
        return Err(Failure::Auth);
    }
    if status.code() == Some(255) {
        return Err(Failure::Connection);
    }
    if !errors.trim().is_empty() {
        return Err(Failure::Failed);
    }
    Ok((status.code().ok_or(Failure::Failed)?, output))
}

fn valid_user(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
}

pub(super) fn valid_snmp(access: &Access) -> bool {
    let passphrase = |s: &str| {
        (8..=128).contains(&s.len())
            && s.bytes()
                .all(|c| c.is_ascii_graphic() && !matches!(c, b'"' | b'\\'))
    };
    valid_user(&access.username)
        && access.pin.is_empty()
        && passphrase(&access.secret)
        && passphrase(&access.privacy)
}

pub(super) async fn dsm(access: &Access) -> Result<Inventory> {
    let dir = credentials()?;
    // Net-SNMP's -A and -X would expose both passphrases via the process list.
    let config = format!(
        "defAuthPassphrase \"{}\"\ndefPrivPassphrase \"{}\"\n",
        access.secret, access.privacy
    );
    tokio::fs::write(dir.path().join("snmp.conf"), config)
        .await
        .map_err(|_| Failure::Storage)?;
    let address = if access.host.contains(':') {
        format!("udp6:[{}]:{}", access.host, access.port)
    } else {
        format!("udp:{}:{}", access.host, access.port)
    };
    let (code, output) = run(
        Command::new("snmpget")
            .env_clear()
            .env("SNMPCONFPATH", dir.path())
            .env("HOME", dir.path())
            .env("MIBS", "")
            .args([
                "-v3",
                "-l",
                "authPriv",
                "-u",
                &access.username,
                "-a",
                "SHA",
                "-x",
                "AES",
                "-t",
                "5",
                "-r",
                "1",
                "-Oqve",
                &address,
                ".1.3.6.1.4.1.6574.1.5.2.0",
                ".1.3.6.1.4.1.6574.1.5.3.0",
                ".1.3.6.1.4.1.6574.1.5.4.0",
            ]),
        TEXT_LIMIT,
    )
    .await?;
    if code != 0 {
        return Err(Failure::Failed);
    }
    dsm_inventory(std::str::from_utf8(&output).map_err(|_| Failure::Invalid)?)
}

fn dsm_inventory(output: &str) -> Result<Inventory> {
    let mut lines = output.lines();
    let serial = lines.next().ok_or(Failure::Invalid)?.trim_matches('"');
    if !(1..=64).contains(&serial.len())
        || !serial
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        || serial.eq_ignore_ascii_case("unknown")
    {
        return Err(Failure::Invalid);
    }
    let version = lines.next().ok_or(Failure::Invalid)?.trim_matches('"');
    if !version.starts_with("DSM ") || version.len() > 80 || version.chars().any(char::is_control) {
        return Err(Failure::Invalid);
    }
    let mut item = Component::new("system", "Synology DSM", version);
    item.status = match lines.next() {
        Some("1") => Status::Manual,
        Some("2") => Status::Current,
        Some("3" | "4" | "5") => Status::Unknown,
        _ => return Err(Failure::Invalid),
    };
    if lines.next().is_some() {
        return Err(Failure::Invalid);
    }
    Ok(Inventory::new("dsm", serial, item))
}

pub(super) fn valid_ssh(access: &mut Access) -> bool {
    if !valid_user(&access.username)
        || !access.privacy.is_empty()
        || access.secret.len() > 16384
        || !access.secret.is_ascii()
        || !access
            .secret
            .starts_with("-----BEGIN OPENSSH PRIVATE KEY-----")
        || !access
            .secret
            .trim_end()
            .ends_with("-----END OPENSSH PRIVATE KEY-----")
    {
        return false;
    }
    let mut parts = access.pin.split_ascii_whitespace();
    if parts.next() != Some("ssh-ed25519") {
        return false;
    }
    let Some(key) = parts.next() else {
        return false;
    };
    let Ok(bytes) = STANDARD.decode(key) else {
        return false;
    };
    if bytes.len() != 51 || !bytes.starts_with(b"\0\0\0\x0bssh-ed25519\0\0\0\x20") {
        return false;
    }
    access.pin = format!("ssh-ed25519 {key}");
    access.secret = format!("{}\n", access.secret.replace('\r', "").trim_end());
    true
}

async fn ssh_bytes(access: &Access, command: &str, limit: u64) -> Result<(i32, Vec<u8>)> {
    let dir = credentials()?;
    let key = dir.path().join("key");
    let known = dir.path().join("known_hosts");
    tokio::fs::write(&known, format!("kernfyr {}\n", access.pin))
        .await
        .map_err(|_| Failure::Storage)?;
    let mut file = tokio::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&key)
        .await
        .map_err(|_| Failure::Storage)?;
    use tokio::io::AsyncWriteExt;
    file.write_all(access.secret.as_bytes())
        .await
        .map_err(|_| Failure::Storage)?;
    file.flush().await.map_err(|_| Failure::Storage)?;
    run(
        Command::new("ssh")
            .env_clear()
            .args([
                "-F",
                "/dev/null",
                "-T",
                "-oBatchMode=yes",
                "-oStrictHostKeyChecking=yes",
                "-oHostKeyAlias=kernfyr",
                "-oGlobalKnownHostsFile=/dev/null",
                "-oUpdateHostKeys=no",
                "-oIdentityAgent=none",
                "-oIdentitiesOnly=yes",
                "-oConnectTimeout=10",
                "-oHostKeyAlgorithms=ssh-ed25519",
                "-oLogLevel=ERROR",
            ])
            .arg(format!("-oUserKnownHostsFile={}", known.display()))
            .arg("-i")
            .arg(key)
            .arg("-p")
            .arg(access.port.to_string())
            .args(["-l", &access.username, "--", &access.host, command]),
        limit,
    )
    .await
}

pub(super) async fn ssh(access: &Access, command: &str) -> Result<(i32, String)> {
    let (code, data) = ssh_bytes(access, command, TEXT_LIMIT).await?;
    Ok((code, String::from_utf8(data).map_err(|_| Failure::Invalid)?))
}

pub(super) async fn configuration(access: &Access, command: &'static str) -> Result<Vec<u8>> {
    let (code, data) = ssh_bytes(access, command, 8 * 1024 * 1024).await?;
    if code != 0 || data.is_empty() {
        return Err(Failure::Backup);
    }
    Ok(data)
}

pub(super) async fn pfsense(access: &Access, scan: bool) -> Result<Inventory> {
    let probe = "/bin/sh -c 'cat /etc/version && { test ! -s /etc/versionpatch || cat /etc/versionpatch; }'";
    let (code, output) = ssh(access, probe).await?;
    if code != 0 {
        return Err(Failure::Failed);
    }
    let mut lines = output.lines();
    let mut installed = router_version(lines.next().ok_or(Failure::Invalid)?)?.to_owned();
    if let Some(patch) = lines.next() {
        let patch: u32 = patch.parse().map_err(|_| Failure::Invalid)?;
        if patch != 0 {
            installed.push_str(&format!("-p{patch}"));
        }
    }
    if lines.next().is_some() {
        return Err(Failure::Invalid);
    }
    let mut item = Component::new("system", "pfSense", &installed);
    if scan {
        let (code, output) = ssh(access, "/usr/local/sbin/pfSense-upgrade -d -c").await?;
        pfsense_check(&mut item, code, &output)?;
    }
    Ok(Inventory::new("pfsense", &access.pin, item))
}

pub(super) fn router_version(version: &str) -> Result<&str> {
    if version.len() <= 64
        && version.starts_with(|c: char| c.is_ascii_digit())
        && version
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
    {
        Ok(version)
    } else {
        Err(Failure::Invalid)
    }
}

fn pfsense_check(item: &mut Component, code: i32, output: &str) -> Result<()> {
    if code == 75 {
        return Err(Failure::Busy);
    }
    let lower = output.to_ascii_lowercase();
    if ["error", "failed", "unable", "warning"]
        .iter()
        .any(|e| lower.contains(e))
    {
        return Err(Failure::Failed);
    }
    // A zero exit also covers unavailable repositories and newer local versions.
    if code == 0 {
        return Ok(());
    }
    let mut candidates = output
        .lines()
        .filter_map(|line| line.trim().strip_suffix(" version of pfSense is available"));
    let next = router_version(candidates.next().ok_or(Failure::Failed)?)?;
    if code != 2 || candidates.next().is_some() || next == item.installed {
        return Err(Failure::Invalid);
    }
    item.latest = Some(next.into());
    item.status = Status::Manual;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pfsense_requires_an_unambiguous_candidate_and_exit_status() {
        let mut item = Component::new("system", "pfSense", "2.8.0-RELEASE-p1");
        let offer = "2.8.1-RELEASE version of pfSense is available\n";
        pfsense_check(&mut item, 0, "Your system is up to date").unwrap();
        assert!(item.status == Status::Unknown);
        assert_eq!(pfsense_check(&mut item, 75, ""), Err(Failure::Busy));
        assert!(pfsense_check(&mut item, 2, &offer.repeat(2)).is_err());
        assert!(pfsense_check(&mut item, 2, &format!("Failed\n{offer}")).is_err());
        pfsense_check(&mut item, 2, offer).unwrap();
        assert!(item.status == Status::Manual);
        assert_eq!(item.latest.as_deref(), Some("2.8.1-RELEASE"));
    }

    #[test]
    fn dsm_distinguishes_availability_from_a_failed_vendor_check() {
        let parse = |serial, code| {
            dsm_inventory(&format!(
                "\"{serial}\"\n\"DSM 7.2.2-72806 Update 4\"\n{code}\n"
            ))
        };
        let first = parse("SERIAL1", 1).unwrap();
        let current = parse("SERIAL1", 2).unwrap();
        assert_eq!(first.identity, current.identity);
        assert_ne!(first.identity, parse("SERIAL2", 1).unwrap().identity);
        assert!(!first.identity.contains("SERIAL1"));
        assert!(first.components[0].status == Status::Manual);
        assert!(current.components[0].status == Status::Current);
        for code in 3..=5 {
            assert!(parse("SERIAL1", code).unwrap().components[0].status == Status::Unknown);
        }
        assert!(parse("SERIAL1", 6).is_err());
        for invalid in [
            "",
            "unknown",
            "No Such Object",
            "No Such Instance currently exists at this OID",
        ] {
            assert!(parse(invalid, 2).is_err());
        }
        assert!(dsm_inventory("SERIAL1\nNo Such Object\n2\n").is_err());
    }

    #[test]
    fn unraid_stable_is_advisory_and_never_a_downgrade_offer() {
        for (installed, status) in [
            ("7.3.0", Status::Advisory),
            ("7.4.0", Status::Current),
            ("7.5.0-rc.1", Status::Unknown),
            ("7.5.0", Status::Unknown),
        ] {
            let mut item = Component::new("system", "Unraid", installed);
            assert!(unraid_version(&mut item, "7.4.0-rc.1").is_err());
            unraid_version(&mut item, "7.4.0").unwrap();
            assert!(item.status == status);
        }
    }
}
