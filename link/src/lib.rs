//! Authenticated controller-to-agent channel and update protocol.

mod transport;
mod work;

use std::time::{SystemTime, UNIX_EPOCH};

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
    State(Box<Report>),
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
    pub inventory: Option<Inventory>,
    pub reboot_required: bool,
    pub state: State,
}
