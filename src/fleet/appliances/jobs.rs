use std::sync::Arc;
use std::time::Duration;

use laravel::prelude::*;
use laravel::{db, task};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::time::timeout;
use updater_link::now;
use uuid::Uuid;

use super::super::{RETENTION, queued};
use super::{
    Access, Appliance, Component, Failure, Fleet, Inventory, Kind, Result, Status, body,
    configuration, dsm, form_errors, homeassistant, openwrt, opnsense, pfsense, truenas, unraid,
};

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Order {
    Scan {},
    Backup {
        backup_password: Option<String>,
    },
    Download {
        plan: Uuid,
        version: String,
    },
    Upgrade {
        plan: Uuid,
        component: String,
        version: String,
        confirmed: bool,
        reboot: bool,
        major: bool,
        #[serde(default)]
        allow_latest: bool,
        #[serde(default)]
        backup_confirmed: bool,
        staged_version: Option<String>,
        #[serde(default)]
        allow_staged: bool,
        backup_password: Option<String>,
    },
}

#[derive(Deserialize, Serialize)]
pub(super) struct Progress {
    job: Job,
    started: i64,
    step: String,
}

#[derive(Deserialize, Serialize)]
struct Job {
    id: Uuid,
    action: Action,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind")]
enum Action {
    #[serde(rename = "appliance_scan")]
    Scan,
    #[serde(rename = "appliance_backup")]
    Backup,
    #[serde(rename = "appliance_download")]
    Download { version: String },
    #[serde(rename = "appliance_upgrade")]
    Upgrade {
        name: String,
        from: String,
        to: String,
    },
}

enum Operation {
    Scan,
    Backup,
    Download,
    FullBackup(String),
    Upgrade {
        index: usize,
        password: Option<String>,
    },
}

fn valid_password(password: &str) -> bool {
    password.len() <= 128
        && password.chars().count() >= 12
        && password.trim() == password
        && !password.chars().any(char::is_control)
}

impl Appliance {
    fn approve(&self, order: Order) -> Result<(Action, Operation)> {
        let report = &self.report;
        match order {
            Order::Scan {} => Ok((Action::Scan, Operation::Scan)),
            Order::Backup { backup_password } => match (report.kind, backup_password) {
                (Kind::Opnsense | Kind::Pfsense | Kind::Openwrt, None) => {
                    Ok((Action::Backup, Operation::Backup))
                }
                (Kind::HomeAssistant, Some(password)) if valid_password(&password) => {
                    Ok((Action::Backup, Operation::FullBackup(password)))
                }
                _ => Err(Failure::Backup),
            },
            Order::Download { plan, version }
                if report.kind == Kind::DsmHttps
                    && self.plan_at(now()) == Some(plan)
                    && matches!(report.inventory.components.as_slice(), [item]
                        if item.status == Status::Download && item.latest.as_ref() == Some(&version)) =>
            {
                Ok((Action::Download { version }, Operation::Download))
            }
            Order::Upgrade {
                plan,
                component,
                version,
                confirmed: true,
                reboot,
                major,
                allow_latest,
                backup_confirmed,
                staged_version,
                allow_staged,
                backup_password,
            } if self.plan_at(now()) == Some(plan) => {
                let (index, item) = report
                    .inventory
                    .components
                    .iter()
                    .enumerate()
                    .find(|(_, item)| {
                        item.id == component
                            && item.status == Status::Ready
                            && item.latest.as_ref() == Some(&version)
                            && item.reboot == reboot
                            && item.major == major
                    })
                    .ok_or(Failure::Changed)?;
                let latest_only = matches!(report.kind, Kind::Opnsense | Kind::Pfsense)
                    || (report.kind == Kind::HomeAssistant
                        && (item.id == "supervisor" || item.id.starts_with("app:")));
                let expected_staged = (report.kind == Kind::DsmHttps).then_some(&version);
                if latest_only != allow_latest
                    || staged_version.as_ref() != expected_staged
                    || allow_staged != expected_staged.is_some()
                {
                    return Err(Failure::Changed);
                }
                match (report.kind, &backup_password) {
                    (Kind::HomeAssistant, Some(pw)) if valid_password(pw) => {}
                    (Kind::Opnsense | Kind::Truenas | Kind::Openwrt | Kind::Pfsense, None) => {}
                    (Kind::UnraidSsh | Kind::DsmHttps, None) if backup_confirmed => {}
                    (Kind::Unraid | Kind::Dsm, _) => return Err(Failure::Changed),
                    _ => return Err(Failure::Backup),
                }
                Ok((
                    Action::Upgrade {
                        name: item.name.clone(),
                        from: item.installed.clone(),
                        to: version,
                    },
                    Operation::Upgrade {
                        index,
                        password: backup_password,
                    },
                ))
            }
            _ => Err(Failure::Changed),
        }
    }
}

pub(crate) async fn dispatch(
    Params(id): Params<String>,
    fleet: Inject<Fleet>,
    request: Request,
) -> laravel::Result<Response> {
    let problem = form_errors(&request, "action");
    let Some(order) = body(&request) else {
        return Ok(problem(422, "Auftrag ungültig."));
    };
    let fleet = Arc::<Fleet>::from(fleet);
    let mut registry = fleet.live.lock().await;
    let Some(device) = registry.appliances.get_mut(&id) else {
        return Ok(problem(404, "Zielsystem nicht gefunden."));
    };
    if device.busy() {
        return Ok(problem(409, "Es läuft bereits ein Auftrag."));
    }
    let (action, operation) = match device.approve(order) {
        Ok(approved) => approved,
        Err(e) => return Ok(problem(409, e.message())),
    };
    let access = match device.access() {
        Ok(access) => access,
        Err(error) => return Ok(problem(409, error.message())),
    };
    let job = Uuid::new_v4();
    // Persist the consumed approval before any side effect. Never replay on startup.
    let previous = device.report.plan.take();
    device.report.running = Some(Progress {
        job: Job { id: job, action },
        started: now(),
        step: "Gerät prüfen".into(),
    });
    let snapshot = serde_json::to_string(&device.report)?;
    let saved =
        db::query!("UPDATE targets SET report = {snapshot} WHERE id = {id} AND access IS NOT NULL")
            .update()
            .await;
    if !matches!(saved, Ok(1)) {
        device.report.running = None;
        device.report.plan = previous;
        return Ok(problem(503, Failure::Storage.message()));
    }
    let before = device.report.inventory.clone();
    registry.revision = Uuid::new_v4();
    drop(registry);
    let worker = Worker {
        fleet,
        id,
        access,
        before,
        sent: false,
    };
    drop(task::spawn(worker.run(operation)));
    Ok(queued(&request, job))
}

pub(super) struct Worker {
    pub(super) fleet: Arc<Fleet>,
    pub(super) id: String,
    pub(super) access: Access,
    pub(super) before: Inventory,
    sent: bool,
}

impl Worker {
    pub(super) async fn step(&self, message: &'static str) {
        let mut registry = self.fleet.live.lock().await;
        if let Some(device) = registry.appliances.get_mut(&self.id)
            && let Some(progress) = &mut device.report.running
        {
            progress.step = message.into();
            registry.revision = Uuid::new_v4();
        }
    }

    pub(super) async fn installing(&mut self) {
        self.step("Update installieren").await;
        self.sent = true;
    }

    // Only an acknowledged DSM download may be picked up on a later scan.
    // Keep the offer and the running job together, also across a restart.
    pub(super) async fn download_started(&self) -> Result<()> {
        let id = &self.id;
        let mut registry = self.fleet.live.lock().await;
        let device = registry.appliances.get_mut(id).ok_or(Failure::Storage)?;
        device.report.inventory.components[0].status = Status::Downloading;
        let report = serde_json::to_string(&device.report).map_err(|_| Failure::Storage)?;
        let saved = db::query!(
            "UPDATE targets SET report = {report} WHERE id = {id} AND access IS NOT NULL"
        )
        .update()
        .await
        .map_err(|_| Failure::Storage)?;
        if saved != 1 {
            return Err(Failure::Storage);
        }
        registry.revision = Uuid::new_v4();
        Ok(())
    }

    pub(super) async fn backup_saved(&self, encrypted: Option<String>) -> Result<()> {
        let id = &self.id;
        let at = now();
        let saved = db::query!("UPDATE targets SET backup = {encrypted}, backup_at = {at} WHERE id = {id} AND access IS NOT NULL")
            .update().await.map_err(|_| Failure::Storage)?;
        if saved != 1 {
            return Err(Failure::Storage);
        }
        let mut registry = self.fleet.live.lock().await;
        let device = registry.appliances.get_mut(id).ok_or(Failure::Storage)?;
        device.backup_at = Some(at);
        registry.revision = Uuid::new_v4();
        Ok(())
    }

    pub(super) fn check(&self, inventory: &Inventory) -> Result<()> {
        if inventory != &self.before {
            return Err(Failure::Changed);
        }
        Ok(())
    }

    async fn execute(&mut self, operation: Operation) -> Result<Inventory> {
        match operation {
            Operation::Scan if self.access.kind == Kind::DsmHttps => dsm::scan(self).await,
            Operation::Scan => self.access.read(true).await,
            Operation::Download => dsm::download(self).await,
            Operation::Backup => configuration::save(self).await,
            Operation::FullBackup(password) => homeassistant::save(self, password).await,
            Operation::Upgrade { index, password } => {
                let item: Component = self.before.components[index].clone();
                match self.access.kind {
                    Kind::Opnsense => opnsense::install(self, &item).await,
                    Kind::Openwrt => openwrt::install(self, &item).await,
                    Kind::HomeAssistant => {
                        homeassistant::install(self, &item, password.ok_or(Failure::Backup)?).await
                    }
                    Kind::Truenas => truenas::install(self, &item).await,
                    Kind::Pfsense => pfsense::install(self, &item).await,
                    Kind::UnraidSsh => unraid::install(self, &item).await,
                    Kind::DsmHttps => dsm::install(self, &item).await,
                    Kind::Unraid | Kind::Dsm => Err(Failure::Changed),
                }
            }
        }
    }

    async fn run(mut self, operation: Operation) {
        let scan = matches!(operation, Operation::Scan | Operation::Download);
        let seconds = match operation {
            Operation::Upgrade { .. } => 5400,
            Operation::FullBackup(_) | Operation::Download => 2700,
            Operation::Scan if self.access.kind == Kind::HomeAssistant => 420,
            _ => 240,
        };
        let result = timeout(Duration::from_secs(seconds), self.execute(operation))
            .await
            .unwrap_or(Err(Failure::Timeout));
        let result = match result {
            Ok(data) if data.identity != self.before.identity => Err(Failure::Changed),
            Err(error) if self.sent && !matches!(error, Failure::Failed | Failure::UpdateApps) => {
                Err(Failure::Unknown)
            }
            other => other,
        };
        let mut registry = self.fleet.live.lock().await;
        if let Some(device) = registry.appliances.get_mut(&self.id) {
            if finish(device, result, scan).await.is_err() {
                if let Some(progress) = &mut device.report.running {
                    progress.step = Failure::Storage.message().into();
                }
                tracing::error!(target_id = self.id, "appliance.result_not_stored");
            }
            registry.revision = Uuid::new_v4();
        }
    }
}

pub(super) async fn finish(
    device: &mut Appliance,
    result: Result<Inventory>,
    scan: bool,
) -> laravel::Result<()> {
    let Some(progress) = &device.report.running else {
        return Ok(());
    };
    let recorded = now();
    let mut seen = device.seen;
    let mut plan = None;
    let (code, detail, inventory) = match result {
        Ok(data) => {
            seen = recorded;
            if scan
                && data
                    .components
                    .iter()
                    .any(|c| matches!(c.status, Status::Ready | Status::Download))
            {
                plan = Some(Uuid::new_v4());
            }
            let detail = match &progress.job.action {
                Action::Scan => "Geräteprüfung abgeschlossen.",
                Action::Download { .. } => {
                    "Download abgeschlossen. Prüfe die Paketversion in DSM vor der Installation."
                }
                Action::Backup if device.report.kind == Kind::HomeAssistant => {
                    "Vollständiges Backup auf Home Assistant bestätigt."
                }
                Action::Backup => "Konfigurationsstand verschlüsselt gespeichert.",
                Action::Upgrade { .. } => "Zielversion auf dem Gerät bestätigt.",
            };
            ("success", detail, data)
        }
        Err(error) => (
            if error == Failure::Unknown {
                "unknown"
            } else {
                "error"
            },
            error.message(),
            device.report.inventory.clone(),
        ),
    };
    let id = &device.id;
    let job = progress.job.id.to_string();
    let last = json!({
        "progress": progress, "finished": recorded, "result": code, "detail": detail, "changes": []
    });
    let outcome = last.to_string();
    let report = super::Report {
        kind: device.report.kind,
        inventory,
        plan,
        running: None,
        last: Some(last),
    };
    let snapshot = serde_json::to_string(&report)?;
    db::transaction(async |tx| {
        db::query!(tx, "UPDATE targets SET report = {snapshot}, seen = {seen} WHERE id = {id}")
            .update().await?;
        db::query!(tx,
            "INSERT INTO runs (target, job, recorded, outcome) VALUES ({id}, {job}, {recorded}, {outcome})
             ON CONFLICT(target, job) DO NOTHING"
        ).insert().await?;
        let cutoff = recorded - RETENTION;
        db::query!(tx, "DELETE FROM runs WHERE recorded < {cutoff}").delete().await?;
        Ok(())
    }).await?;
    device.report = report;
    device.seen = seen;
    Ok(())
}
