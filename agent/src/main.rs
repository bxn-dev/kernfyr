mod compose;
mod inventory;
mod packages;
mod update;
mod work;

use std::env;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::timeout;
use updater_link::{
    Action, AptChanges, AptMethod, Channel, Command, Event, Identity, Job, Mode, Outcome, Pin,
    Plan, Progress, Report, ResultCode, Selection, Stack, State, now, package_name, service_name,
};
use uuid::Uuid;

const DIR: &str = "/var/lib/updater-agent";
const STATE: &str = "/var/lib/updater-agent/state.json";
const IDENTITY: &str = "/var/lib/updater-agent/identity.pem";
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .without_time()
        .with_writer(io::stderr)
        .init();
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [arg] if arg == "version" => {
            println!("{VERSION}");
            Ok(())
        }
        [arg, bind] if arg == "check" => {
            let address = bind.parse::<std::net::SocketAddr>()?;
            ensure!(
                address.port() != 0 && !bind.contains('%') && address.to_string() == *bind,
                "Invalid listen address"
            );
            TcpListener::bind(address).await?;
            Ok(())
        }
        [arg] if arg == "identity" => {
            println!("{}", Identity::load(Path::new(IDENTITY))?.pin);
            Ok(())
        }
        [arg] if arg == "platform" => {
            println!("{}", packages::Platform::detect().await?.name);
            Ok(())
        }
        [arg] if arg == "guard" => {
            let state = read_state()?;
            let plan = approved_plan(&state).context("No approved plan")?;
            packages::guard(io::stdin().lock(), &plan.packages)
        }
        [arg, bind, pin] if arg == "serve" || arg == "trial" => {
            serve(bind, pin.parse()?, arg == "trial").await
        }
        _ => bail!(
            "Usage: updater-agent version | platform | identity | check ADDRESS:PORT | serve ADDRESS:PORT CENTRAL_PIN"
        ),
    }
}

fn approved_plan(state: &State) -> Option<&Plan> {
    let active = state.plan.as_ref()?;
    let packages = &active.packages;
    let method = packages.method;
    let (apt, system) = match &state.running.as_ref()?.job.action {
        Action::Install { plan } => {
            return (*plan == active.id
                && method == AptMethod::Install
                && packages.removals.is_empty())
            .then_some(active);
        }
        Action::Upgrade { plan, apt } if *plan == active.id || method == AptMethod::Autoremove => {
            (apt, true)
        }
        Action::Maintenance(rule) if rule.mode == Mode::Apply => {
            (&rule.apt, matches!(rule.packages.as_ref()?, Selection::All))
        }
        _ => return None,
    };
    match method {
        AptMethod::Upgrade => system && packages.removals.is_empty(),
        AptMethod::FullUpgrade => system && (apt.allow_removals || packages.removals.is_empty()),
        AptMethod::Selected => !system && packages.removals.is_empty(),
        AptMethod::Autoremove => apt.autoremove && packages.updates.is_empty(),
        AptMethod::Install => false,
    }
    .then_some(active)
}

fn read_state() -> Result<State> {
    match fs::read(STATE) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(State::default()),
        Err(e) => Err(e.into()),
    }
}

fn reboot_required() -> bool {
    Path::new("/run/reboot-required").exists()
}

fn recover(state: &mut State) {
    if let Some(progress) = state.running.take() {
        state.plan = None;
        state.install = None;
        state.compose = None;
        state.pending_ack = true;
        state.last = Some(Outcome {
            detail: format!(
                "Agent unterbrochen: {}. Gast lokal prüfen, dann neu suchen.",
                progress.step
            ),
            progress,
            finished: now(),
            result: ResultCode::Unknown,
            packages: AptChanges::default(),
            images: Vec::new(),
        });
    }
}

async fn serve(bind: &str, pin: Pin, trial: bool) -> Result<()> {
    let identity = Identity::load(Path::new(IDENTITY))?;
    let mut state = read_state()?;
    if trial {
        update::check_trial(&state)?;
    } else {
        update::resume(&mut state, bind, pin)?;
        recover(&mut state);
    }
    let listener = TcpListener::bind(bind).await?;
    if !trial {
        update::ready()?;
    }
    let inventory = inventory::read().await;
    // A slow Docker daemon must not consume the trial's reconnect window.
    if !trial && state.compose.is_none() && compose::installed() {
        state.compose = compose::scan(None, |_| Ok(())).await.ok();
    }
    let report = Report {
        hostname: fs::read_to_string("/proc/sys/kernel/hostname")?
            .trim()
            .to_owned(),
        os: packages::Platform::detect()
            .await
            .map(|p| p.name)
            .unwrap_or_else(|_| "APT-System".into()),
        arch: env::consts::ARCH.to_owned(),
        version: VERSION.to_owned(),
        self_update: trial || update::supported(),
        compose_supported: true,
        inventory: Some(inventory),
        reboot_required: reboot_required(),
        state,
    };
    let (reports, rx) = watch::channel(report.clone());
    let (commands, jobs) = mpsc::channel(1);
    let mut worker = Worker { report, reports };
    // Keep the installed executable untouched until the controller can read
    // the candidate's report. systemd bounds this entire startup, not APT.
    let first = if trial {
        let mut channel = accept(&listener, &identity, pin).await;
        worker.confirm_update(&mut channel).await?;
        Some(channel)
    } else {
        None
    };
    tracing::info!(%bind, "agent.listening");
    // Dropping a WebSocket must not cancel an in-flight dpkg transaction.
    tokio::select! {
        result = network(listener, identity, pin, rx, commands, first) => result,
        result = worker.run(jobs) => result,
    }
}

async fn accept(listener: &TcpListener, identity: &Identity, pin: Pin) -> Channel {
    loop {
        let (socket, peer) = match listener.accept().await {
            Ok(connection) => connection,
            Err(error) => {
                tracing::warn!(%error, "agent.accept.failed");
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
        };
        let Ok(channel) = identity.accept(socket, pin).await else {
            tracing::warn!(%peer, "agent.connection.rejected");
            continue;
        };
        tracing::info!(%peer, "agent.connected");
        return channel;
    }
}

async fn network(
    listener: TcpListener,
    identity: Identity,
    pin: Pin,
    mut reports: watch::Receiver<Report>,
    commands: mpsc::Sender<Work>,
    mut first: Option<Channel>,
) -> Result<()> {
    loop {
        let channel = match first.take() {
            Some(channel) => channel,
            None => accept(&listener, &identity, pin).await,
        };
        if session(channel, &mut reports, &commands).await.is_err() {
            tracing::info!("agent.disconnected");
        }
    }
}

enum Work {
    Run(Job, Option<Stack>, oneshot::Sender<bool>),
    Update(Job, oneshot::Sender<oneshot::Sender<Vec<u8>>>),
    Ack(Uuid),
}

async fn session(
    mut channel: Channel,
    reports: &mut watch::Receiver<Report>,
    commands: &mpsc::Sender<Work>,
) -> Result<()> {
    loop {
        let snapshot = reports.borrow_and_update().clone();
        channel.send(&Event::State(Box::new(snapshot))).await?;
        loop {
            tokio::select! {
                changed = reports.changed() => {
                    changed?;
                    break;
                }
                command = timeout(Duration::from_secs(30), channel.receive()) => match command?? {
                    Command::Ping => channel.send(&Event::Pong { reboot_required: reboot_required() }).await?,
                    Command::Search { id, prefix } => {
                        let names = packages::search(&prefix).await.ok();
                        channel.send(&Event::Packages { id, names }).await?;
                    }
                    command @ (Command::Run(_) | Command::Deploy { .. }) => {
                        let (job, stack) = match command {
                            Command::Run(job) => (job, None),
                            Command::Deploy { id, stack } => {
                                let action = Action::Deploy { project: stack.project.clone() };
                                (Job { id, action }, Some(stack))
                            }
                            _ => unreachable!(),
                        };
                        let id = job.id;
                        // Don't wait behind a running install. Only the worker can
                        // accept a new job, even when two frames arrive together.
                        if reports.borrow().state.running.is_some() {
                            channel.send(&Event::Rejected(job.id)).await?;
                            continue;
                        }
                        if let Action::AgentUpdate(update) = &job.action {
                            let (reply, accepted) = oneshot::channel();
                            commands.send(Work::Update(job.clone(), reply)).await?;
                            let Ok(transfer) = accepted.await else {
                                channel.send(&Event::Rejected(id)).await?;
                                continue;
                            };
                            let snapshot = reports.borrow_and_update().clone();
                            channel.send(&Event::State(Box::new(snapshot))).await?;
                            let bytes = timeout(Duration::from_secs(180), channel.receive_agent(id, update)).await??;
                            let _ = transfer.send(bytes);
                            continue;
                        }
                        let (reply, accepted) = oneshot::channel();
                        commands.send(Work::Run(job, stack, reply)).await?;
                        if !accepted.await? {
                            channel.send(&Event::Rejected(id)).await?;
                        }
                    }
                    Command::Ack(id) => commands.send(Work::Ack(id)).await?,
                }
            }
        }
    }
}

fn accepts(state: &State, job: &Job) -> bool {
    state.running.is_none()
        && !state.pending_ack
        && !state
            .last
            .as_ref()
            .is_some_and(|r| r.progress.job.id == job.id)
        && match job.action {
            Action::AgentUpdate(ref update) => update.applies_to(VERSION, env::consts::ARCH),
            Action::Scan | Action::ComposeScan | Action::Inventory => true,
            Action::Preview { ref package } => package_name(package),
            Action::Install { plan } => state
                .install
                .as_ref()
                .is_some_and(|p| p.plan.id == plan && !p.plan.packages.updates.is_empty()),
            Action::StartService { ref unit } => service_name(unit),
            Action::StartStack {
                ref project,
                ref service,
            } => state.compose.as_ref().is_some_and(|plan| {
                plan.projects.iter().any(|p| {
                    p.name == *project
                        && p.services.iter().any(|s| {
                            s.running < s.replicas
                                && service.as_ref().is_none_or(|name| s.name == *name)
                        })
                })
            }),
            Action::Deploy { .. } => true,
            Action::Maintenance(ref rule) => rule.valid(),
            Action::Upgrade { plan, apt } => state.plan.as_ref().is_some_and(|p| {
                p.id == plan
                    && p.packages.pending()
                    && (apt.allow_removals || p.packages.removals.is_empty())
            }),
            Action::ComposeUpdate { plan } | Action::ComposeMajor { plan } => state
                .compose
                .as_ref()
                .and_then(|p| p.proposal(plan, matches!(job.action, Action::ComposeMajor { .. })))
                .is_some(),
        }
}

struct Worker {
    report: Report,
    reports: watch::Sender<Report>,
}

impl Worker {
    async fn run(&mut self, mut jobs: mpsc::Receiver<Work>) -> Result<()> {
        let mut stop = signal(SignalKind::terminate())?;
        self.publish()?;
        if self.report.state.last.is_none() {
            self.execute(
                Job {
                    id: Uuid::new_v4(),
                    action: Action::Scan,
                },
                None,
            )
            .await?;
        }
        loop {
            // Handle SIGTERM between jobs, not halfway through an installation.
            tokio::select! {
                _ = stop.recv() => return Ok(()),
                command = jobs.recv() => match command.context("Network task stopped")? {
                    Work::Run(job, stack, reply) => {
                        let allowed = accepts(&self.report.state, &job)
                            && (matches!(job.action, Action::Deploy { .. }) == stack.is_some());
                        if reply.send(allowed).is_ok() && allowed {
                            self.execute(job, stack).await?;
                        }
                    }
                    Work::Update(job, reply) => {
                        if self.report.self_update && accepts(&self.report.state, &job)
                            && self.receive_update(job, reply).await?
                        {
                            return Ok(());
                        }
                    }
                    Work::Ack(id) if self.report.state.last.as_ref().is_some_and(|r| r.progress.job.id == id) => {
                        self.report.state.pending_ack = false;
                        self.publish()?;
                    }
                    _ => {}
                }
            }
        }
    }

    fn publish(&mut self) -> Result<()> {
        // Persist before publishing. The same file is read by APT's pre-install guard.
        let temp = Path::new(DIR).join("state.tmp");
        let mut file = fs::File::create(&temp)?;
        serde_json::to_writer(&mut file, &self.report.state)?;
        file.sync_all()?;
        fs::rename(temp, STATE)?;
        fs::File::open(DIR)?.sync_all()?;
        self.report.reboot_required = reboot_required();
        self.reports.send_replace(self.report.clone());
        Ok(())
    }

    fn step(&mut self, step: &str) -> Result<()> {
        let progress = self.report.state.running.as_mut().context("Missing job")?;
        progress.step = step.to_owned();
        tracing::info!(id = %progress.job.id, step, "job.progress");
        self.publish()
    }

    fn begin(&mut self, job: Job, step: &str) -> Result<()> {
        self.report.state.running = Some(Progress {
            job,
            started: now(),
            step: step.to_owned(),
        });
        self.publish()
    }

    async fn execute(&mut self, job: Job, stack: Option<Stack>) -> Result<()> {
        self.begin(job.clone(), "Auftrag gestartet")?;
        let mut changes = AptChanges::default();
        let mut images = Vec::new();
        let result = self
            .perform(job.action, stack, &mut changes, &mut images)
            .await;
        let (result, detail) = match result {
            Ok(detail) => (ResultCode::Success, detail),
            Err(error) => {
                tracing::warn!(id = %job.id, %error, "job.failed");
                (ResultCode::Error, error.to_string())
            }
        };
        let state = &mut self.report.state;
        let progress = state.running.take().context("Missing job")?;
        state.last = Some(Outcome {
            progress,
            finished: now(),
            result,
            detail,
            packages: changes,
            images,
        });
        state.pending_ack = true;
        self.publish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use updater_link::{AptPolicy, ComposePlan, ComposeProject, ComposeUpdate, Packages, Removal};

    #[test]
    fn reports_and_pending_outcomes_from_v01_still_load() -> Result<()> {
        let report: Report = serde_json::from_str(
            r#"{
                "hostname":"lab", "os":"Debian", "arch":"x86_64", "version":"0.1.0",
                "reboot_required":false,
                "state":{"plan":null,"running":null,"pending_ack":true,"last":{
                    "progress":{"job":{"id":"3ab7589d-b7a4-4a2d-ba3b-75abe9980db6","action":{"kind":"scan"}},
                                "started":1,"step":"Prüfen"},
                    "finished":2,"result":"success","detail":"Fertig","changes":[]
                }}
            }"#,
        )?;
        assert!(!report.compose_supported);
        assert!(!report.self_update);
        assert!(report.state.compose.is_none());
        assert!(report.state.pending_ack);
        assert!(report.state.last.unwrap().images.is_empty());
        Ok(())
    }

    #[test]
    fn old_jobs_never_grant_new_removal_or_cleanup_rights() -> Result<()> {
        let id = Uuid::new_v4();
        let upgrade: Action = serde_json::from_value(serde_json::json!({
            "kind": "upgrade", "plan": id
        }))?;
        let maintenance: Action = serde_json::from_value(serde_json::json!({
            "kind": "maintenance", "rule": id, "name": "Alt", "mode": "apply",
            "packages": {"kind":"all"}, "allow_major": false
        }))?;
        let Action::Maintenance(rule) = maintenance else {
            panic!("expected maintenance");
        };
        let off = AptPolicy {
            allow_removals: false,
            autoremove: false,
            autoclean: false,
        };
        assert_eq!(rule.apt, off);
        assert_eq!(upgrade, Action::Upgrade { plan: id, apt: off });
        Ok(())
    }

    #[test]
    fn removal_approval_is_specific_to_the_plan_and_update_phase() {
        let id = Uuid::new_v4();
        let test = |plan, method, allow_removals, autoremove| {
            let apt = AptPolicy {
                allow_removals,
                autoremove,
                autoclean: true,
            };
            let state = State {
                running: Some(Progress {
                    job: Job {
                        id: Uuid::new_v4(),
                        action: Action::Upgrade { plan, apt },
                    },
                    started: 1,
                    step: String::new(),
                }),
                plan: Some(Plan {
                    id,
                    checked: 1,
                    packages: Packages {
                        method,
                        removals: vec![Removal {
                            name: "old".into(),
                            arch: "arm64".into(),
                            version: "1".into(),
                        }],
                        updates: vec![],
                        held: vec![],
                        kept: vec![],
                    },
                }),
                ..State::default()
            };
            approved_plan(&state).is_some()
        };
        let another = Uuid::new_v4();
        assert!(!test(another, AptMethod::FullUpgrade, true, true));
        assert!(test(id, AptMethod::FullUpgrade, true, false));
        assert!(!test(id, AptMethod::FullUpgrade, false, true));
        assert!(test(another, AptMethod::Autoremove, false, true));
        assert!(!test(another, AptMethod::Autoremove, true, false));
        for method in [AptMethod::Upgrade, AptMethod::Selected, AptMethod::Install] {
            assert!(!test(id, method, true, true));
        }
    }

    #[test]
    fn major_approval_is_specific_to_the_proposal_and_expires_on_interruption() {
        let plan = Uuid::new_v4();
        let mut state = State {
            compose: Some(ComposePlan {
                checked: 1,
                projects: vec![ComposeProject {
                    name: "test".into(),
                    basis: "test".into(),
                    services: vec![],
                    updates: vec![ComposeUpdate {
                        id: plan,
                        major: true,
                        changes: vec![],
                    }],
                }],
            }),
            ..State::default()
        };
        let job = |action| Job {
            id: Uuid::new_v4(),
            action,
        };
        assert!(!accepts(&state, &job(Action::ComposeUpdate { plan })));
        assert!(!accepts(
            &state,
            &job(Action::ComposeMajor {
                plan: Uuid::new_v4()
            })
        ));
        let approved = job(Action::ComposeMajor { plan });
        assert!(accepts(&state, &approved));
        state.running = Some(Progress {
            job: approved.clone(),
            started: 2,
            step: "Start".into(),
        });
        recover(&mut state);
        state.pending_ack = false;
        assert!(!accepts(&state, &job(approved.action)));
        assert!(accepts(&state, &job(Action::ComposeScan)));
    }

    #[test]
    fn interrupted_jobs_are_not_repeated_or_mistaken_for_success() {
        let job = Job {
            id: Uuid::new_v4(),
            action: Action::Scan,
        };
        let mut state = State {
            running: Some(Progress {
                job: job.clone(),
                started: 1,
                step: "Test".into(),
            }),
            ..State::default()
        };
        recover(&mut state);
        assert!(state.running.is_none());
        assert!(matches!(
            state.last.as_ref().unwrap().result,
            ResultCode::Unknown
        ));
        assert!(!accepts(&state, &job));
        let retry = Job {
            id: Uuid::new_v4(),
            ..job.clone()
        };
        assert!(!accepts(&state, &retry));
        state.pending_ack = false;
        assert!(!accepts(&state, &job));
        assert!(accepts(&state, &retry));
    }
}
