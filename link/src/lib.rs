//! Authenticated controller-to-agent channel and update protocol.

mod transport;

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
pub use transport::{Channel, Identity, Pin, checksum};
use uuid::Uuid;

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Command {
    Ping,
    Run(Job),
    Ack(Uuid),
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Event {
    Pong { reboot_required: bool },
    State(Box<Report>),
    Rejected(Uuid),
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    Scan,
    Upgrade { plan: Uuid },
    ComposeScan,
    ComposeUpdate { plan: Uuid },
    ComposeMajor { plan: Uuid },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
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
    pub changes: Vec<Package>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<ImageChange>,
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
    pub held: Vec<String>,
    pub kept: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Plan {
    pub id: Uuid,
    pub checked: i64,
    pub packages: Packages,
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
    pub compose: Option<ComposePlan>,
    pub running: Option<Progress>,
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
    pub compose_supported: bool,
    pub reboot_required: bool,
    pub state: State,
}
