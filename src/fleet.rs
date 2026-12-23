use std::collections::BTreeMap;
use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use laravel::prelude::*;
use laravel::{db, task};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::{Mutex, mpsc};
use tokio::time::{self, Instant};
use updater_link::{Action, Channel, Command, Event, Identity, Job, Pin, Report, checksum, now};
use uuid::Uuid;

use crate::problem;

pub const BINARY: &str = "dist/updater-agent";
pub const INSTALLER: &str = "agent/install.sh";
const RETENTION: i64 = 30 * 24 * 3600;

pub struct Fleet {
    identity: Identity,
    binary_hash: String,
    installer_hash: String,
    live: Mutex<Registry>,
}

#[derive(Default)]
struct Registry {
    revision: Uuid,
    targets: BTreeMap<String, Target>,
}

#[derive(db::FromRow)]
struct Stored {
    id: String,
    label: String,
    host: String,
    port: i64,
    pin: String,
    seen: i64,
    report: String,
}

#[derive(Serialize)]
struct Target {
    id: String,
    label: String,
    host: String,
    port: u16,
    pin: String,
    seen: i64,
    report: Box<Report>,
    online: bool,
    queued: Option<Job>,
    notice: Option<&'static str>,
    #[serde(skip)]
    sender: Option<mpsc::Sender<Job>>,
}

impl Target {
    fn busy(&self) -> bool {
        self.queued.is_some()
            || self.report.state.running.is_some()
            || self.report.state.pending_ack
    }

    fn matches(&self, job: Uuid) -> bool {
        let state = &self.report.state;
        state.running.as_ref().is_some_and(|p| p.job.id == job)
            || state
                .last
                .as_ref()
                .is_some_and(|r| r.progress.job.id == job)
    }
}

impl Fleet {
    pub async fn load() -> laravel::Result<Self> {
        Ok(Self {
            identity: Identity::load(Path::new("storage/identity.pem"))?,
            binary_hash: checksum(&tokio::fs::read(BINARY).await?),
            installer_hash: checksum(&tokio::fs::read(INSTALLER).await?),
            live: Mutex::new(Registry {
                revision: Uuid::new_v4(),
                ..Registry::default()
            }),
        })
    }

    pub async fn start(self: &Arc<Self>) -> laravel::Result<()> {
        prune().await?;
        let records = db::query!("SELECT * FROM targets")
            .select_as::<Stored>()
            .await?;
        for row in records {
            let target = Target {
                id: row.id,
                label: row.label,
                host: row.host,
                port: u16::try_from(row.port)?,
                pin: row.pin,
                seen: row.seen,
                report: serde_json::from_str(&row.report)?,
                online: false,
                queued: None,
                notice: None,
                sender: None,
            };
            self.track(target, None).await?;
        }
        Ok(())
    }

    async fn track(
        self: &Arc<Self>,
        target: Target,
        first: Option<Channel>,
    ) -> laravel::Result<()> {
        let (id, host, port, pin) = (
            target.id.clone(),
            target.host.clone(),
            target.port,
            target.pin.parse()?,
        );
        {
            let mut registry = self.live.lock().await;
            registry.targets.insert(id.clone(), target);
            registry.revision = Uuid::new_v4();
        }
        let fleet = Arc::clone(self);
        drop(task::spawn(async move {
            let mut initial = first;
            loop {
                let result = match initial.take() {
                    Some(channel) => fleet.monitor(&id, channel, true).await,
                    None => match fleet.identity.connect(&host, port, pin).await {
                        Ok(channel) => fleet.monitor(&id, channel, false).await,
                        Err(error) => Err(error.into()),
                    },
                };
                if result.is_ok() || !fleet.disconnected(&id).await {
                    return;
                }
                time::sleep(Duration::from_secs(8)).await;
                if !fleet.live.lock().await.targets.contains_key(&id) {
                    return;
                }
            }
        }));
        Ok(())
    }

    async fn disconnected(&self, id: &str) -> bool {
        let mut registry = self.live.lock().await;
        let Some(target) = registry.targets.get_mut(id) else {
            return false;
        };
        if target.online || target.notice.is_none() {
            tracing::warn!(id, "target.disconnected");
            target.sender = None;
            target.online = false;
            target.notice = Some("Verbindung unterbrochen. Die Zentrale versucht es erneut.");
            registry.revision = Uuid::new_v4();
        }
        true
    }

    async fn monitor(&self, id: &str, mut channel: Channel, enrolled: bool) -> laravel::Result<()> {
        let report = if enrolled {
            let mut registry = self.live.lock().await;
            let Some(target) = registry.targets.get_mut(id) else {
                return Ok(());
            };
            target.report.clone()
        } else {
            initial_report(&mut channel).await?
        };
        // A fresh queue per connection. Never retransmit a job after a disconnect.
        let (sender, mut jobs) = mpsc::channel(1);
        self.received(id, report, Some(sender), &mut channel)
            .await?;
        tracing::info!(id, "target.connected");
        let mut ping = time::interval(Duration::from_secs(8));
        let mut deadline = Instant::now() + Duration::from_secs(24);
        loop {
            tokio::select! {
                job = jobs.recv() => match job {
                    None => return Ok(()),
                    Some(job) => channel.send(&Command::Run(job)).await?,
                },
                _ = ping.tick() => channel.send(&Command::Ping).await?,
                _ = time::sleep_until(deadline) => return Err(anyhow!("Heartbeat expired").into()),
                event = channel.receive::<Event>() => {
                    deadline = Instant::now() + Duration::from_secs(24);
                    match event? {
                        Event::State(report) => self.received(id, report, None, &mut channel).await?,
                        Event::Pong { reboot_required } => {
                            let mut registry = self.live.lock().await;
                            let Some(target) = registry.targets.get_mut(id) else { return Ok(()) };
                            target.seen = now();
                            if target.report.reboot_required != reboot_required {
                                target.report.reboot_required = reboot_required;
                                registry.revision = Uuid::new_v4();
                            }
                        }
                        Event::Rejected(job) => {
                            let mut registry = self.live.lock().await;
                            let Some(target) = registry.targets.get_mut(id) else { return Ok(()) };
                            if target.queued.is_some_and(|j| j.id == job) {
                                target.queued = None;
                                target.notice = Some("Auftrag abgelehnt. Bitte erneut nach Updates suchen.");
                                registry.revision = Uuid::new_v4();
                            }
                        }
                    }
                }
            }
        }
    }

    async fn received(
        &self,
        id: &str,
        report: Box<Report>,
        sender: Option<mpsc::Sender<Job>>,
        channel: &mut Channel,
    ) -> laravel::Result<()> {
        let seen = now();
        let ack = report
            .state
            .pending_ack
            .then_some(report.state.last.as_ref())
            .flatten()
            .map(|r| r.progress.job.id);
        // The guest keeps its result until both snapshot and history are durable.
        // Reconnecting between commit and Ack is safe: (target, job) is unique.
        let snapshot = serde_json::to_string(&report)?;
        db::transaction(async |tx| {
            let saved = db::query!(tx, "UPDATE targets SET report = {snapshot}, seen = {seen} WHERE id = {id}")
                .update().await?;
            if saved != 0 && let Some(job) = ack {
                let job = job.to_string();
                let outcome = serde_json::to_string(&report.state.last)?;
                db::query!(tx,
                    "INSERT INTO runs (target, job, recorded, outcome) VALUES ({id}, {job}, {seen}, {outcome})
                     ON CONFLICT(target, job) DO NOTHING"
                ).insert().await?;
                let cutoff = seen - RETENTION;
                db::query!(tx, "DELETE FROM runs WHERE recorded < {cutoff}").delete().await?;
            }
            Ok(())
        }).await?;
        {
            let mut registry = self.live.lock().await;
            let Some(target) = registry.targets.get_mut(id) else {
                return Ok(());
            };
            target.seen = seen;
            target.report = report;
            target.notice = None;
            if let Some(sender) = sender {
                target.sender = Some(sender);
                target.online = true;
                if target.queued.take().is_some_and(|j| !target.matches(j.id)) {
                    target.notice =
                        Some("Auftrag nicht bestätigt. Keine automatische Wiederholung.");
                }
            } else if target.queued.is_some_and(|j| target.matches(j.id)) {
                target.queued = None;
            }
            registry.revision = Uuid::new_v4();
        }
        if let Some(id) = ack {
            channel.send(&Command::Ack(id)).await?;
        }
        Ok(())
    }
}

async fn initial_report(channel: &mut Channel) -> Result<Box<Report>> {
    let Event::State(report) = time::timeout(Duration::from_secs(5), channel.receive()).await??
    else {
        bail!("Agent did not send its current state");
    };
    Ok(report)
}

pub async fn overview(fleet: Inject<Fleet>, request: Request) -> Json<Value> {
    let registry = fleet.live.lock().await;
    if request
        .header("x-updater-revision")
        .is_some_and(|s| s == registry.revision.to_string())
    {
        return Json(json!({ "revision": registry.revision }));
    }
    Json(json!({
        "revision": registry.revision,
        "targets": registry.targets.values().collect::<Vec<_>>(),
        "central": {
            "pin": fleet.identity.pin.to_string(),
            "version": env!("CARGO_PKG_VERSION"),
            "arch": std::env::consts::ARCH,
            "binary": fleet.binary_hash,
            "installer": fleet.installer_hash,
        },
    }))
}

#[laravel::input]
struct Enrollment {
    host: String,
    port: u16,
    pin: String,
    label: Option<String>,
}

fn valid_host(host: &str) -> bool {
    host.parse::<IpAddr>().is_ok()
        || (host.len() <= 253
            && host.split('.').all(|label| {
                (1..=63).contains(&label.len())
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            }))
}

pub async fn enroll(fleet: Inject<Fleet>, request: Request) -> laravel::Result<Response> {
    let form: Enrollment = request.json()?;
    let host = form.host.trim().to_ascii_lowercase();
    let port = form.port;
    let label = form.label.unwrap_or_default().trim().to_owned();
    if !valid_host(&host) || port == 0 || label.chars().count() > 64 {
        return Ok(problem(
            422,
            "IP-Adresse oder DNS-Name, Port und Anzeigename prüfen.",
        ));
    }
    let Ok(pin) = form.pin.parse::<Pin>() else {
        return Ok(problem(
            422,
            "Den vollständigen SHA-256-Fingerabdruck des Agenten einfügen.",
        ));
    };
    if pin == fleet.identity.pin {
        return Ok(problem(
            422,
            "Das ist der Fingerabdruck der Zentrale. Verwende den vom Gast.",
        ));
    }
    let duplicate = || problem(409, "Adresse oder Agent ist bereits eingerichtet.");
    let fingerprint = pin.to_string();
    if fleet
        .live
        .lock()
        .await
        .targets
        .values()
        .any(|t| t.pin == fingerprint || (t.host == host && t.port == port))
    {
        return Ok(duplicate());
    }
    let Ok(mut channel) = fleet.identity.connect(&host, port, pin).await else {
        return Ok(problem(
            422,
            "Verbindung fehlgeschlagen. Prüfe Adresse, Port, Firewall und beide Fingerabdrücke.",
        ));
    };
    let Ok(report) = initial_report(&mut channel).await else {
        return Ok(problem(
            422,
            "Der Agent meldet keinen gültigen Zustand. Prüfe seine Version.",
        ));
    };
    let id = Uuid::new_v4().to_string();
    let seen = now();
    let snapshot = serde_json::to_string(&report)?;
    let saved = db::query!(
        "INSERT INTO targets (id, label, host, port, pin, seen, report)
         VALUES ({id}, {label}, {host}, {port}, {fingerprint}, {seen}, {snapshot}) ON CONFLICT DO NOTHING"
    ).update().await?;
    if saved == 0 {
        return Ok(duplicate());
    }
    let target = Target {
        id: id.clone(),
        label,
        host,
        port,
        pin: fingerprint,
        seen,
        report,
        online: false,
        notice: None,
        queued: None,
        sender: None,
    };
    Arc::<Fleet>::from(fleet)
        .track(target, Some(channel))
        .await?;
    Ok(Json(json!({ "id": id })).with_status(201))
}

#[laravel::input]
struct JobRequest {
    action: String,
    plan: Option<String>,
}

pub async fn dispatch(
    Params(id): Params<String>,
    fleet: Inject<Fleet>,
    request: Request,
) -> laravel::Result<Response> {
    let form: JobRequest = request.json()?;
    let mut registry = fleet.live.lock().await;
    let Some(target) = registry.targets.get_mut(&id) else {
        return Ok(problem(404, "Zielsystem nicht gefunden."));
    };
    let Some(sender) = &target.sender else {
        return Ok(problem(
            409,
            "Agent nicht verbunden. Es wurde kein Auftrag vorgemerkt.",
        ));
    };
    if target.busy() {
        return Ok(problem(409, "Es läuft bereits ein Auftrag."));
    }
    let action = match form.action.as_str() {
        "scan" => Action::Scan,
        "upgrade" => {
            let Some(plan) = target.report.state.plan.as_ref().filter(|plan| {
                !plan.packages.updates.is_empty()
                    && form
                        .plan
                        .as_deref()
                        .is_some_and(|p| p == plan.id.to_string())
            }) else {
                return Ok(problem(
                    409,
                    "Der Paketstand ist nicht mehr aktuell. Prüfe die Liste erneut.",
                ));
            };
            Action::Upgrade { plan: plan.id }
        }
        "compose_scan" | "compose_update" | "compose_major" if !target.report.compose_supported => {
            return Ok(problem(
                409,
                "Aktualisiere zuerst den Agenten auf dem Gast.",
            ));
        }
        "compose_scan" => Action::ComposeScan,
        "compose_update" | "compose_major" => {
            let major = form.action == "compose_major";
            let proposal = form.plan.as_deref().and_then(|id| {
                target
                    .report
                    .state
                    .compose
                    .as_ref()?
                    .proposal(id.parse().ok()?, major)
            });
            let Some((_, update)) = proposal else {
                return Ok(problem(
                    409,
                    "Docker-Prüfung nicht mehr aktuell oder falsche Freigabe. Prüfe das Projekt erneut.",
                ));
            };
            if major {
                Action::ComposeMajor { plan: update.id }
            } else {
                Action::ComposeUpdate { plan: update.id }
            }
        }
        _ => return Ok(problem(422, "Unbekannte Aktion.")),
    };
    let job = Job {
        id: Uuid::new_v4(),
        action,
    };
    if sender.try_send(job).is_err() {
        return Ok(problem(409, "Auftrag nicht gesendet. Verbindung prüfen."));
    }
    target.queued = Some(job);
    target.notice = None;
    registry.revision = Uuid::new_v4();
    Ok(Json(json!({ "job": job.id })).with_status(202))
}

pub async fn remove(Params(id): Params<String>, fleet: Inject<Fleet>) -> laravel::Result<Response> {
    let mut registry = fleet.live.lock().await;
    let Some(target) = registry.targets.get(&id) else {
        return Ok(problem(404, "Zielsystem nicht gefunden."));
    };
    if target.online && target.busy() {
        return Ok(problem(409, "Warte, bis der Auftrag abgeschlossen ist."));
    }
    db::transaction(async |tx| {
        db::query!(tx, "DELETE FROM runs WHERE target = {id}")
            .delete()
            .await?;
        db::query!(tx, "DELETE FROM targets WHERE id = {id}")
            .delete()
            .await?;
        Ok(())
    })
    .await?;
    registry.targets.remove(&id);
    registry.revision = Uuid::new_v4();
    Ok(Json(json!({ "removed": id })).into_response())
}

async fn prune() -> laravel::Result<()> {
    let cutoff = now() - RETENTION;
    db::query!("DELETE FROM runs WHERE recorded < {cutoff}")
        .delete()
        .await?;
    Ok(())
}

#[derive(db::FromRow)]
struct Run {
    target: String,
    recorded: i64,
    outcome: String,
}

pub async fn history() -> laravel::Result<Json<Value>> {
    let cutoff = now() - RETENTION;
    let runs = db::query!("SELECT target, recorded, outcome FROM runs WHERE recorded >= {cutoff} ORDER BY recorded DESC")
        .select_as::<Run>().await?;
    let mut items = Vec::with_capacity(runs.len());
    for row in runs {
        let outcome: Value = serde_json::from_str(&row.outcome).context("Corrupt job history")?;
        items.push(json!({ "target": row.target, "recorded": row.recorded, "outcome": outcome }));
    }
    Ok(Json(json!({ "runs": items })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_addresses_are_not_urls_or_shell_commands() {
        for host in ["a", "web-2.lan", "10.0.0.1", "fd12::a"] {
            assert!(valid_host(host));
        }
        for host in [
            "",
            "http://guest",
            "guest:9443",
            "-x",
            "a..b",
            "guest;id",
            "a@b",
        ] {
            assert!(!valid_host(host));
        }
    }
}
