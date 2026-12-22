mod packages;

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
    Action, Channel, Command, Event, Identity, Job, Outcome, Package, Pin, Progress, Report,
    ResultCode, State, now,
};
use uuid::Uuid;

const DIR: &str = "/var/lib/updater-agent";
const STATE: &str = "/var/lib/updater-agent/state.json";
const IDENTITY: &str = "/var/lib/updater-agent/identity.pem";

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .without_time()
        .with_writer(io::stderr)
        .init();
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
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
        [arg] if arg == "guard" => {
            let state = read_state()?;
            let plan = state.plan.context("No approved plan")?;
            ensure!(
                state
                    .running
                    .is_some_and(|p| p.job.action == Action::Upgrade { plan: plan.id }),
                "No approved upgrade"
            );
            packages::guard(io::stdin().lock(), &plan.packages.updates)
        }
        [arg, bind, pin] if arg == "serve" => serve(bind, pin.parse()?).await,
        _ => bail!(
            "Usage: updater-agent identity | check ADDRESS:PORT | serve ADDRESS:PORT CENTRAL_PIN"
        ),
    }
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
        state.pending_ack = true;
        state.last = Some(Outcome {
            detail: format!(
                "Agent unterbrochen: {}. Gast lokal prüfen, dann neu suchen.",
                progress.step
            ),
            progress,
            finished: now(),
            result: ResultCode::Unknown,
            changes: Vec::new(),
        });
    }
}

async fn serve(bind: &str, pin: Pin) -> Result<()> {
    let identity = Identity::load(Path::new(IDENTITY))?;
    let listener = TcpListener::bind(bind).await?;
    let mut state = read_state()?;
    recover(&mut state);
    let report = Report {
        hostname: fs::read_to_string("/proc/sys/kernel/hostname")?
            .trim()
            .to_owned(),
        os: packages::release_info("PRETTY_NAME")?,
        arch: env::consts::ARCH.to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        reboot_required: reboot_required(),
        state,
    };
    let (reports, rx) = watch::channel(report.clone());
    let (commands, jobs) = mpsc::channel(1);
    let mut worker = Worker { report, reports };
    tracing::info!(%bind, "agent.listening");
    // Dropping a WebSocket must not cancel an in-flight dpkg transaction.
    tokio::select! {
        result = network(listener, identity, pin, rx, commands) => result,
        result = worker.run(jobs) => result,
    }
}

async fn network(
    listener: TcpListener,
    identity: Identity,
    pin: Pin,
    mut reports: watch::Receiver<Report>,
    commands: mpsc::Sender<Work>,
) -> Result<()> {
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
        if session(channel, &mut reports, &commands).await.is_err() {
            tracing::info!(%peer, "agent.disconnected");
        }
    }
}

enum Work {
    Run(Job, oneshot::Sender<bool>),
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
                    Command::Run(job) => {
                        // Don't wait behind a running install. Only the worker can
                        // accept a new job, even when two frames arrive together.
                        if reports.borrow().state.running.is_some() {
                            channel.send(&Event::Rejected(job.id)).await?;
                            continue;
                        }
                        let (reply, accepted) = oneshot::channel();
                        commands.send(Work::Run(job, reply)).await?;
                        if !accepted.await? {
                            channel.send(&Event::Rejected(job.id)).await?;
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
            Action::Scan => true,
            Action::Upgrade { plan } => state
                .plan
                .as_ref()
                .is_some_and(|p| p.id == plan && !p.packages.updates.is_empty()),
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
            self.execute(Job {
                id: Uuid::new_v4(),
                action: Action::Scan,
            })
            .await?;
        }
        loop {
            // Handle SIGTERM between jobs, not halfway through an installation.
            tokio::select! {
                _ = stop.recv() => return Ok(()),
                command = jobs.recv() => match command.context("Network task stopped")? {
                    Work::Run(job, reply) => {
                        let allowed = accepts(&self.report.state, &job);
                        if reply.send(allowed).is_ok() && allowed {
                            self.execute(job).await?;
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

    async fn execute(&mut self, job: Job) -> Result<()> {
        self.report.state.running = Some(Progress {
            job,
            started: now(),
            step: "Paketquellen aktualisieren".to_owned(),
        });
        self.publish()?;
        let mut changes = Vec::new();
        let (result, detail) = match self.perform(job.action, &mut changes).await {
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
            changes,
        });
        state.pending_ack = true;
        self.publish()
    }

    async fn perform(&mut self, action: Action, changes: &mut Vec<Package>) -> Result<String> {
        let approved = self.report.state.plan.take();
        packages::refresh().await?;
        self.step("Updates und Abhängigkeiten prüfen")?;
        let current = packages::inspect().await?;
        if action == Action::Scan {
            let n = current.packages.updates.len();
            self.report.state.plan = Some(current);
            return Ok(match n {
                0 => "Keine Pakete zur Installation bereit.".to_owned(),
                1 => "1 Paket zur Installation bereit.".to_owned(),
                n => format!("{n} Pakete zur Installation bereit."),
            });
        }
        let approved = approved.context("Kein Paketstand freigegeben.")?;
        if approved.packages != current.packages {
            self.report.state.plan = Some(current);
            bail!(
                "Paketstand geändert. Nichts installiert. Neue Liste prüfen und erneut freigeben."
            );
        }
        self.report.state.plan = Some(approved);
        self.step("Pakete installieren")?;
        let install = packages::install().await;
        self.report.state.plan = None;
        install?;
        self.step("Installation kontrollieren")?;
        packages::verify(&current.packages.updates).await?;
        *changes = current.packages.updates;
        self.report.state.plan = Some(packages::inspect().await?);
        Ok(match changes.len() {
            1 => "1 Paket installiert und geprüft.".to_owned(),
            n => format!("{n} Pakete installiert und geprüft."),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_jobs_are_not_repeated_or_mistaken_for_success() {
        let job = Job {
            id: Uuid::new_v4(),
            action: Action::Scan,
        };
        let mut state = State {
            running: Some(Progress {
                job,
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
            ..job
        };
        assert!(!accepts(&state, &retry));
        state.pending_ack = false;
        assert!(!accepts(&state, &job));
        assert!(accepts(&state, &retry));
    }
}
