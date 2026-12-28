use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::sleep;
use uuid::Uuid;

use super::{
    Access, Component, Failure, Inventory, Result, Status, client::Socket, jobs::Worker, text,
};

struct Supervisor(Socket);

impl Supervisor {
    async fn connect(access: &Access) -> Result<Self> {
        let mut ws = access.endpoint().socket("/api/websocket").await?;
        if ws.receive(10).await?["type"] != "auth_required" {
            return Err(Failure::Invalid);
        }
        ws.send(json!({"type": "auth", "access_token": access.secret}))
            .await?;
        if ws.receive(10).await?["type"] != "auth_ok" {
            return Err(Failure::Auth);
        }
        Ok(Self(ws))
    }

    async fn request(
        &mut self,
        method: &str,
        endpoint: &str,
        data: Value,
        seconds: u64,
    ) -> Result<Value> {
        let mut response = self
            .0
            .call(
                json!({
                    "type": "supervisor/api", "method": method, "endpoint": endpoint,
                    "data": data, "timeout": seconds,
                }),
                seconds + 10,
            )
            .await?;
        if response["type"] != "result" {
            return Err(Failure::Invalid);
        }
        if response["success"] != true {
            return Err(match response["error"]["code"].as_str() {
                Some("unauthorized") => Failure::Auth,
                Some("unknown_command") => Failure::Invalid,
                _ => Failure::Failed,
            });
        }
        Ok(response["result"].take())
    }

    async fn get(&mut self, endpoint: &str) -> Result<Value> {
        self.request("get", endpoint, json!({}), 20).await
    }

    async fn inventory(&mut self, reload: bool) -> Result<Inventory> {
        let info = self.get("/info").await?;
        if reload {
            self.request("post", "/reload_updates", json!({}), 120)
                .await?;
            // Supervisor refreshes Core, OS and itself separately from App repositories.
            self.request("post", "/store/reload", json!({}), 120)
                .await?;
        }
        let supervisor = self.get("/supervisor/info").await?;
        let core = self.get("/core/info").await?;
        let os = self.get("/os/info").await?;
        let apps = self.get("/addons").await?;
        inventory(&info, &supervisor, &core, &os, &apps)
    }

    async fn backup(
        &mut self,
        worker: &Worker,
        before: &Inventory,
        password: String,
    ) -> Result<Inventory> {
        worker
            .step("Vollständiges Backup erstellen und prüfen")
            .await;
        let name = format!("Kernfyr {}", Uuid::new_v4());
        let result = self
            .request(
                "post",
                "/backups/new/full",
                json!({
                    "name": name, "password": password, "background": false,
                    "homeassistant_exclude_database": false,
                }),
                2400,
            )
            .await
            .map_err(|_| Failure::Backup)?;
        let slug = slug(&result["slug"]).map_err(|_| Failure::Backup)?;
        let backup = self
            .get(&format!("/backups/{slug}/info"))
            .await
            .map_err(|_| Failure::Backup)?;
        verify_backup(&backup, before, &name, slug)?;
        // The archive stays on Home Assistant. Only record when it was verified.
        worker.backup_saved(None).await?;
        // Supervisor can finish the backup even if an App failed to restart.
        let current = self.inventory(false).await?;
        if current.identity != before.identity {
            return Err(Failure::Changed);
        }
        if !apps_recovered(before, &current) {
            return Err(Failure::BackupApps);
        }
        Ok(current)
    }
}

fn slug(value: &Value) -> Result<&str> {
    text(value)?
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        .then(|| value.as_str())
        .flatten()
        .ok_or(Failure::Invalid)
}

fn component(id: &str, name: &str, data: &Value, allowed: bool) -> Result<Component> {
    let mut item = Component::new(id, name, text(&data["version"])?);
    item.latest = text(&data["version_latest"]).ok().map(str::to_owned);
    item.status = match (data["update_available"].as_bool(), item.latest.as_deref()) {
        (Some(true), Some(version)) if version != item.installed && allowed => Status::Ready,
        (Some(false), Some(version)) if version == item.installed => Status::Current,
        _ if !allowed => Status::Blocked,
        _ => Status::Unknown,
    };
    Ok(item)
}

fn inventory(
    info: &Value,
    supervisor: &Value,
    core: &Value,
    os: &Value,
    apps: &Value,
) -> Result<Inventory> {
    let machine = text(&info["machine_id"])?;
    if info["homeassistant"] != core["version"]
        || info["supervisor"] != supervisor["version"]
        || info["hassos"] != os["version"] && os["version_pending"].is_null()
    {
        return Err(Failure::Changed);
    }
    let allowed = supervisor["healthy"] == true
        && supervisor["supported"] == true
        && info["channel"] == "stable"
        && info["state"] == "running"
        && os.get("version_pending").is_some_and(Value::is_null);
    let mut inventory = Inventory::new(
        "home_assistant",
        machine,
        component("core", "Home Assistant Core", core, allowed)?,
    );
    inventory.boot = Some(text(&os["boot"])?.to_owned());
    let mut system = component("os", "Home Assistant OS", os, allowed)?;
    system.reboot = true;
    if !os["version_pending"].is_null() {
        system.installed = text(&info["hassos"])?.into();
        system.latest = Some(text(&os["version_pending"])?.into());
        system.status = Status::Pending;
    }
    inventory.components.push(system);
    inventory
        .components
        .push(component("supervisor", "Supervisor", supervisor, allowed)?);
    let apps = apps["addons"]
        .as_array()
        .filter(|v| v.len() <= 512)
        .ok_or(Failure::Invalid)?;
    for app in apps {
        let id = format!("app:{}", slug(&app["slug"])?);
        let running = match app["state"].as_str() {
            Some("started") => Some(true),
            Some("stopped") => Some(false),
            _ => None,
        };
        let available = app["available"] == true
            && app["detached"] == false
            && app["system_managed"] == false
            && running.is_some();
        let mut item = component(&id, text(&app["name"])?, app, allowed && available)?;
        item.app_running = running;
        inventory.components.push(item);
    }
    let apps = &mut inventory.components[3..];
    apps.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    if apps.windows(2).any(|pair| pair[0].id == pair[1].id) {
        return Err(Failure::Invalid);
    }
    Ok(inventory)
}

fn apps_recovered(before: &Inventory, current: &Inventory) -> bool {
    before
        .components
        .iter()
        .filter(|item| item.app_running == Some(true))
        .all(|item| {
            current
                .components
                .iter()
                .any(|c| c.id == item.id && c.app_running == Some(true))
        })
}

fn verify_backup(backup: &Value, before: &Inventory, name: &str, slug: &str) -> Result<()> {
    // Supervisor can finish a full backup even when an individual folder failed.
    let folders = backup["folders"].as_array().ok_or(Failure::Backup)?;
    let has_folder = |name: &str| folders.iter().any(|folder| folder == name);
    if !["share", "ssl", "media"].into_iter().all(has_folder)
        || !(has_folder("addons/local") || has_folder("apps/local"))
    {
        return Err(Failure::Backup);
    }
    let apps = backup
        .get("addons")
        .or_else(|| backup.get("apps"))
        .and_then(Value::as_array)
        .ok_or(Failure::Backup)?;
    if backup["name"] != name
        || backup["slug"] != slug
        || backup["type"] != "full"
        || backup["protected"] != true
        || backup["homeassistant_exclude_database"] != false
        || backup["size_bytes"].as_u64().unwrap_or_default() == 0
        || !before.components.iter().all(|item| match item.id.as_str() {
            "core" => backup["homeassistant"] == item.installed,
            "supervisor" => backup["supervisor_version"] == item.installed,
            "os" => true,
            id => id.strip_prefix("app:").is_some_and(|id| {
                apps.iter()
                    .any(|app| app["slug"] == id && app["version"] == item.installed)
            }),
        })
    {
        return Err(Failure::Backup);
    }
    Ok(())
}

pub(super) async fn read(access: &Access, scan: bool) -> Result<Inventory> {
    Supervisor::connect(access).await?.inventory(scan).await
}

pub(super) async fn save(worker: &Worker, password: String) -> Result<Inventory> {
    let mut api = Supervisor::connect(&worker.access).await?;
    let current = api.inventory(false).await?;
    if current.identity != worker.before.identity {
        return Err(Failure::Changed);
    }
    api.backup(worker, &current, password).await
}

pub(super) async fn install(
    worker: &mut Worker,
    item: &Component,
    password: String,
) -> Result<Inventory> {
    let mut api = Supervisor::connect(&worker.access).await?;
    worker.check(&api.inventory(false).await?)?;
    let after_backup = api.backup(worker, &worker.before, password).await?;
    worker.check(&after_backup)?;
    let version = item.latest.as_deref().ok_or(Failure::Changed)?;
    let (path, data) = match item.id.as_str() {
        "core" => (
            "/core/update".into(),
            json!({"version": version, "backup": false}),
        ),
        "os" => ("/os/update".into(), json!({"version": version})),
        "supervisor" => ("/supervisor/update".into(), json!({})),
        id => {
            let app = id.strip_prefix("app:").ok_or(Failure::Changed)?;
            (format!("/addons/{app}/update"), json!({"backup": false}))
        }
    };
    worker.installing().await;
    // Core can close the socket while updating. Never retry a write.
    let response = api.request("post", &path, data, 1800).await;
    if item.id == "os" {
        response.map_err(|_| Failure::Unknown)?;
        let pending = api.inventory(false).await?;
        let os = &pending.components[1];
        if pending.identity != worker.before.identity
            || pending.boot != worker.before.boot
            || os.status != Status::Pending
            || os.latest != item.latest
            || os.installed != item.installed
        {
            return Err(Failure::Unknown);
        }
        worker.step("Home Assistant OS neu starten").await;
        let _ = api.request("post", "/host/reboot", json!({}), 60).await;
    } else if let Err(error) = response
        && !matches!(error, Failure::Connection | Failure::Timeout)
    {
        return Err(Failure::Unknown);
    }
    drop(api);
    worker
        .step("Auf Erreichbarkeit und Zielversion warten")
        .await;
    let mut app_checks = 0;
    loop {
        sleep(Duration::from_secs(12)).await;
        let current = match read(&worker.access, false).await {
            Ok(data) => data,
            Err(Failure::Auth | Failure::Trust) => return Err(Failure::Unknown),
            Err(_) => continue,
        };
        if current.identity != worker.before.identity {
            return Err(Failure::Unknown);
        }
        if (!item.reboot || current.boot != worker.before.boot)
            && current
                .components
                .iter()
                .any(|c| c.id == item.id && c.installed == version && c.status != Status::Pending)
        {
            if apps_recovered(&worker.before, &current) {
                return Ok(current);
            }
            if app_checks == 0 {
                worker.step("Auf zuvor laufende Apps warten").await;
            }
            if app_checks == 25 {
                return Err(Failure::UpdateApps);
            }
            app_checks += 1;
        }
    }
}
