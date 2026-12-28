mod agents;
pub(crate) mod appliances;
pub(crate) mod planner;
mod schedule;

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use laravel::prelude::*;
use laravel::{db, task};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Mutex, mpsc, oneshot};
use tokio::time::{self, Instant};
use updater_link::{
    Action, AgentUpdate, AptPolicy, Channel, Command, Event, Identity, Job, Pin, Report, Stack,
    checksum, now, package_name,
};
use uuid::Uuid;

use crate::http::{form_errors, problem, visit};

pub const BINARY: &str = "dist/updater-agent";
pub const INSTALLER: &str = "agent/install.sh";
pub(crate) const RETENTION: i64 = 30 * 24 * 3600;

pub struct Fleet {
    identity: Identity,
    agents: agents::Agents,
    binary_hash: String,
    installer_hash: String,
    live: Mutex<Registry>,
}

#[derive(Default)]
struct Registry {
    revision: Uuid,
    // Agent progress must not invalidate an open editor.
    config_revision: Uuid,
    targets: BTreeMap<String, Target>,
    appliances: BTreeMap<String, appliances::Appliance>,
    automation: planner::Automation,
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
    sender: Option<mpsc::Sender<Command>>,
    #[serde(skip)]
    search: Option<(Uuid, oneshot::Sender<Option<Vec<String>>>)>,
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

    fn queue(&mut self, job: Job, stack: Option<Stack>) -> bool {
        let Some(sender) = &self.sender else {
            return false;
        };
        let command = match stack {
            Some(stack) => Command::Deploy { id: job.id, stack },
            None => Command::Run(job.clone()),
        };
        if self.busy() || sender.try_send(command).is_err() {
            return false;
        }
        self.queued = Some(job);
        self.notice = None;
        true
    }
}

impl Fleet {
    pub async fn load() -> laravel::Result<Self> {
        let app = &laravel::config().app;
        Ok(Self {
            identity: Identity::load(&app.storage_path("identity.pem"))?,
            agents: agents::Agents::load(&app.base_path).await,
            binary_hash: checksum(&tokio::fs::read(app.base_path.join(BINARY)).await?),
            installer_hash: checksum(&tokio::fs::read(app.base_path.join(INSTALLER)).await?),
            live: Mutex::new(Registry {
                revision: Uuid::new_v4(),
                config_revision: Uuid::new_v4(),
                ..Registry::default()
            }),
        })
    }

    pub async fn start(self: &Arc<Self>) -> laravel::Result<()> {
        prune().await?;
        self.live.lock().await.automation = planner::Automation::load().await?;
        appliances::load(self).await?;
        let records = db::query!("SELECT * FROM targets WHERE access IS NULL")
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
                search: None,
            };
            self.track(target, None).await?;
        }
        planner::start(Arc::clone(self));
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
            registry.config_revision = registry.revision;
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
            target.search = None;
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
        let (sender, mut jobs) = mpsc::channel(2);
        self.received(id, report, Some(sender), &mut channel)
            .await?;
        tracing::info!(id, "target.connected");
        // A trial waits for this heartbeat. Don't race it against queued searches.
        channel.send(&Command::Ping).await?;
        let period = Duration::from_secs(8);
        let mut ping = time::interval_at(Instant::now() + period, period);
        let mut deadline = Instant::now() + Duration::from_secs(24);
        // After the guest accepts, it expects only the signed payload, not a ping or search.
        let mut transfer: Option<Job> = None;
        loop {
            tokio::select! {
                job = jobs.recv(), if transfer.is_none() => match job {
                    None => return Ok(()),
                    Some(command) => {
                        channel.send(&command).await?;
                        if let Command::Run(job) = command && matches!(job.action, Action::AgentUpdate(_)) {
                            transfer = Some(job);
                        }
                    }
                },
                _ = ping.tick(), if transfer.is_none() => channel.send(&Command::Ping).await?,
                _ = time::sleep_until(deadline) => return Err(anyhow!("Heartbeat expired").into()),
                event = channel.receive::<Event>() => {
                    deadline = Instant::now() + Duration::from_secs(24);
                    match event? {
                        Event::State(report) => {
                            let accepted = transfer.as_ref().is_some_and(|job|
                                report.state.running.as_ref().is_some_and(|p| p.job.id == job.id && p.job.action == job.action)
                            );
                            self.received(id, report, None, &mut channel).await?;
                            if accepted && let Some(Job { id, action: Action::AgentUpdate(update) }) = transfer.take() {
                                let bytes = self.agents.read(&update).await?;
                                time::timeout(Duration::from_secs(180), channel.send_agent(&self.identity, id, &update, &bytes)).await??;
                                deadline = Instant::now() + Duration::from_secs(24);
                            }
                        }
                        Event::Packages { id: search, names } => {
                            let mut registry = self.live.lock().await;
                            let Some(target) = registry.targets.get_mut(id) else { return Ok(()) };
                            if target.search.as_ref().is_some_and(|(key, _)| *key == search)
                                && let Some((_, answer)) = target.search.take() {
                                let _ = answer.send(names);
                            }
                        }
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
                            if transfer.as_ref().is_some_and(|j| j.id == job) {
                                transfer = None;
                            }
                            let mut registry = self.live.lock().await;
                            let Some(target) = registry.targets.get_mut(id) else { return Ok(()) };
                            if target.queued.as_ref().is_some_and(|j| j.id == job) {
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
        sender: Option<mpsc::Sender<Command>>,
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
        let snapshot = report.snapshot_json()?;
        let mut registry = self.live.lock().await;
        if !registry.targets.contains_key(id) {
            return Ok(());
        }
        let completed = report
            .state
            .last
            .as_ref()
            .and_then(|outcome| registry.automation.completed(id, outcome));
        db::transaction(async |tx| {
            if let Some(automation) = &completed {
                automation.persist(tx).await?;
            }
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
        if let Some(automation) = completed {
            registry.automation = automation;
        }
        {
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
            } else if target.queued.as_ref().is_some_and(|j| target.matches(j.id)) {
                target.queued = None;
            }
            registry.revision = Uuid::new_v4();
        }
        drop(registry);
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
    Json(snapshot(&fleet, request.header("x-updater-revision")).await)
}

pub async fn snapshot(fleet: &Fleet, since: Option<&str>) -> Value {
    #[derive(Serialize)]
    struct TargetView<'a> {
        #[serde(flatten)]
        target: &'a Target,
        agent_update: Option<&'a AgentUpdate>,
    }

    let mut registry = fleet.live.lock().await;
    registry.expire_device_plans(now());
    if since.is_some_and(|s| s == registry.revision.to_string()) {
        return json!({ "revision": registry.revision });
    }
    json!({
        "revision": registry.revision,
        "config_revision": registry.config_revision,
        "targets": registry.targets.values().map(|target| TargetView {
            target,
            agent_update: fleet.agents.offer(&target.report),
        }).collect::<Vec<_>>(),
        "appliances": registry.appliances.values().collect::<Vec<_>>(),
        "automation": registry.automation,
        "central": {
            "pin": fleet.identity.pin.to_string(),
            "version": env!("CARGO_PKG_VERSION"),
            "arch": std::env::consts::ARCH,
            "binary": fleet.binary_hash,
            "installer": fleet.installer_hash,
        },
    })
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
    let problem = form_errors(&request, "host");
    let Some(form) = body::<Enrollment>(&request) else {
        return Ok(problem(422, "Prüfe Adresse, Port und Fingerabdruck."));
    };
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
    {
        let registry = fleet.live.lock().await;
        if registry
            .targets
            .values()
            .any(|t| t.pin == fingerprint || (t.host == host && t.port == port))
            || registry
                .appliances
                .values()
                .any(|t| t.host == host && t.port == port)
        {
            return Ok(duplicate());
        }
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
    let snapshot = report.snapshot_json()?;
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
        search: None,
    };
    Arc::<Fleet>::from(fleet)
        .track(target, Some(channel))
        .await?;
    if let Some(page) = visit(&request) {
        page.flash("notice", "System verbunden.");
        return Ok(Redirect::to(format!("/systeme/{id}")).into_response());
    }
    Ok(Json(json!({ "id": id })).with_status(201))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JobRequest {
    action: String,
    plan: Option<String>,
    apt: Option<AptPolicy>,
    package: Option<String>,
    unit: Option<String>,
    project: Option<String>,
    service: Option<String>,
}

fn body<T: serde::de::DeserializeOwned>(request: &Request) -> Option<T> {
    serde_json::from_slice(request.content()?).ok()
}

fn queued(request: &Request, id: Uuid) -> Response {
    match visit(request) {
        Some(page) => page.flash("job", id).back().into_response(),
        None => Json(json!({ "job": id })).with_status(202),
    }
}

pub async fn dispatch(
    Params(id): Params<String>,
    fleet: Inject<Fleet>,
    request: Request,
) -> laravel::Result<Response> {
    let problem = form_errors(&request, "action");
    let Some(form) = body::<JobRequest>(&request) else {
        return Ok(problem(422, "Auftrag ungültig."));
    };
    let mut registry = fleet.live.lock().await;
    let apt = registry.automation.apt;
    if form.action == "upgrade"
        && (form.apt.is_some() || visit(&request).is_some())
        && form.apt != Some(apt)
    {
        return Ok(problem(
            409,
            "Die APT-Einstellungen haben sich geändert. Prüfe das Update erneut.",
        ));
    }
    let Some(target) = registry.targets.get_mut(&id) else {
        return Ok(problem(404, "Zielsystem nicht gefunden."));
    };
    if !target.online {
        return Ok(problem(
            409,
            "Agent nicht verbunden. Es wurde kein Auftrag vorgemerkt.",
        ));
    }
    if target.busy() {
        return Ok(problem(409, "Es läuft bereits ein Auftrag."));
    }
    let action = match form.action.as_str() {
        "agent_update" => {
            if !target.report.self_update {
                return Ok(problem(
                    409,
                    "Installiere den Agenten einmal auf dem Gast neu.",
                ));
            }
            let Some(update) = fleet
                .agents
                .offer(&target.report)
                .filter(|update| form.plan.as_deref() == Some(&update.sha256))
            else {
                return Ok(problem(
                    409,
                    "Agent-Update nicht mehr verfügbar. Prüfe die Version erneut.",
                ));
            };
            Action::AgentUpdate(update.clone())
        }
        "scan" => Action::Scan,
        "upgrade" => {
            let Some(plan) = target.report.state.plan.as_ref().filter(|plan| {
                plan.packages.pending()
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
            if !apt.allow_removals && !plan.packages.removals.is_empty() {
                return Ok(problem(
                    409,
                    "Für dieses Update sind Paketentfernungen nötig. Sie sind in den Einstellungen deaktiviert.",
                ));
            }
            Action::Upgrade { plan: plan.id, apt }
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
        _ if target.report.inventory.is_none() => {
            return Ok(problem(409, "Aktualisiere zuerst den Agenten."));
        }
        "inventory" => Action::Inventory,
        "preview" => {
            let Some(package) = form.package.filter(|p| package_name(p)) else {
                return Ok(problem(422, "Gib einen APT-Paketnamen an."));
            };
            Action::Preview { package }
        }
        "install" => {
            let Some(current) = &target.report.state.install else {
                return Ok(problem(409, "Prüfe die Installation erneut."));
            };
            if form.plan.as_deref() != Some(&current.plan.id.to_string()) {
                return Ok(problem(
                    409,
                    "Die Installation hat sich geändert. Prüfe sie erneut.",
                ));
            }
            Action::Install {
                plan: current.plan.id,
            }
        }
        "start_service" => {
            let Some(unit) = form.unit.filter(|name| {
                target
                    .report
                    .inventory
                    .as_ref()
                    .and_then(|i| i.services.as_ref())
                    .is_some_and(|list| list.iter().any(|s| s.unit == *name && !s.active))
            }) else {
                return Ok(problem(409, "Dienst nicht gefunden oder bereits aktiv."));
            };
            Action::StartService { unit }
        }
        "start_stack" => {
            let Some(project) = form.project.filter(|name| {
                target.report.state.compose.as_ref().is_some_and(|plan| {
                    plan.projects.iter().any(|p| {
                        p.name == *name
                            && p.services.iter().any(|s| {
                                s.running < s.replicas
                                    && form.service.as_ref().is_none_or(|v| s.name == *v)
                            })
                    })
                })
            }) else {
                return Ok(problem(409, "Kein gestoppter Container gefunden."));
            };
            Action::StartStack {
                project,
                service: form.service,
            }
        }
        _ => return Ok(problem(422, "Unbekannte Aktion.")),
    };
    let id = Uuid::new_v4();
    if !target.queue(Job { id, action }, None) {
        return Ok(problem(409, "Auftrag nicht gesendet. Verbindung prüfen."));
    }
    registry.revision = Uuid::new_v4();
    Ok(queued(&request, id))
}

pub async fn deploy(
    Params(id): Params<String>,
    fleet: Inject<Fleet>,
    request: Request,
) -> Response {
    let problem = form_errors(&request, "project");
    let Some(stack) = body::<Stack>(&request).filter(Stack::valid) else {
        return problem(
            422,
            "Prüfe Stack-Namen und Compose-Datei. Zusammen sind bis zu 128 KiB möglich.",
        );
    };
    let mut registry = fleet.live.lock().await;
    let Some(target) = registry.targets.get_mut(&id) else {
        return problem(404, "Zielsystem nicht gefunden.");
    };
    if target.report.inventory.is_none() {
        return problem(409, "Aktualisiere zuerst den Agenten.");
    }
    let id = Uuid::new_v4();
    let action = Action::Deploy {
        project: stack.project.clone(),
    };
    if !target.queue(Job { id, action }, Some(stack)) {
        return problem(409, "Agent belegt oder nicht erreichbar.");
    }
    registry.revision = Uuid::new_v4();
    queued(&request, id)
}

#[derive(Deserialize)]
struct Search {
    prefix: String,
}

pub async fn search(
    Params(id): Params<String>,
    fleet: Inject<Fleet>,
    request: Request,
) -> Response {
    let Some(Search { prefix }) = body::<Search>(&request).filter(|s| package_name(&s.prefix))
    else {
        return problem(
            422,
            "Nenne mindestens die ersten zwei Zeichen des Paketnamens.",
        );
    };
    let (answer, response) = oneshot::channel();
    {
        let mut registry = fleet.live.lock().await;
        let Some(target) = registry.targets.get_mut(&id) else {
            return problem(404, "Zielsystem nicht gefunden.");
        };
        let Some(sender) = &target.sender else {
            return problem(409, "Agent nicht verbunden.");
        };
        if target.report.inventory.is_none() {
            return problem(409, "Aktualisiere zuerst den Agenten.");
        }
        let id = Uuid::new_v4();
        if sender.try_send(Command::Search { id, prefix }).is_err() {
            return problem(409, "Agent belegt.");
        }
        target.search = Some((id, answer));
    }
    match time::timeout(Duration::from_secs(8), response).await {
        Ok(Ok(Some(names))) => Json(json!({ "names": names })).into_response(),
        _ => problem(409, "Paketsuche nicht verfügbar. Erneut suchen."),
    }
}

pub async fn remove(
    Params(id): Params<String>,
    fleet: Inject<Fleet>,
    request: Request,
) -> laravel::Result<Response> {
    let problem = form_errors(&request, "action");
    let mut registry = fleet.live.lock().await;
    let busy = match (registry.targets.get(&id), registry.appliances.get(&id)) {
        (Some(target), _) => target.online && target.busy(),
        (_, Some(appliance)) => appliance.busy(),
        _ => return Ok(problem(404, "Zielsystem nicht gefunden.")),
    };
    if busy {
        return Ok(problem(409, "Warte, bis der Auftrag abgeschlossen ist."));
    }
    let mut automation = registry.automation.clone();
    automation.remove_target(&id);
    db::transaction(async |tx| {
        automation.persist(tx).await?;
        db::query!(tx, "DELETE FROM runs WHERE target = {id}")
            .delete()
            .await?;
        db::query!(tx, "DELETE FROM targets WHERE id = {id}")
            .delete()
            .await?;
        Ok(())
    })
    .await?;
    registry.automation = automation;
    registry.targets.remove(&id);
    registry.appliances.remove(&id);
    registry.revision = Uuid::new_v4();
    registry.config_revision = registry.revision;
    if let Some(page) = visit(&request) {
        page.flash("notice", "System entfernt.");
        return Ok(Redirect::to("/").into_response());
    }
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
    Ok(Json(json!({ "runs": runs().await? })))
}

pub async fn runs() -> laravel::Result<Vec<Value>> {
    let cutoff = now() - RETENTION;
    let runs = db::query!("SELECT target, recorded, outcome FROM runs WHERE recorded >= {cutoff} ORDER BY recorded DESC")
        .select_as::<Run>().await?;
    let mut items = Vec::with_capacity(runs.len());
    for row in runs {
        let outcome: Value = serde_json::from_str(&row.outcome).context("Corrupt job history")?;
        items.push(json!({ "target": row.target, "recorded": row.recorded, "outcome": outcome }));
    }
    Ok(items)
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
