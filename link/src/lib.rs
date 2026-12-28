//! Authenticated controller-to-agent channel and update protocol.

mod transport;
mod work;

use std::time::{SystemTime, UNIX_EPOCH};

use semver::Version;
use serde::{Deserialize, Serialize};
pub use transport::{Channel, Identity, Pin, checksum};
use uuid::Uuid;
pub use work::{AptPolicy, Maintenance, Mode, Selection, Stack, package_name, service_name};

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[derive(Serialize, Deserialize)]
pub enum Command {
    Ping,
    Run(Job),
    Deploy { id: Uuid, stack: Stack },
    Search { id: Uuid, prefix: String },
    Ack(Uuid),
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Event {
    Pong {
        reboot_required: bool,
    },
    State(#[serde(serialize_with = "Report::serialize_snapshot")] Box<Report>),
    Rejected(Uuid),
    Packages {
        id: Uuid,
        names: Option<Vec<String>>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    Scan,
    AgentUpdate(AgentUpdate),
    Upgrade {
        plan: Uuid,
        #[serde(default = "AptPolicy::legacy")]
        apt: AptPolicy,
    },
    ComposeScan,
    ComposeUpdate {
        plan: Uuid,
    },
    ComposeMajor {
        plan: Uuid,
    },
    Inventory,
    Preview {
        package: String,
    },
    Install {
        plan: Uuid,
    },
    StartService {
        unit: String,
    },
    StartStack {
        project: String,
        service: Option<String>,
    },
    Deploy {
        project: String,
    },
    Maintenance(Box<Maintenance>),
}

/// The immutable guest artifact approved for one update job.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentUpdate {
    pub version: String,
    pub arch: String,
    pub size: usize,
    pub sha256: String,
}

impl AgentUpdate {
    fn valid_size(&self) -> bool {
        (1..=64 * 1024 * 1024).contains(&self.size)
    }

    pub fn applies_to(&self, version: &str, arch: &str) -> bool {
        let (Ok(current), Ok(next)) = (Version::parse(version), Version::parse(&self.version))
        else {
            return false;
        };
        self.arch == arch && self.valid_size() && next.cmp_precedence(&current).is_gt()
    }

    pub fn matches(&self, binary: &[u8]) -> bool {
        binary.len() == self.size && self.sha256 == checksum(binary)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub id: Uuid,
    pub action: Action,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Progress {
    pub job: Job,
    pub started: i64,
    pub step: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResultCode {
    Success,
    Error,
    Unknown,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Outcome {
    pub progress: Progress,
    pub finished: i64,
    pub result: ResultCode,
    pub detail: String,
    #[serde(flatten)]
    pub packages: AptChanges,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<ImageChange>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AptChanges {
    #[serde(rename = "changes")]
    pub updates: Vec<Package>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removals: Vec<Removal>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub orphans: Vec<Removal>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Removal {
    pub name: String,
    pub arch: String,
    pub version: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub arch: String,
    pub from: Option<String>,
    pub to: String,
    pub security: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Packages {
    pub updates: Vec<Package>,
    #[serde(default)]
    pub method: AptMethod,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removals: Vec<Removal>,
    pub held: Vec<String>,
    pub kept: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AptMethod {
    #[default]
    Upgrade,
    FullUpgrade,
    Selected,
    Install,
    Autoremove,
}

impl Packages {
    pub fn pending(&self) -> bool {
        !self.updates.is_empty() || !self.removals.is_empty()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Plan {
    pub id: Uuid,
    pub checked: i64,
    pub packages: Packages,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InstallPlan {
    pub package: String,
    pub plan: Plan,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Inventory {
    pub checked: i64,
    pub packages: Option<Vec<String>>,
    pub services: Option<Vec<Service>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Service {
    pub unit: String,
    pub active: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImageChange {
    pub project: String,
    pub service: String,
    pub from: String,
    pub to: String,
    pub previous: String,
    pub digest: String,
    pub source: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ComposeUpdate {
    pub id: Uuid,
    pub major: bool,
    pub changes: Vec<ImageChange>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ComposeService {
    pub name: String,
    pub image: String,
    pub running: usize,
    pub replicas: usize,
    pub digest: String,
    pub note: Option<String>,
    #[serde(default)]
    pub skipped: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ComposeProject {
    pub name: String,
    pub basis: String,
    pub services: Vec<ComposeService>,
    pub updates: Vec<ComposeUpdate>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ComposePlan {
    pub checked: i64,
    pub projects: Vec<ComposeProject>,
}

impl ComposePlan {
    pub fn proposal(&self, id: Uuid, major: bool) -> Option<(&ComposeProject, &ComposeUpdate)> {
        self.projects.iter().find_map(|project| {
            let update = project
                .updates
                .iter()
                .find(|u| u.id == id && u.major == major)?;
            Some((project, update))
        })
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct State {
    pub plan: Option<Plan>,
    pub install: Option<InstallPlan>,
    pub compose: Option<ComposePlan>,
    #[serde(alias = "agent_running")]
    pub running: Option<Progress>,
    #[serde(alias = "agent_last")]
    pub last: Option<Outcome>,
    pub pending_ack: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Report {
    pub hostname: String,
    pub os: String,
    pub arch: String,
    pub version: String,
    #[serde(default)]
    pub self_update: bool,
    #[serde(default)]
    pub compose_supported: bool,
    pub inventory: Option<Inventory>,
    pub reboot_required: bool,
    pub state: State,
}

impl Report {
    /// Store the same backwards-compatible snapshot that the agent sends.
    pub fn snapshot_json(&self) -> serde_json::Result<String> {
        #[derive(Serialize)]
        struct Snapshot<'a>(#[serde(serialize_with = "Report::serialize_snapshot")] &'a Report);

        serde_json::to_string(&Snapshot(self))
    }

    fn serialize_snapshot<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // A rolled-back controller must still be able to read its targets.
        // Keep unknown actions out of the v0.5 fields, not out of the HTTP API.
        let updating = |p: &Progress| matches!(p.job.action, Action::AgentUpdate(_));
        let running = self.state.running.as_ref().is_some_and(updating);
        let last = self
            .state
            .last
            .as_ref()
            .is_some_and(|o| updating(&o.progress));
        if !running && !last {
            return self.serialize(serializer);
        }
        let mut snapshot = serde_json::to_value(self).map_err(serde::ser::Error::custom)?;
        if let Some(state) = snapshot["state"].as_object_mut() {
            for (key, is_update) in [("running", running), ("last", last)] {
                if is_update && let Some(data) = state.remove(key) {
                    state.insert(format!("agent_{key}"), data);
                }
            }
        }
        snapshot.serialize(serializer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn older_controllers_can_skip_update_jobs_on_the_wire_and_in_storage() -> serde_json::Result<()>
    {
        let progress = json!({
            "job": {"id": Uuid::new_v4(), "action":{
                "kind":"agent_update", "arch":"x86_64", "version":"0.7.0", "size":1, "sha256":checksum(b"a")
            }},
            "step":"Restart", "started":1
        });
        let report: Report = serde_json::from_value(json!({
            "hostname":"lab", "os":"Debian", "arch":"x86_64", "version":"0.6.0",
            "reboot_required":false, "self_update":true,
            "state":{"pending_ack":false, "running":progress, "last":{
                "progress":progress, "finished":2, "result":"error", "detail":"Failed", "changes":[]
            }}
        }))?;
        let api = serde_json::to_value(&report)?;
        assert_eq!(api["state"]["running"], progress);
        assert_eq!(api["state"]["last"]["progress"], progress);

        let stored: Value = serde_json::from_str(&report.snapshot_json()?)?;
        let event = serde_json::to_value(Event::State(Box::new(report)))?;
        assert_eq!(stored, event["State"]);
        // v0.5 reads only these optional fields and rejects unknown actions.
        assert!(stored["state"]["running"].is_null());
        assert!(stored["state"]["last"].is_null());
        assert_eq!(
            serde_json::to_value(serde_json::from_value::<Report>(stored)?)?,
            api
        );
        Ok(())
    }
}
