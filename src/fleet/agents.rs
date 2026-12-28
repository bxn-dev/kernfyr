use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use tokio::fs;
use updater_link::{AgentUpdate, Report, checksum};

pub(super) struct Agents(Vec<(PathBuf, AgentUpdate)>);

impl Agents {
    pub(super) async fn load(root: &Path) -> Self {
        let dist = root.join("dist");
        let version = match fs::read_to_string(dist.join("agent-version")).await {
            Ok(version) => version,
            // A development checkout can supply just the native binary.
            Err(error) => {
                if error.kind() != ErrorKind::NotFound {
                    tracing::warn!(%error, "agent.version.unavailable");
                }
                return Self(Vec::new());
            }
        };
        let mut agents = Vec::new();
        for (arch, abi) in [("x86_64", "amd64"), ("aarch64", "arm64"), ("arm", "armhf")] {
            let path = dist.join(format!("updater-agent-{abi}"));
            let binary = match fs::read(&path).await {
                Ok(bytes) => bytes,
                Err(error) => {
                    tracing::warn!(abi, %error, "agent.binary.unavailable");
                    continue;
                }
            };
            agents.push((
                path,
                AgentUpdate {
                    arch: arch.into(),
                    version: version.trim().into(),
                    size: binary.len(),
                    sha256: checksum(&binary),
                },
            ));
        }
        Self(agents)
    }

    pub(super) fn offer(&self, report: &Report) -> Option<&AgentUpdate> {
        self.0
            .iter()
            .map(|(_, update)| update)
            .find(|update| update.applies_to(&report.version, &report.arch))
    }

    pub(super) async fn read(&self, update: &AgentUpdate) -> Result<Vec<u8>> {
        let (path, _) = self
            .0
            .iter()
            .find(|(_, asset)| asset == update)
            .context("Unknown agent build")?;
        Ok(fs::read(path).await?)
    }
}
