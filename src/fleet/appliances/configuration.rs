use std::io::Read;

use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::bufread::GzDecoder;
use laravel::http::Download;
use laravel::prelude::*;
use laravel::{crypt, db};
use serde::{Deserialize, Serialize};

use super::{Failure, Inventory, Kind, Result, jobs::Worker, monitors, opnsense};
use crate::http::problem;

#[derive(Deserialize, Serialize)]
pub(super) enum Config {
    Opnsense(String),
    Pfsense(String),
    Openwrt(String),
}

impl Config {
    pub(super) async fn save(self, worker: &Worker) -> Result<()> {
        let encrypted = crypt::encrypt(&(&worker.id, self)).map_err(|_| Failure::Storage)?;
        worker.backup_saved(Some(encrypted)).await
    }

    fn pfsense(data: Vec<u8>) -> Result<Self> {
        let xml = String::from_utf8(data).map_err(|_| Failure::Backup)?;
        let options = roxmltree::ParsingOptions {
            nodes_limit: 250_000,
            ..Default::default()
        };
        let doc =
            roxmltree::Document::parse_with_options(&xml, options).map_err(|_| Failure::Backup)?;
        let root = doc.root_element();
        let field = |key| root.children().find(|node| node.has_tag_name(key));
        if !root.has_tag_name("pfsense")
            || field("version").and_then(|v| v.text()).is_none()
            || field("interfaces").is_none()
            || !field("system").is_some_and(|system| {
                system
                    .children()
                    .any(|v| v.has_tag_name("hostname") && v.text().is_some())
            })
        {
            return Err(Failure::Backup);
        }
        Ok(Self::Pfsense(xml))
    }
}

const ROUTER_FILES: [&str; 6] = [
    "etc/config/system",
    "etc/config/network",
    "etc/config/firewall",
    "etc/config/dropbear",
    "etc/dropbear/authorized_keys",
    "etc/dropbear/dropbear_ed25519_host_key",
];

// Inspect the archive in memory without ever extracting router-supplied paths.
fn openwrt_archive(bytes: &[u8]) -> Option<()> {
    const LIMIT: u64 = 32 * 1024 * 1024;
    let mut gzip = GzDecoder::new(bytes);
    let mut tar = Vec::new();
    gzip.by_ref().take(LIMIT + 1).read_to_end(&mut tar).ok()?;
    if tar.len() as u64 > LIMIT
        || !gzip.into_inner().is_empty()
        || !tar.len().is_multiple_of(512)
        || !tar.ends_with(&[0; 1024])
    {
        return None;
    }
    let mut required = ROUTER_FILES.to_vec();
    let mut archive = tar::Archive::new(tar.as_slice());
    for entry in archive.entries().ok()?.raw(true) {
        let entry = entry.ok()?;
        let path = entry.path_bytes();
        if path.starts_with(b"/") || path.split(|&b| b == b'/').any(|part| part == b"..") {
            return None;
        }
        if entry.header().entry_type().is_file() && entry.size() > 0 {
            required.retain(|name| path != name.as_bytes());
        }
    }
    required.is_empty().then_some(())
}

pub(super) async fn capture_openwrt(worker: &Worker) -> Result<()> {
    worker.step("Konfiguration sichern").await;
    let data = monitors::configuration(&worker.access, "sysupgrade -b -").await?;
    let config = tokio::task::spawn_blocking(move || {
        openwrt_archive(&data).map(|()| Config::Openwrt(STANDARD.encode(data)))
    })
    .await
    .map_err(|_| Failure::Backup)?
    .ok_or(Failure::Backup)?;
    config.save(worker).await
}

pub(super) async fn save(worker: &Worker) -> Result<Inventory> {
    let current = worker.access.read(false).await?;
    if current.identity != worker.before.identity {
        return Err(Failure::Changed);
    }
    match worker.access.kind {
        Kind::Opnsense => opnsense::capture(worker).await?,
        Kind::Pfsense => {
            worker.step("Konfiguration sichern").await;
            let data = monitors::configuration(&worker.access, "cat /cf/conf/config.xml").await?;
            Config::pfsense(data)?.save(worker).await?;
        }
        Kind::Openwrt => capture_openwrt(worker).await?,
        _ => return Err(Failure::Backup),
    }
    Ok(current)
}

pub(crate) async fn backup(Params(id): Params<String>) -> laravel::Result<Response> {
    let saved: Option<String> = db::query!(
        "SELECT backup FROM targets WHERE id = {id} AND access IS NOT NULL AND backup IS NOT NULL"
    )
    .scalar()
    .await?;
    let Some(saved) = saved else {
        return Ok(problem(404, "Keine Sicherung vorhanden."));
    };
    let locked = || problem(409, "Sicherung gesperrt. Prüfe den Schlüssel der Zentrale.");
    let Ok((owner, config)) = crypt::decrypt::<(String, Config)>(&saved) else {
        return Ok(locked());
    };
    if owner != id {
        return Ok(locked());
    }
    Ok(match config {
        Config::Opnsense(xml) => Download::new("opnsense-config.xml", xml).into_response(),
        Config::Pfsense(xml) => Download::new("pfsense-config.xml", xml).into_response(),
        Config::Openwrt(encoded) => {
            let Ok(bytes) = STANDARD.decode(encoded) else {
                return Ok(locked());
            };
            Download::new("openwrt-config.tar.gz", bytes).into_response()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};

    #[test]
    fn pfsense_export_must_include_the_system_and_interfaces() {
        let xml = "<pfsense><version>23.0</version><system><hostname>wall</hostname></system><interfaces/></pfsense>";
        assert!(matches!(
            Config::pfsense(xml.as_bytes().to_vec()),
            Ok(Config::Pfsense(saved)) if saved == xml
        ));
        for invalid in [
            xml.replace("pfsense", "opnsense"),
            xml.replace("<interfaces/>", ""),
            xml.replace("wall", ""),
            xml.replace("</system>", ""),
        ] {
            assert!(matches!(
                Config::pfsense(invalid.into_bytes()),
                Err(Failure::Backup)
            ));
        }
    }

    #[test]
    fn openwrt_backup_requires_a_complete_archive_and_ssh_access_after_reboot() {
        let export = |paths: &[&str]| {
            let gzip = GzEncoder::new(Vec::new(), Compression::fast());
            let mut tar = tar::Builder::new(gzip);
            for path in paths {
                let mut header = tar::Header::new_gnu();
                header.set_size(1);
                tar.append_data(&mut header, path, &b"x"[..]).unwrap();
            }
            tar.into_inner().unwrap().finish().unwrap()
        };
        let mut complete = export(&ROUTER_FILES);
        assert!(openwrt_archive(&complete).is_some());
        assert!(openwrt_archive(&export(&ROUTER_FILES[..5])).is_none());
        assert!(openwrt_archive(&export(&ROUTER_FILES[1..])).is_none());
        assert!(openwrt_archive(&complete[..complete.len() - 3]).is_none());
        complete.push(0);
        assert!(openwrt_archive(&complete).is_none());
    }
}
