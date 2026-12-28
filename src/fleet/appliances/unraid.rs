use std::time::Duration;

use semver::Version;
use serde::Deserialize;
use tokio::time::sleep;
use uuid::Uuid;

use super::{
    Access, Component, Failure, Inventory, Result, Status, jobs::Worker, monitors::ssh_script,
    valid_digest,
};

// Run on the NAS so that the license file never travels through Kernfyr.
const UPDATE: &str = include_str!("unraid.php");

#[derive(Deserialize)]
struct State {
    uuid: Uuid,
    boot: Uuid,
    version: Version,
    blocked: bool,
    latest: Option<Version>,
    release: Option<String>,
}

fn inventory(state: State) -> Result<Inventory> {
    if state.uuid.is_nil() || state.uuid.is_max() || state.boot.is_nil() || state.boot.is_max() {
        return Err(Failure::Invalid);
    }
    let mut item = Component::new("system", "Unraid", &state.version.to_string());
    if state.blocked {
        item.status = Status::Blocked;
    } else if let Some(latest) = state.latest {
        let stable = |v: &Version| v.major == 7 && v.pre.is_empty() && v.build.is_empty();
        item.train = Some("stable".into());
        item.latest = Some(latest.to_string());
        item.status = if !stable(&state.version) || !stable(&latest) || latest < state.version {
            Status::Manual
        } else if latest == state.version {
            Status::Current
        } else if state.release.as_deref().is_some_and(valid_digest) {
            item.release = state.release;
            item.reboot = true;
            item.major = latest.minor != state.version.minor;
            Status::Ready
        } else {
            Status::Blocked
        };
    }
    let mut inventory = Inventory::new("unraid", &state.uuid.to_string(), item);
    inventory.boot = Some(state.boot.to_string());
    Ok(inventory)
}

pub(super) async fn read(access: &Access, scan: bool) -> Result<Inventory> {
    let command = if scan {
        "/usr/bin/php -- scan"
    } else {
        "/usr/bin/php -- probe"
    };
    let (code, data) = ssh_script(access, command, UPDATE).await?;
    match code {
        0 => inventory(serde_json::from_str(&data).map_err(|_| Failure::Invalid)?),
        77 => Err(Failure::Auth),
        75 => Err(Failure::Busy),
        _ => Err(Failure::Failed),
    }
}

pub(super) async fn install(worker: &mut Worker, item: &Component) -> Result<Inventory> {
    worker.check(&read(&worker.access, true).await?)?;
    let release = item
        .release
        .as_deref()
        .filter(|s| valid_digest(s))
        .ok_or(Failure::Changed)?;
    let version = item.latest.as_deref().ok_or(Failure::Changed)?;
    let command = format!("nohup /usr/bin/php -- install {release}");
    worker.installing().await;
    match ssh_script(&worker.access, &command, UPDATE).await {
        Ok((0, _)) | Err(Failure::Connection) => {}
        Ok((1, _)) => return Err(Failure::Failed),
        _ => return Err(Failure::Unknown),
    }
    worker
        .step("Auf Erreichbarkeit und Zielversion warten")
        .await;
    loop {
        sleep(Duration::from_secs(15)).await;
        match worker.access.probe().await {
            Err(Failure::Connection | Failure::Timeout | Failure::Busy) => continue,
            Ok(current) if current.boot == worker.before.boot => continue,
            Ok(current)
                if current.identity == worker.before.identity
                    && current.components[0].installed == version
                    && current.components[0].status != Status::Blocked =>
            {
                return Ok(current);
            }
            _ => return Err(Failure::Unknown),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_verified_newer_stable_release_can_be_approved() {
        let uuid = Uuid::new_v4();
        let boot = Uuid::new_v4();
        let plan = |version: &str, release: &str, blocked: bool| {
            let state = serde_json::from_value(json!({
                "uuid": uuid, "boot": boot, "version": "7.4.0", "latest": version,
                "release": release, "blocked": blocked,
            }))
            .unwrap();
            inventory(state).unwrap().components.remove(0)
        };
        let release = "ab".repeat(32);
        let ready = plan("7.4.1", &release, false);
        assert!(ready.status == Status::Ready && ready.reboot && !ready.major);
        assert!(plan("7.5.0", &release, false).major);
        assert!(plan("7.4.0", &release, false).status == Status::Current);
        assert!(plan("7.4.1", &release, true).status == Status::Blocked);
        assert!(plan("7.4.1", &format!("{};", &release[1..]), false).status == Status::Blocked);
        for manual in ["7.3.0", "7.4.1-rc.1", "7.4.1+build", "8.0.0"] {
            assert!(plan(manual, &release, false).status == Status::Manual);
        }
    }
}
