use std::io::Write;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{SocketAddr, UnixDatagram};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process;
use std::{env, fs};

use anyhow::{Context, Result, ensure};
use tempfile::NamedTempFile;
use tokio::sync::oneshot;
use updater_link::{
    Action, AgentUpdate, Channel, Command, Event, Job, Outcome, Pin, ResultCode, State, now,
};

use crate::{VERSION, Worker};

const BIN: &str = "/usr/local/sbin/updater-agent";
const ROLLBACK: &str =
    "Neue Agent-Version nicht gestartet oder nicht verbunden. Bisherige Version bleibt aktiv.";

pub(super) fn supported() -> bool {
    env::var_os("NOTIFY_SOCKET").is_some() && env::current_exe().is_ok_and(|p| p == Path::new(BIN))
}

pub(super) fn ready() -> Result<()> {
    let Some(socket) = env::var_os("NOTIFY_SOCKET") else {
        return Ok(());
    };
    let address = match socket.as_bytes().strip_prefix(b"@") {
        Some(name) => SocketAddr::from_abstract_name(name)?,
        None => SocketAddr::from_pathname(socket)?,
    };
    UnixDatagram::unbound()?.send_to_addr(b"READY=1", &address)?;
    Ok(())
}

fn finish(state: &mut State, result: ResultCode, detail: &str) -> Result<()> {
    state.last = Some(Outcome {
        progress: state.running.take().context("Missing agent update")?,
        finished: now(),
        result,
        detail: detail.into(),
        packages: Default::default(),
        images: Vec::new(),
    });
    state.pending_ack = true;
    Ok(())
}

impl Worker {
    pub(super) async fn receive_update(
        &mut self,
        job: Job,
        reply: oneshot::Sender<oneshot::Sender<Vec<u8>>>,
    ) -> Result<bool> {
        let id = job.id;
        self.begin(job, "Agent-Update empfangen und prüfen")?;
        let (transfer, binary) = oneshot::channel();
        let _ = reply.send(transfer);
        let detail = match binary.await {
            Ok(bytes) => {
                self.step("Neue Agent-Version starten und Verbindung prüfen")?;
                match stage(Path::new(BIN), &bytes) {
                    Ok(()) => return Ok(true),
                    Err(error) => {
                        tracing::warn!(%id, %error, "agent.stage.failed");
                        "Agent-Update nicht gespeichert. Speicherplatz und Schreibrechte prüfen."
                    }
                }
            }
            Err(_) => "Übertragung oder Signaturprüfung fehlgeschlagen. Agent unverändert.",
        };
        finish(&mut self.report.state, ResultCode::Error, detail)?;
        self.publish()?;
        Ok(false)
    }

    pub(super) async fn confirm_update(&mut self, channel: &mut Channel) -> Result<()> {
        channel
            .send(&Event::State(Box::new(self.report.clone())))
            .await?;
        ensure!(
            matches!(channel.receive().await?, Command::Ping),
            "Missing controller heartbeat"
        );

        // Persist before the single commit point. No session can see this
        // result yet. A crash before rename boots the old agent (see resume).
        finish(
            &mut self.report.state,
            ResultCode::Success,
            "Agent aktualisiert und verbunden.",
        )?;
        self.publish()?;
        ready()?;
        replace(Path::new(BIN))
    }
}

fn sync_dir(bin: &Path) -> Result<()> {
    fs::File::open(bin.parent().context("Missing agent directory")?)?.sync_all()?;
    Ok(())
}

fn stage(bin: &Path, binary: &[u8]) -> Result<()> {
    let mut file = NamedTempFile::new_in(bin.parent().context("Missing agent directory")?)?;
    file.write_all(binary)?;
    file.as_file()
        .set_permissions(fs::Permissions::from_mode(0o755))?;
    file.as_file().sync_all()?;
    file.persist(bin.with_extension("next"))?;
    sync_dir(bin)
}

fn take_trial(bin: &Path, update: &AgentUpdate) -> Result<()> {
    let trial = bin.with_extension("trial");
    // Consume the staged file exactly once, even across a power loss or a
    // failed exec. systemd always starts the still-installed binary.
    fs::rename(bin.with_extension("next"), &trial)?;
    sync_dir(bin)?;
    ensure!(update.matches(&fs::read(trial)?), "Agent artifact changed");
    Ok(())
}

fn replace(bin: &Path) -> Result<()> {
    fs::rename(bin.with_extension("trial"), bin)?;
    sync_dir(bin)
}

pub(super) fn check_trial(state: &State) -> Result<()> {
    let bin = Path::new(BIN).with_extension("trial");
    ensure!(
        env::var_os("NOTIFY_SOCKET").is_some() && env::current_exe()? == bin,
        "Not a managed trial"
    );
    let Some(Action::AgentUpdate(update)) = state.running.as_ref().map(|p| &p.job.action) else {
        anyhow::bail!("Missing agent update");
    };
    ensure!(
        update.version == VERSION
            && update.arch == env::consts::ARCH
            && update.matches(&fs::read(bin)?),
        "Wrong agent build"
    );
    Ok(())
}

pub(super) fn resume(state: &mut State, bind: &str, pin: Pin) -> Result<()> {
    let bin = Path::new(BIN);
    if let Some(Action::AgentUpdate(update)) = state.running.as_ref().map(|p| &p.job.action) {
        if supported()
            && update.applies_to(VERSION, env::consts::ARCH)
            && take_trial(bin, update).is_ok()
        {
            let error = process::Command::new(bin.with_extension("trial"))
                .args(["trial", bind, &pin.to_string()])
                .exec();
            return Err(error.into());
        }
        finish(state, ResultCode::Error, ROLLBACK)?;
    }
    if state.pending_ack
        && let Some(last) = &mut state.last
        && matches!(last.result, ResultCode::Success)
        && let Action::AgentUpdate(update) = &last.progress.job.action
        && update.version != VERSION
    {
        last.result = ResultCode::Error;
        last.detail = ROLLBACK.into();
    }
    if supported() {
        let _ = fs::remove_file(bin.with_extension("trial"));
        let _ = fs::remove_file(bin.with_extension("next"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use updater_link::{Progress, checksum};
    use uuid::Uuid;

    fn update() -> AgentUpdate {
        AgentUpdate {
            version: "999.0.0".into(),
            arch: env::consts::ARCH.into(),
            size: 3,
            sha256: checksum(b"new"),
        }
    }

    #[test]
    fn a_trial_can_only_start_once_and_does_not_replace_the_installed_agent() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let bin = dir.path().join("updater-agent");
        fs::write(&bin, b"old")?;
        stage(&bin, b"bad")?;
        assert!(take_trial(&bin, &update()).is_err());
        assert_eq!(fs::read(&bin)?, b"old");

        stage(&bin, b"new")?;
        take_trial(&bin, &update())?;
        assert!(take_trial(&bin, &update()).is_err());
        assert_eq!(fs::read(&bin)?, b"old");
        replace(&bin)?;
        assert_eq!(fs::read(&bin)?, b"new");
        assert_eq!(fs::metadata(&bin)?.permissions().mode() & 0o777, 0o755);
        Ok(())
    }

    #[test]
    fn returning_to_the_old_binary_reports_failure_even_after_writing_success() -> Result<()> {
        let id = Uuid::new_v4();
        let running = Progress {
            job: Job {
                id,
                action: Action::AgentUpdate(update()),
            },
            started: now(),
            step: "Restart".into(),
        };
        for before_rename in [false, true] {
            let mut state = State {
                running: Some(running.clone()),
                ..State::default()
            };
            if before_rename {
                finish(&mut state, ResultCode::Success, "OK")?;
            }
            resume(&mut state, "127.0.0.1:9443", checksum(b"pin").parse()?)?;
            assert!(state.running.is_none() && state.pending_ack);
            let last = state.last.unwrap();
            assert_eq!(last.progress.job.id, id);
            assert!(matches!(last.result, ResultCode::Error));
            assert_eq!(last.detail, ROLLBACK);
        }
        Ok(())
    }
}
