use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use hyper::Method;
use jiff::{Timestamp, civil::DateTime};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::time::sleep;

use super::{
    Access, Component, Failure, Inventory, Result, Status, configuration::Config, jobs::Worker,
    text,
};

const STATUS: &str = "/api/core/firmware/status";
const INFO: &str = "/api/core/firmware/info";
const CLOCK: &str = "/api/diagnostics/system/systemTime";

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
pub(super) struct Change {
    name: String,
    old: String,
    new: String,
    repository: String,
    reason: String,
}

struct Firewall<'a>(&'a Access);

impl Firewall<'_> {
    async fn request(&self, method: Method, path: &'static str) -> Result<String> {
        let token = STANDARD.encode(format!("{}:{}", self.0.username, self.0.secret));
        let auth = format!("Basic {token}");
        let body = if method == Method::POST { "{}" } else { "" };
        let data = self
            .0
            .endpoint()
            .request(method, path, Some(("authorization", &auth)), body.into())
            .await?;
        String::from_utf8(data.into()).map_err(|_| Failure::Invalid)
    }

    async fn json(&self, method: Method, path: &'static str) -> Result<Value> {
        serde_json::from_str(&self.request(method, path).await?).map_err(|_| Failure::Invalid)
    }

    async fn name(&self) -> Result<String> {
        let info = self
            .json(Method::GET, "/api/diagnostics/system/systemInformation")
            .await?;
        Ok(text(&info["name"])?.to_owned())
    }

    async fn ready(&self) -> Result<()> {
        let data = self.json(Method::GET, "/api/core/firmware/running").await?;
        match data["status"].as_str() {
            Some("ready") => Ok(()),
            Some("busy") => Err(Failure::Busy),
            _ => Err(Failure::Invalid),
        }
    }
}

pub(super) async fn read(access: &Access, scan: bool) -> Result<Inventory> {
    let api = Firewall(access);
    api.ready().await?;
    let name = api.name().await?;
    let clock = api.json(Method::GET, CLOCK).await?;
    let data = api.json(Method::GET, STATUS).await?;
    let product = &data["product"];
    if product["product_id"] != "opnsense" {
        return Err(Failure::Invalid);
    }
    let installed = text(&product["product_version"])?;
    let mut item = Component::new("firmware", "OPNsense", installed);
    if scan {
        // A locked firmware probe may return the previous check from disk.
        let previous = &product["product_check"]["last_check"];
        if previous.is_string() {
            sleep(Duration::from_secs(1)).await;
        }
        let fresh = api.json(Method::POST, STATUS).await?;
        if fresh["last_check"] == *previous {
            return Err(Failure::Busy);
        }
        plan(&mut item, &fresh)?;
    }
    let mut inventory = Inventory::new("opnsense", &name, item);
    inventory.boot = Some(text(&clock["boottime"])?.to_owned());
    Ok(inventory)
}

fn plan(item: &mut Component, data: &Value) -> Result<()> {
    if data["api_version"] != "2"
        || data["connection"] != "ok"
        || data["repository"] != "ok"
        || data["product_id"] != "opnsense"
        || data["product_target"] != "opnsense"
        || data["product_version"] != item.installed
        || data["product"]["product_version"] != item.installed
        || data["product"]["product_check"]["last_check"] != data["last_check"]
    {
        return Err(Failure::Failed);
    }
    text(&data["last_check"])?;
    let empty = |key: &str| data[key].as_array().is_some_and(Vec::is_empty);
    let changes = match data["status"].as_str() {
        Some("none") if empty("all_packages") && empty("all_sets") => {
            item.status = Status::Current;
            return Ok(());
        }
        Some("update") => &data["all_packages"],
        Some("upgrade") if empty("all_packages") => {
            item.major = true;
            &data["all_sets"]
        }
        _ => return Err(Failure::Failed),
    };
    item.reboot = match data["status_reboot"].as_str() {
        Some("1") => true,
        Some("0") if !item.major => false,
        _ => return Err(Failure::Invalid),
    };
    for (key, entry) in changes.as_object().ok_or(Failure::Invalid)? {
        if text(&entry["name"])? != key {
            return Err(Failure::Invalid);
        }
        item.changes.push(Change {
            name: key.clone(),
            old: text(&entry["old"])?.into(),
            new: text(&entry["new"])?.into(),
            repository: text(&entry["repository"])?.into(),
            reason: text(&entry["reason"])?.into(),
        });
    }
    if item.changes.is_empty() || item.changes.len() > 2048 {
        return Err(Failure::Invalid);
    }
    item.changes.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    let version = if item.major {
        let version = text(&data["upgrade_major_version"])?;
        if item.changes.iter().any(|change| {
            change.new != version || !matches!(change.name.as_str(), "kernel" | "base" | "packages")
        }) {
            return Err(Failure::Invalid);
        }
        version
    } else {
        item.changes
            .iter()
            .find(|c| c.name == "opnsense")
            .map_or(item.installed.as_str(), |c| c.new.as_str())
    };
    item.latest = Some(version.into());
    // OPNsense also rebuilds dependencies without bumping their version.
    // Match the explicit list, not the localized reason in all_packages.
    let reinstalls = data["reinstall_packages"].as_array().is_some_and(|list| {
        list.iter().all(|package| {
            let Some(name) = package["name"].as_str() else {
                return false;
            };
            let change = &data["all_packages"][name];
            package["repository"] == "OPNsense"
                && change["repository"] == "OPNsense"
                && change["old"] == package["version"]
                && change["new"] == package["version"]
        })
    });
    item.status = if !empty("remove_packages") || !empty("downgrade_packages") || !reinstalls {
        Status::Blocked
    } else {
        Status::Ready
    };
    Ok(())
}

fn validate_xml(xml: &str, name: &str, latest: &Value, clock: &Value) -> Option<()> {
    let options = roxmltree::ParsingOptions {
        nodes_limit: 250_000,
        ..Default::default()
    };
    let doc = roxmltree::Document::parse_with_options(xml, options).ok()?;
    let root = doc.root_element();
    let field = |parent: &str, tag: &str| {
        root.children()
            .find(|n| n.has_tag_name(parent))?
            .children()
            .find(|n| n.has_tag_name(tag))?
            .text()
    };
    if !root.has_tag_name("opnsense")
        || format!(
            "{}.{}",
            field("system", "hostname")?,
            field("system", "domain")?
        ) != name
        || field("revision", "time")? != latest["time"].as_str()?
    {
        return None;
    }
    // The download is a history entry. Verify it against the live config time,
    // in the firewall's own time zone, not the controller's.
    let iso = latest["time_iso"].as_str()?;
    let stamp: Timestamp = iso.parse().ok()?;
    let local: DateTime = iso.get(..19)?.parse().ok()?;
    let time: i64 = field("revision", "time")?.split('.').next()?.parse().ok()?;
    let mut parts = clock["config"].as_str()?.rsplitn(3, ' ');
    let year = parts.next()?;
    parts.next()?;
    let date = parts.next()?;
    (time > 0
        && stamp.as_second() == time
        && local.year().to_string() == year
        && local.strftime("%a %b %-d %-H:%M:%S").to_string() == date)
        .then_some(())
}

pub(super) async fn capture(worker: &Worker) -> Result<()> {
    worker.step("Konfiguration sichern").await;
    let api = Firewall(&worker.access);
    let name = api.name().await?;
    if worker.before.identity != format!("opnsense:{}", updater_link::checksum(name.as_bytes())) {
        return Err(Failure::Changed);
    }
    let xml = api
        .request(Method::GET, "/api/core/backup/download/this")
        .await?;
    // systemTime truncates to seconds. Read the history last so a new
    // revision within the same second also invalidates the download.
    let clock = api.json(Method::GET, CLOCK).await?;
    let backups = api
        .json(Method::GET, "/api/core/backup/backups/this")
        .await?;
    validate_xml(&xml, &name, &backups["items"][0], &clock).ok_or(Failure::Backup)?;
    Config::Opnsense(xml).save(worker).await
}

// A maintenance update runs `pkg autoremove` after upgrading. A dependency
// (e.g. openssl35 after the switch to openssl) can disappear from the local
// set even though the forecast still lists its upgrade.
fn removed_dependency(change: &Change, before: &Value, after: &Value) -> bool {
    change.repository == "OPNsense"
        && !matches!(change.name.as_str(), "opnsense" | "base" | "kernel")
        && !change.name.starts_with("os-")
        && change.old != change.new
        && after["installed"] == "0"
        && after["provided"] == "1"
        && after["repository"] == change.repository
        && after["version"] == change.new
        && before["package"].as_array().is_some_and(|packages| {
            packages.iter().any(|p| {
                p["name"] == change.name
                    && p["repository"] == change.repository
                    && p["version"] == change.old
                    && p["installed"] == "1"
                    && p["automatic"] == "1"
            })
        })
}

fn verify_packages(item: &Component, before: &Value, after: &Value) -> Result<bool> {
    let packages = after["package"].as_array().ok_or(Failure::Unknown)?;
    let mut rescan = false;
    for change in &item.changes {
        if item.major && change.name == "packages" {
            continue;
        }
        let package = packages
            .iter()
            .find(|p| p["name"] == change.name)
            .ok_or(Failure::Unknown)?;
        if package["installed"] == "1" && package["version"] == change.new {
            // Version equality alone cannot verify a same-version reinstall.
            rescan |= change.old == change.new;
        } else if removed_dependency(change, before, package) {
            rescan = true;
        } else {
            return Err(Failure::Unknown);
        }
    }
    Ok(rescan)
}

pub(super) async fn install(worker: &mut Worker, item: &Component) -> Result<Inventory> {
    worker.check(&read(&worker.access, true).await?)?;
    let before = if !item.major {
        let info = Firewall(&worker.access).json(Method::GET, INFO).await?;
        if info["product_version"] != item.installed || !info["package"].is_array() {
            return Err(Failure::Changed);
        }
        info
    } else {
        Value::Null
    };
    capture(worker).await?;
    Firewall(&worker.access).ready().await?;
    worker.installing().await;
    let api = Firewall(&worker.access);
    let endpoint = if item.major {
        "/api/core/firmware/upgrade"
    } else {
        "/api/core/firmware/update"
    };
    let response = api.json(Method::POST, endpoint).await?;
    if response["status"] != "ok" || text(&response["msg_uuid"]).is_err() {
        return Err(Failure::Unknown);
    }
    worker.step("Auf Firmware und Erreichbarkeit warten").await;
    loop {
        sleep(Duration::from_secs(12)).await;
        let Ok(log) = api
            .json(Method::GET, "/api/core/firmware/upgradestatus")
            .await
        else {
            continue;
        };
        if log["status"] == "running" || api.ready().await.is_err() {
            continue;
        }
        let Ok(inventory) = read(&worker.access, false).await else {
            continue;
        };
        if inventory.identity != worker.before.identity {
            return Err(Failure::Unknown);
        }
        if item.reboot && inventory.boot == worker.before.boot {
            continue;
        }
        if !item.reboot && log["status"] != "done" {
            return Err(Failure::Unknown);
        }
        let info = api.json(Method::GET, INFO).await?;
        if item.latest.as_ref() != Some(&inventory.components[0].installed)
            || info["product_version"] != inventory.components[0].installed
        {
            return Err(Failure::Unknown);
        }
        if verify_packages(item, &before, &info)? {
            let checked = read(&worker.access, true)
                .await
                .map_err(|_| Failure::Unknown)?;
            let firmware = &checked.components[0];
            if checked.identity != inventory.identity
                || checked.boot != inventory.boot
                || firmware.installed != inventory.components[0].installed
                // A new, unrelated package may have appeared since approval.
                || (!firmware.major
                    && firmware.changes.iter().any(|pending| {
                        item.changes.iter().any(|old| old.name == pending.name)
                    }))
            {
                return Err(Failure::Unknown);
            }
            return Ok(checked);
        }
        return Ok(inventory);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn firmware_cleanup_requires_a_known_automatic_dependency_and_a_clean_rescan() {
        let mut item = Component::new("firmware", "OPNsense", "26.7");
        item.changes.push(Change {
            name: "openssl35".into(),
            old: "3.5.7".into(),
            new: "3.5.10".into(),
            repository: "OPNsense".into(),
            reason: "upgrade".into(),
        });
        let before = json!({"package":[{
            "name":"openssl35", "version":"3.5.7", "installed":"1",
            "repository":"OPNsense", "automatic":"1"
        }]});
        let after = json!({"package":[{
            "name":"openssl35", "version":"3.5.10", "installed":"0",
            "repository":"OPNsense", "provided":"1"
        }]});
        assert_eq!(verify_packages(&item, &before, &after), Ok(true));
        let mut installed = after.clone();
        installed["package"][0]["installed"] = json!("1");
        assert_eq!(verify_packages(&item, &before, &installed), Ok(false));
        installed["package"][0]["version"] = json!("3.5.7");
        assert_eq!(
            verify_packages(&item, &before, &installed),
            Err(Failure::Unknown)
        );
        for field in ["automatic", "installed", "version", "repository"] {
            let mut changed = before.clone();
            changed["package"][0][field] = json!("0");
            assert_eq!(
                verify_packages(&item, &changed, &after),
                Err(Failure::Unknown)
            );
        }
        assert_eq!(
            verify_packages(&item, &Value::Null, &after),
            Err(Failure::Unknown)
        );
    }

    #[test]
    fn maintenance_updates_preserve_the_package_plan_and_block_destructive_changes() {
        let firmware = || Component::new("firmware", "OPNsense", "26.7.10");
        let mut data = json!({
            "api_version":"2", "connection":"ok", "repository":"ok",
            "product_id":"opnsense", "product_target":"opnsense", "product_version":"26.7.10",
            "last_check":"now", "product":{"product_version":"26.7.10","product_check":{"last_check":"now"}},
            "status":"update", "status_reboot":"0",
            "all_packages":{
                "plugin":{"name":"plugin","old":"N/A","new":"1.0","repository":"OPNsense","reason":"install"},
                "opnsense":{"name":"opnsense","old":"26.7.10","new":"26.7.11","repository":"OPNsense","reason":"upgrade"}
            },
            "all_sets":[], "remove_packages":[], "downgrade_packages":[], "reinstall_packages":[]
        });
        let mut item = firmware();
        plan(&mut item, &data).unwrap();
        assert!(item.status == Status::Ready && !item.major && !item.reboot);
        assert_eq!(item.latest.as_deref(), Some("26.7.11"));
        assert_eq!(item.changes.len(), 2);
        for key in [
            "remove_packages",
            "downgrade_packages",
            "reinstall_packages",
        ] {
            let mut item = firmware();
            data[key] = json!([{"name":"plugin"}]);
            plan(&mut item, &data).unwrap();
            assert!(item.status == Status::Blocked);
            data[key] = json!([]);
        }
        data["all_packages"]["cpdup"] = json!({
            "name":"cpdup", "old":"1.22_1", "new":"1.22_1",
            "repository":"OPNsense", "reason":"reinstall"
        });
        data["reinstall_packages"] = json!([
            {"name":"cpdup", "version":"1.22_1", "repository":"OPNsense"}
        ]);
        let mut item = firmware();
        plan(&mut item, &data).unwrap();
        assert!(item.status == Status::Ready);
        for (field, value) in [("version", "1.23"), ("repository", "local")] {
            let mut item = firmware();
            let mut changed = data.clone();
            changed["reinstall_packages"][0][field] = json!(value);
            plan(&mut item, &changed).unwrap();
            assert!(item.status == Status::Blocked);
        }
        data["product"]["product_check"]["last_check"] = json!("stale");
        assert_eq!(plan(&mut firmware(), &data), Err(Failure::Failed));
    }

    #[test]
    fn backup_must_match_the_live_revision_and_host_in_the_firewalls_time_zone() {
        let config = "<opnsense><system><hostname>fw</hostname><domain>home</domain></system>\
                      <revision><time>1767428232.47</time></revision></opnsense>";
        let entry = json!({"time":"1767428232.47","time_iso":"2026-01-03T09:17:12+01:00"});
        let current = json!({"config":"Sat Jan 3 9:17:12 CET 2026"});
        let changed = json!({"config":"Sat Jan 3 9:17:13 CET 2026"});
        let newer = json!({"time":"1767428232.48","time_iso":"2026-01-03T09:17:12+01:00"});
        assert!(validate_xml(config, "fw.home", &entry, &current).is_some());
        assert!(validate_xml(config, "fw.home", &newer, &current).is_none());
        assert!(validate_xml(config, "fw.home", &entry, &changed).is_none());
        assert!(validate_xml(config, "other.home", &entry, &current).is_none());
        assert!(validate_xml("<opnsense/>", "fw.home", &entry, &current).is_none());
    }
}
