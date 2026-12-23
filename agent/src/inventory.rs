use std::collections::BTreeMap;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use tokio::process::Command;
use tokio::time::timeout;
use updater_link::{Inventory, Service, now, service_name};

use crate::packages;

const MAX_LIST: usize = 128 * 1024;
const UNAVAILABLE: &str = "Systemdienste nicht lesbar.";

fn bounded<T: Serialize>(list: Result<Vec<T>>) -> Option<Vec<T>> {
    let list = list.ok()?;
    (serde_json::to_vec(&list).ok()?.len() <= MAX_LIST).then_some(list)
}

pub async fn read() -> Inventory {
    let (packages, services) = tokio::join!(packages::installed(), services());
    Inventory {
        checked: now(),
        packages: bounded(packages),
        services: bounded(services),
    }
}

fn systemctl() -> Command {
    let mut command = Command::new("systemctl");
    command
        .env("LC_ALL", "C")
        .args(["--no-ask-password", "--no-pager", "--no-legend", "--plain"])
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    command
}

async fn list(verb: &str) -> Result<String> {
    let output = timeout(
        Duration::from_secs(10),
        systemctl()
            .args([verb, "--type=service", "--all"])
            .kill_on_drop(true)
            .output(),
    )
    .await
    .context(UNAVAILABLE)?
    .context(UNAVAILABLE)?;
    ensure!(output.status.success(), UNAVAILABLE);
    String::from_utf8(output.stdout).context(UNAVAILABLE)
}

async fn services() -> Result<Vec<Service>> {
    let (files, units) = tokio::try_join!(list("list-unit-files"), list("list-units"))?;
    let mut entries = BTreeMap::new();
    for line in files.lines() {
        let mut fields = line.split_whitespace();
        if let (Some(unit), Some(state)) = (fields.next(), fields.next())
            && service_name(unit)
            && !matches!(state, "alias" | "masked" | "masked-runtime" | "bad")
        {
            entries.insert(unit, false);
        }
    }
    for line in units.lines() {
        let mut fields = line.split_whitespace();
        if let (Some(unit), Some("loaded"), Some(state)) =
            (fields.next(), fields.next(), fields.next())
            && service_name(unit)
        {
            entries.insert(unit, matches!(state, "active" | "activating" | "reloading"));
        }
    }
    Ok(entries
        .into_iter()
        .map(|(unit, active)| Service {
            unit: unit.into(),
            active,
        })
        .collect())
}

pub async fn start(unit: &str) -> Result<String> {
    ensure!(
        services()
            .await?
            .iter()
            .any(|s| s.unit == unit && !s.active),
        "Dienst nicht gefunden oder bereits aktiv."
    );
    let status = systemctl()
        .args(["start", unit])
        .status()
        .await
        .context(UNAVAILABLE)?;
    ensure!(
        status.success(),
        "Start von {unit} fehlgeschlagen. Dienstprotokoll prüfen."
    );
    Ok(format!("{unit} gestartet."))
}
