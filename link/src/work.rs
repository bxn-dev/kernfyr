use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

const MAX_STACK_BYTES: usize = 128 * 1024;
const MAX_SELECTION_BYTES: usize = 32 * 1024;

// Keep the editor contents out of Job, Progress, history and debug output.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stack {
    pub project: String,
    pub compose: String,
    pub env: String,
}

impl Stack {
    pub fn valid(&self) -> bool {
        project_name(&self.project)
            && !self.compose.trim().is_empty()
            && self.compose.len() + self.env.len() <= MAX_STACK_BYTES
            && !self.compose.contains('\0')
            && !self.env.contains('\0')
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Check,
    Apply,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AptPolicy {
    pub allow_removals: bool,
    pub autoremove: bool,
    pub autoclean: bool,
}

impl Default for AptPolicy {
    fn default() -> Self {
        Self {
            allow_removals: true,
            autoremove: true,
            autoclean: true,
        }
    }
}

impl AptPolicy {
    // Older controllers never authorized removals or post-update hooks.
    pub fn legacy() -> Self {
        Self {
            allow_removals: false,
            autoremove: false,
            autoclean: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Maintenance {
    pub rule: Uuid,
    pub name: String,
    pub mode: Mode,
    pub packages: Option<Selection>,
    pub docker: Option<Selection>,
    pub allow_major: bool,
    #[serde(default = "AptPolicy::legacy")]
    pub apt: AptPolicy,
}

impl Maintenance {
    pub fn valid(&self) -> bool {
        (self.packages.is_some() || self.docker.is_some())
            && self.packages.as_ref().is_none_or(|s| s.valid(false))
            && self.docker.as_ref().is_none_or(|s| s.valid(true))
            && (1..=64).contains(&self.name.trim().chars().count())
            && self.name == self.name.trim()
            && !self.name.chars().any(char::is_control)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "names",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Selection {
    All,
    Only(BTreeSet<String>),
    Except(BTreeSet<String>),
}

impl Selection {
    pub fn package(&self, name: &str) -> bool {
        self.includes(name.split(':').next().unwrap_or(name), None)
    }

    pub fn service(&self, project: &str, service: &str) -> bool {
        self.includes(project, Some(service))
    }

    fn includes(&self, name: &str, service: Option<&str>) -> bool {
        let (Self::Only(names) | Self::Except(names)) = self else {
            return true;
        };
        let found =
            names.contains(name) || service.is_some_and(|s| names.contains(&format!("{name}/{s}")));
        found == matches!(self, Self::Only(_))
    }

    pub fn valid(&self, docker: bool) -> bool {
        let (Self::Only(names) | Self::Except(names)) = self else {
            return true;
        };
        !names.is_empty()
            && names.iter().map(String::len).sum::<usize>() <= MAX_SELECTION_BYTES
            && names.iter().all(|n| {
                if docker {
                    n.split_once('/').map_or_else(
                        || project_name(n),
                        |(project, service)| {
                            project_name(project)
                                && (1..=255).contains(&service.len())
                                && service
                                    .bytes()
                                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
                        },
                    )
                } else {
                    package_name(n)
                }
            })
    }
}

fn project_name(s: &str) -> bool {
    (1..=63).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_-".contains(&c))
}

pub fn package_name(s: &str) -> bool {
    (2..=255).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"+.-".contains(&c))
}

pub fn service_name(s: &str) -> bool {
    (9..=255).contains(&s.len())
        && s.ends_with(".service")
        && !s.ends_with("@.service")
        && !s.starts_with('-')
        && s != "updater-agent.service"
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"@_.:-".contains(&c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selectors_are_exact_and_can_cover_a_whole_stack() {
        let chosen = Selection::Only(["curl".into(), "web/api".into()].into());
        assert!(chosen.package("curl:amd64"));
        assert!(!chosen.package("curl-doc"));
        assert!(chosen.service("web", "api"));
        assert!(!chosen.service("web", "db"));
        let ignored = Selection::Except(["web".into()].into());
        assert!(!ignored.service("web", "new"));
        assert!(ignored.service("web2", "new"));
        assert!(!Selection::Only(BTreeSet::new()).valid(false));
    }

    #[test]
    fn inputs_cannot_be_paths_flags_patterns_or_apt_expressions() {
        for value in ["../other", "", "--help", "*", "x/y", "x;y", "a\nb"] {
            assert!(!project_name(value));
            assert!(!package_name(value));
            assert!(!service_name(&format!("{value}.service")));
        }
        assert!(package_name("libstdc++6"));
        assert!(!package_name("curl=1"));
        assert!(service_name("getty@tty1.service"));
        assert!(!service_name("getty@.service"));
        assert!(!service_name("updater-agent.service"));
    }
}
