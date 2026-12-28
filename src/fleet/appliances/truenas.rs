use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::sleep;

use super::{
    Access, Component, Failure, Inventory, Result, Status, client::Socket, jobs::Worker, text,
};

struct Nas(Socket);

impl Nas {
    async fn connect(access: &Access) -> Result<Self> {
        let mut nas = Self(access.endpoint().socket("/api/current").await?);
        let auth = nas.call("auth.login_ex", json!([{
            "mechanism": "API_KEY_PLAIN", "username": access.username, "api_key": access.secret
        }])).await?;
        if auth["response_type"] != "SUCCESS" {
            return Err(Failure::Auth);
        }
        Ok(nas)
    }

    async fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        let mut reply = self
            .0
            .call(
                json!({
                    "jsonrpc": "2.0", "method": method, "params": params
                }),
                120,
            )
            .await?;
        if reply["jsonrpc"] != "2.0" {
            return Err(Failure::Invalid);
        }
        if !reply["error"].is_null() {
            return Err(Failure::Failed);
        }
        reply
            .get_mut("result")
            .map(Value::take)
            .ok_or(Failure::Invalid)
    }

    async fn inventory(&mut self, scan: bool) -> Result<Inventory> {
        let host = self.call("system.host_id", json!([])).await?;
        let info = self.call("system.info", json!([])).await?;
        let reboot = self.call("system.reboot.info", json!([])).await?;
        if !info.get("license").is_some_and(Value::is_null) {
            // Enterprise and HA require a separate failover workflow.
            return Err(Failure::Invalid);
        }
        let mut item = Component::new(
            "system",
            "TrueNAS Community Edition",
            text(&info["version"])?,
        );
        if !reboot["reboot_required_reasons"]
            .as_array()
            .ok_or(Failure::Invalid)?
            .is_empty()
        {
            item.status = Status::Pending;
        } else if scan {
            let status = self.call("update.status", json!([])).await?;
            plan(&mut item, &status)?;
        }
        let mut inventory = Inventory::new("truenas", text(&host)?, item);
        inventory.boot = Some(text(&reboot["boot_id"])?.to_owned());
        Ok(inventory)
    }
}

fn plan(item: &mut Component, response: &Value) -> Result<()> {
    if response["code"] != "NORMAL" || !response["error"].is_null() {
        return Err(Failure::Failed);
    }
    if !response["update_download_progress"].is_null() {
        return Err(Failure::Busy);
    }
    let status = &response["status"];
    let current = &status["current_version"];
    let train = text(&current["train"])?;
    let next = status.get("new_version").ok_or(Failure::Invalid)?;
    if next.is_null() {
        item.status = Status::Current;
        return Ok(());
    }
    let target = text(&next["manifest"]["train"])?;
    let version = text(&next["version"])?;
    if next["manifest"]["version"] != version || version == item.installed {
        return Err(Failure::Invalid);
    }
    item.latest = Some(version.into());
    item.train = Some(target.into());
    item.major = train != target;
    item.reboot = true;
    item.status = if current["matches_profile"] == true {
        Status::Ready
    } else {
        Status::Blocked
    };
    Ok(())
}

pub(super) async fn read(access: &Access, scan: bool) -> Result<Inventory> {
    Nas::connect(access).await?.inventory(scan).await
}

pub(super) async fn install(worker: &mut Worker, item: &Component) -> Result<Inventory> {
    let mut nas = Nas::connect(&worker.access).await?;
    worker.check(&nas.inventory(true).await?)?;
    worker.installing().await;
    let job = nas
        .call(
            "update.run",
            json!([{
                "version": item.latest, "train": item.train, "reboot": true
            }]),
        )
        .await?
        .as_u64()
        .ok_or(Failure::Unknown)?;
    worker.step("Auf TrueNAS und Neustart warten").await;
    loop {
        sleep(Duration::from_secs(12)).await;
        let jobs = nas.call("core.get_jobs", json!([[["id", "=", job]]])).await;
        // Jobs are lost across a reboot. Only the new boot and version prove success.
        let Ok(jobs) = jobs else { break };
        let state = &jobs[0];
        if state["id"] != job || state["method"] != "update.run" {
            break;
        }
        match state["state"].as_str() {
            Some("WAITING" | "RUNNING") => continue,
            Some("FAILED" | "ABORTED") => return Err(Failure::Failed),
            _ => break,
        }
    }
    drop(nas);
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
        if current.boot != worker.before.boot {
            if item.latest.as_ref() != Some(&current.components[0].installed)
                || current.components[0].status == Status::Pending
            {
                return Err(Failure::Unknown);
            }
            return Ok(current);
        }
    }
}
