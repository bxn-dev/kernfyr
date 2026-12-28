use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use laravel::prelude::*;
use laravel::{db, task};
use serde::{Deserialize, Serialize};
use serde_json::json;
use updater_link::{
    Action, AptPolicy, Job, Maintenance, Mode, Outcome, ResultCode, Selection, now,
};
use uuid::Uuid;

use super::schedule::Schedule;
use super::{Fleet, Registry, Target, body};
use crate::http::{form_errors, visit};

type Targets = BTreeMap<String, Target>;
type Dispatch = Vec<(String, Job)>;
const RECONNECT_GRACE: i64 = 60;

#[derive(Clone, Default, Deserialize, Serialize)]
pub(super) struct Automation {
    allow_major: bool,
    #[serde(default)]
    pub(super) apt: AptPolicy,
    groups: BTreeMap<Uuid, Group>,
    rules: BTreeMap<Uuid, Rule>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Group {
    name: String,
    targets: BTreeSet<String>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    name: String,
    // None is the built-in "Alle" group. Resolve its membership at start.
    group: Option<Uuid>,
    pilot: bool,
    mode: Mode,
    packages: Option<Selection>,
    docker: Option<Selection>,
    schedule: Option<Schedule>,
}

impl Spec {
    fn work(&self, rule: Uuid, allow_major: bool, apt: AptPolicy) -> Maintenance {
        Maintenance {
            rule,
            name: self.name.clone(),
            mode: self.mode,
            packages: self.packages.clone(),
            docker: self.docker.clone(),
            allow_major: allow_major && self.docker.is_some() && self.mode == Mode::Apply,
            apt,
        }
    }

    fn next(&self, after: i64) -> Result<Option<i64>, &'static str> {
        self.schedule
            .as_ref()
            .map(|s| s.next(after))
            .transpose()
            .map_err(|_| "Prüfe Wochentage, Uhrzeit, Zeitzone und Dauer des Wartungsfensters.")
    }
}

#[derive(Clone, Deserialize, Serialize)]
struct Rule {
    spec: Spec,
    paused: bool,
    next: Option<i64>,
    last: Option<Batch>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Batch {
    started: i64,
    until: Option<i64>,
    pilot: Option<String>,
    targets: BTreeMap<String, Status>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum Status {
    Waiting,
    Sent { job: Uuid },
    Success,
    Error,
    Unknown { job: Option<Uuid> },
    Missed,
    Blocked,
    Unsupported,
}

impl Rule {
    fn active(&self) -> bool {
        self.last.as_ref().is_some_and(|b| {
            b.targets
                .values()
                .any(|s| matches!(s, Status::Waiting | Status::Sent { .. }))
        })
    }

    fn due(&self, at: i64) -> bool {
        self.next.is_some_and(|next| next <= at)
    }

    fn begin(&mut self, groups: &BTreeMap<Uuid, Group>, targets: &Targets, at: i64, manual: bool) {
        let mut started = at;
        let mut until = None;
        if !manual && let (Some(schedule), Some(next)) = (&self.spec.schedule, self.next) {
            let duration = schedule.duration();
            // After a long outage, skip old windows but still use an open one.
            started = schedule
                .next(at - duration)
                .ok()
                .filter(|n| *n <= at)
                .unwrap_or(next);
            until = Some(started + duration);
            self.next = schedule.next(at).ok();
        }
        self.last = Some(Batch {
            started,
            until,
            pilot: None,
            targets: targets
                .keys()
                .filter(|id| {
                    self.spec.group.is_none_or(|key| {
                        groups
                            .get(&key)
                            .is_some_and(|group| group.targets.contains(*id))
                    })
                })
                .map(|id| (id.clone(), Status::Waiting))
                .collect(),
        });
    }
}

impl Batch {
    fn stop_waiting(&mut self, status: Status) {
        for current in self.targets.values_mut() {
            if *current == Status::Waiting {
                *current = status;
            }
        }
    }

    fn advance(
        &mut self,
        targets: &Targets,
        at: i64,
        pilot: bool,
        reserved: &mut BTreeSet<String>,
    ) -> DispatchIds {
        let mut changes = DispatchIds::default();
        let expired = self.until.is_some_and(|end| at >= end);
        for (id, status) in &mut self.targets {
            if let Status::Sent { job } = *status {
                // Only a matching Outcome is success. A restart, rejection or
                // disconnection never authorizes resending a claimed job.
                let target = &targets[id];
                if (target.online
                    && !target.matches(job)
                    && target.queued.as_ref().is_none_or(|j| j.id != job))
                    || (!target.online
                        && (expired || self.until.is_none() && at - target.seen >= RECONNECT_GRACE))
                {
                    *status = Status::Unknown { job: Some(job) };
                    changes.changed = true;
                }
            }
        }
        if !self.targets.values().any(|s| *s == Status::Waiting) {
            return changes;
        }
        if expired {
            self.stop_waiting(Status::Missed);
            changes.changed = true;
            return changes;
        }
        if let Some(id) = &self.pilot {
            match self.targets.get(id) {
                Some(Status::Success) => {}
                Some(Status::Sent { .. }) => return changes,
                _ => {
                    self.stop_waiting(Status::Blocked);
                    changes.changed = true;
                    return changes;
                }
            }
        }
        for (id, status) in &mut self.targets {
            if *status != Status::Waiting {
                continue;
            }
            let target = &targets[id];
            if !target.online || target.busy() || reserved.contains(id) {
                if self.until.is_none() {
                    *status = Status::Missed;
                    changes.changed = true;
                }
                continue;
            }
            changes.changed = true;
            if target.report.inventory.is_none() {
                *status = Status::Unsupported;
                continue;
            }
            let job = Uuid::new_v4();
            *status = Status::Sent { job };
            reserved.insert(id.clone());
            changes.jobs.push((id.clone(), job));
            if pilot && self.pilot.is_none() {
                self.pilot = Some(id.clone());
                break;
            }
        }
        changes
    }
}

#[derive(Default)]
struct DispatchIds {
    changed: bool,
    jobs: Vec<(String, Uuid)>,
}

#[derive(db::FromRow)]
struct Saved {
    state: String,
}

impl Automation {
    pub(super) async fn load() -> laravel::Result<Self> {
        let rows = db::query!("SELECT state FROM automation")
            .select_as::<Saved>()
            .await?;
        match rows.first() {
            Some(row) => Ok(serde_json::from_str(&row.state)?),
            None => Ok(Self::default()),
        }
    }

    pub(super) async fn persist(&self, tx: &mut db::Transaction<'_>) -> laravel::Result<()> {
        let state = serde_json::to_string(self)?;
        db::query!(
            tx,
            "INSERT INTO automation (id, state) VALUES (1, {state})
            ON CONFLICT(id) DO UPDATE SET state = excluded.state"
        )
        .update()
        .await?;
        Ok(())
    }

    pub(super) fn remove_target(&mut self, id: &str) {
        for group in self.groups.values_mut() {
            group.targets.remove(id);
        }
        for batch in self.rules.values_mut().filter_map(|r| r.last.as_mut()) {
            batch.targets.remove(id);
            if batch.pilot.as_deref() == Some(id) {
                batch.stop_waiting(Status::Blocked);
                batch.pilot = None;
            }
        }
    }

    pub(super) fn completed(&self, id: &str, outcome: &Outcome) -> Option<Self> {
        let job = &outcome.progress.job;
        let Action::Maintenance(work) = &job.action else {
            return None;
        };
        let last = self.rules.get(&work.rule)?.last.as_ref()?;
        // A late outcome can settle an unconfirmed claim, never reopen a
        // closed window or overwrite the result of a more recent batch.
        match last.targets.get(id)? {
            Status::Sent { job: key } | Status::Unknown { job: Some(key) } if *key == job.id => {}
            _ => return None,
        }
        let mut updated = self.clone();
        let batch = updated.rules.get_mut(&work.rule)?.last.as_mut()?;
        *batch.targets.get_mut(id)? = match outcome.result {
            ResultCode::Success => Status::Success,
            ResultCode::Error => Status::Error,
            ResultCode::Unknown => Status::Unknown { job: None },
        };
        Some(updated)
    }

    fn advance(&mut self, targets: &Targets, at: i64, manual: Option<Uuid>) -> Option<Dispatch> {
        let mut changed = false;
        let mut dispatch = Vec::new();
        let mut reserved = BTreeSet::new();
        for (&id, rule) in &mut self.rules {
            if manual.is_some_and(|key| key != id) {
                continue;
            }
            if manual.is_some() || (!rule.active() && rule.due(at)) {
                rule.begin(&self.groups, targets, at, manual.is_some());
                changed = true;
            }
            let Some(batch) = &mut rule.last else {
                continue;
            };
            let changes = batch.advance(targets, at, rule.spec.pilot, &mut reserved);
            changed |= changes.changed;
            for (target, job) in changes.jobs {
                let action =
                    Action::Maintenance(Box::new(rule.spec.work(id, self.allow_major, self.apt)));
                dispatch.push((target, Job { id: job, action }));
            }
        }
        changed.then_some(dispatch)
    }

    fn change(&mut self, edit: Edit, targets: &Targets, at: i64) -> Result<Dispatch, &'static str> {
        let missing = "Eintrag nicht mehr vorhanden. Lade die Seite neu.";
        match edit {
            Edit::Settings { allow_major, apt } => {
                self.allow_major = allow_major;
                if let Some(apt) = apt {
                    self.apt = apt;
                }
            }
            Edit::Group { id, group } => {
                if id.is_some_and(|key| !self.groups.contains_key(&key)) {
                    return Err(missing);
                }
                let name = group.name.to_lowercase();
                if name == "alle"
                    || !(1..=64).contains(&name.chars().count())
                    || group.name != group.name.trim()
                    || group.name.chars().any(char::is_control)
                    || self
                        .groups
                        .iter()
                        .any(|(key, g)| Some(*key) != id && g.name.to_lowercase() == name)
                {
                    return Err("Wähle einen eindeutigen Gruppennamen mit 1–64 Zeichen.");
                }
                if group.targets.iter().any(|key| !targets.contains_key(key)) {
                    return Err("Ein Zielsystem wurde inzwischen entfernt.");
                }
                self.groups.insert(id.unwrap_or_else(Uuid::new_v4), group);
            }
            Edit::DeleteGroup { id } => {
                if self.rules.values().any(|r| r.spec.group == Some(id)) {
                    return Err("Ordne die Jobs der Gruppe zuerst einer anderen Gruppe zu.");
                }
                self.groups.remove(&id).ok_or(missing)?;
            }
            Edit::Rule { id, spec } => {
                if spec
                    .group
                    .is_some_and(|key| !self.groups.contains_key(&key))
                    || spec.pilot && spec.group.is_none()
                {
                    return Err("Für einen Vorabtest ist eine eigene Gruppe nötig.");
                }
                let old = match id {
                    None => None,
                    Some(key) => Some(self.rules.get(&key).ok_or(missing)?),
                };
                if old.is_some_and(Rule::active) {
                    return Err("Pausiere den Job oder warte, bis er abgeschlossen ist.");
                }
                let id = id.unwrap_or_else(Uuid::new_v4);
                if !spec.work(id, false, self.apt).valid() {
                    return Err("Prüfe den Namen und wähle APT-Pakete oder Docker-Dienste aus.");
                }
                let paused = spec.schedule.is_some() && old.is_some_and(|r| r.paused);
                let mut next = spec.next(at)?;
                if paused {
                    next = None;
                }
                self.rules.insert(
                    id,
                    Rule {
                        spec,
                        paused,
                        next,
                        last: old.and_then(|r| r.last.clone()),
                    },
                );
            }
            Edit::Pause { id, paused } => {
                let rule = self.rules.get_mut(&id).ok_or(missing)?;
                rule.paused = paused;
                rule.next = if paused { None } else { rule.spec.next(at)? };
                if paused && let Some(batch) = &mut rule.last {
                    batch.stop_waiting(Status::Blocked);
                }
            }
            Edit::DeleteRule { id } => {
                if self.rules.get(&id).ok_or(missing)?.active() {
                    return Err("Pausiere den Job oder warte, bis er abgeschlossen ist.");
                }
                self.rules.remove(&id);
            }
            Edit::Run { id } => {
                let rule = self.rules.get(&id).ok_or(missing)?;
                if rule.active() || rule.due(at) {
                    return Err("Dieser Job wird bereits ausgeführt.");
                }
                return Ok(self.advance(targets, at, Some(id)).unwrap_or_default());
            }
        }
        Ok(Vec::new())
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Edit {
    Settings {
        allow_major: bool,
        apt: Option<AptPolicy>,
    },
    Group {
        id: Option<Uuid>,
        group: Group,
    },
    DeleteGroup {
        id: Uuid,
    },
    Rule {
        id: Option<Uuid>,
        spec: Spec,
    },
    Pause {
        id: Uuid,
        paused: bool,
    },
    DeleteRule {
        id: Uuid,
    },
    Run {
        id: Uuid,
    },
}

impl Registry {
    async fn save_and_dispatch(
        &mut self,
        automation: Automation,
        jobs: Dispatch,
    ) -> laravel::Result<()> {
        // Persist all claims before releasing a single command to a guest.
        // Even a process exit between commit and send cannot double-run a job.
        db::transaction(async |tx| automation.persist(tx).await).await?;
        self.automation = automation;
        self.revision = Uuid::new_v4();
        for (id, job) in jobs {
            if let Some(target) = self.targets.get_mut(&id)
                && !target.queue(job, None)
            {
                target.notice = Some("Auftrag nicht gesendet. Verbindung prüfen.");
            }
        }
        Ok(())
    }
}

pub(crate) async fn edit(fleet: Inject<Fleet>, request: Request) -> laravel::Result<Response> {
    let problem = form_errors(&request, "action");
    let Some(edit) = body::<Edit>(&request) else {
        return Ok(problem(422, "Prüfe die Angaben zur Automatisierung."));
    };
    let mut registry = fleet.live.lock().await;
    let revision = request.header("X-Updater-Config");
    if (revision.is_some() || visit(&request).is_some())
        && revision.and_then(|v| v.parse::<Uuid>().ok()) != Some(registry.config_revision)
    {
        return Ok(problem(
            409,
            "Die Konfiguration wurde inzwischen geändert. Prüfe den neuen Stand, bevor du fortfährst.",
        ));
    }
    let changes_config = !matches!(edit, Edit::Run { .. });
    let mut automation = registry.automation.clone();
    let note = match &edit {
        Edit::Run { .. } => "Job gestartet.",
        Edit::Pause { paused: true, .. } => "Job pausiert.",
        Edit::Pause { paused: false, .. } => "Job fortgesetzt.",
        Edit::DeleteGroup { .. } => "Gruppe gelöscht.",
        Edit::DeleteRule { .. } => "Job gelöscht.",
        Edit::Settings { .. } => "Einstellungen gespeichert.",
        Edit::Group { .. } => "Gruppe gespeichert.",
        Edit::Rule { .. } => "Job gespeichert.",
    };
    let jobs = match automation.change(edit, &registry.targets, now()) {
        Ok(jobs) => jobs,
        Err(message) => return Ok(problem(422, message)),
    };
    registry.save_and_dispatch(automation, jobs).await?;
    if changes_config {
        registry.config_revision = registry.revision;
    }
    if let Some(page) = visit(&request) {
        return Ok(page.flash("notice", note).back().into_response());
    }
    Ok(Json(json!({ "saved": true })).into_response())
}

async fn tick(fleet: &Fleet) -> laravel::Result<()> {
    let mut registry = fleet.live.lock().await;
    let at = now();
    if registry
        .automation
        .rules
        .values()
        .any(|r| r.active() || r.due(at))
    {
        let mut automation = registry.automation.clone();
        if let Some(jobs) = automation.advance(&registry.targets, at, None) {
            registry.save_and_dispatch(automation, jobs).await?;
        }
    }
    Ok(())
}

pub(super) fn start(fleet: Arc<Fleet>) {
    drop(task::spawn(async move {
        loop {
            if tick(&fleet).await.is_err() {
                tracing::error!("automation.tick.failed");
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use updater_link::{Inventory, Progress, Report, State};

    fn guest(id: &str) -> (String, Target) {
        let report = Report {
            hostname: id.into(),
            os: "Debian".into(),
            arch: "amd64".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            self_update: false,
            compose_supported: true,
            inventory: Some(Inventory {
                checked: 0,
                packages: None,
                services: None,
            }),
            reboot_required: false,
            state: State::default(),
        };
        (
            id.into(),
            Target {
                id: id.into(),
                label: id.into(),
                host: id.into(),
                port: 9443,
                pin: String::new(),
                seen: 0,
                report: Box::new(report),
                online: true,
                queued: None,
                notice: None,
                sender: None,
                search: None,
            },
        )
    }

    fn spec() -> Spec {
        Spec {
            name: "Sonntag".into(),
            group: None,
            pilot: false,
            mode: Mode::Apply,
            packages: Some(Selection::Except(["sudo".into()].into())),
            docker: Some(Selection::Only(["web/api".into()].into())),
            schedule: None,
        }
    }

    fn outcome(job: Job, result: ResultCode) -> Outcome {
        Outcome {
            progress: Progress {
                job,
                started: 0,
                step: String::new(),
            },
            finished: 5,
            result,
            detail: String::new(),
            packages: Default::default(),
            images: Vec::new(),
        }
    }

    #[test]
    fn apt_defaults_migrate_and_dispatch_uses_current_opt_outs() {
        let mut plan: Automation =
            serde_json::from_str(r#"{"allow_major":false,"groups":{},"rules":{}}"#).unwrap();
        assert!(plan.apt.allow_removals && plan.apt.autoremove && plan.apt.autoclean);
        let targets = Targets::from([guest("pi")]);
        plan.change(
            Edit::Rule {
                id: None,
                spec: spec(),
            },
            &targets,
            0,
        )
        .unwrap();
        let id = *plan.rules.keys().next().unwrap();
        let policy = AptPolicy {
            allow_removals: false,
            autoremove: true,
            autoclean: false,
        };
        for apt in [Some(policy), None] {
            plan.change(
                Edit::Settings {
                    allow_major: false,
                    apt,
                },
                &targets,
                1,
            )
            .unwrap();
        }
        let mut restored: Automation =
            serde_json::from_slice(&serde_json::to_vec(&plan).unwrap()).unwrap();
        let sent = restored.change(Edit::Run { id }, &targets, 2).unwrap();
        let Action::Maintenance(work) = &sent[0].1.action else {
            panic!("expected maintenance");
        };
        assert_eq!(work.apt, policy);
        assert!(!work.allow_major);
    }

    #[test]
    fn all_is_dynamic_and_auto_major_requires_a_current_opt_in() {
        let mut plan = Automation::default();
        let mut targets = Targets::from([guest("a")]);
        plan.change(
            Edit::Rule {
                id: None,
                spec: spec(),
            },
            &targets,
            0,
        )
        .unwrap();
        let id = *plan.rules.keys().next().unwrap();
        for enabled in [false, true, false] {
            targets.insert("b".into(), guest("b").1);
            let sent = plan.change(Edit::Run { id }, &targets, 1).unwrap();
            assert_eq!(sent.len(), 2);
            assert!(plan.change(Edit::Run { id }, &targets, 2).is_err());
            for (name, job) in sent {
                let Action::Maintenance(work) = &job.action else {
                    panic!()
                };
                assert_eq!(work.allow_major, enabled);
                assert_eq!(work.packages, spec().packages);
                assert_eq!(work.docker, spec().docker);
                plan = plan
                    .completed(&name, &outcome(job, ResultCode::Success))
                    .unwrap();
            }
            plan.change(
                Edit::Settings {
                    allow_major: !enabled,
                    apt: None,
                },
                &targets,
                3,
            )
            .unwrap();
        }
        let mut check = spec();
        check.mode = Mode::Check;
        assert!(!check.work(id, true, plan.apt).allow_major);
        assert!(
            !Spec {
                docker: None,
                ..spec()
            }
            .work(id, true, plan.apt)
            .allow_major
        );
    }

    #[test]
    fn disconnected_pilot_is_not_replayed_and_only_success_releases_the_group() {
        let mut targets = Targets::from([guest("a"), guest("b"), guest("c")]);
        let mut plan = Automation::default();
        let group = Group {
            name: "Web".into(),
            targets: ["a".into(), "c".into()].into(),
        };
        plan.change(Edit::Group { id: None, group }, &targets, 0)
            .unwrap();
        let group = *plan.groups.keys().next().unwrap();
        let spec = Spec {
            group: Some(group),
            pilot: true,
            ..spec()
        };
        plan.change(Edit::Rule { id: None, spec }, &targets, 0)
            .unwrap();
        let id = *plan.rules.keys().next().unwrap();
        assert!(
            plan.change(Edit::DeleteGroup { id: group }, &targets, 0)
                .is_err()
        );
        let sent = plan.change(Edit::Run { id }, &targets, 0).unwrap();
        let [(pilot, job)] = sent.as_slice() else {
            panic!()
        };
        assert_eq!(pilot, "a");
        targets.get_mut("a").unwrap().online = false;
        let mut restored: Automation =
            serde_json::from_slice(&serde_json::to_vec(&plan).unwrap()).unwrap();
        assert!(restored.advance(&targets, 10, None).is_none());
        let success = outcome(job.clone(), ResultCode::Success);
        let mut ok = restored.completed("a", &success).unwrap();
        let rest = ok.advance(&targets, 11, None).unwrap();
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].0, "c");
        assert!(ok.completed("a", &success).is_none());
        let mut failed = restored
            .completed("a", &outcome(job.clone(), ResultCode::Error))
            .unwrap();
        assert!(failed.advance(&targets, 12, None).unwrap().is_empty());
        assert!(!failed.rules[&id].active());
        assert!(
            restored
                .advance(&targets, RECONNECT_GRACE, None)
                .unwrap()
                .is_empty()
        );
        let mut late = restored.completed("a", &success).unwrap();
        assert!(late.advance(&targets, RECONNECT_GRACE + 1, None).is_none());
        let batch = late.rules[&id].last.as_ref().unwrap();
        assert!(batch.targets["a"] == Status::Success && batch.targets["c"] == Status::Blocked);
    }

    #[test]
    fn overlapping_schedules_reserve_each_guest_once_and_expire_waiters() {
        let mut targets = Targets::from([guest("a"), guest("b")]);
        targets.get_mut("b").unwrap().online = false;
        let mut plan = Automation::default();
        for _ in 0..2 {
            let schedule = serde_json::from_value(json!({
                "days": [1,2,3,4,5,6,7], "time": "00:01", "minutes": 1, "zone": "UTC"
            }))
            .unwrap();
            let spec = Spec {
                schedule: Some(schedule),
                ..spec()
            };
            plan.change(Edit::Rule { id: None, spec }, &targets, 0)
                .unwrap();
        }
        assert!(plan.advance(&targets, 59, None).is_none());
        let mut first = plan.advance(&targets, 60, None).unwrap();
        assert_eq!(first.len(), 1);
        let (_, job) = first.pop().unwrap();
        targets.get_mut("a").unwrap().queued = Some(job.clone());
        assert!(plan.advance(&targets, 80, None).is_none());
        plan = plan
            .completed("a", &outcome(job, ResultCode::Success))
            .unwrap();
        targets.get_mut("a").unwrap().queued = None;
        let next = plan.advance(&targets, 90, None).unwrap();
        assert_eq!(next.len(), 1);
        targets.get_mut("b").unwrap().online = true;
        assert!(plan.advance(&targets, 120, None).unwrap().is_empty());
        for rule in plan.rules.values() {
            assert!(rule.last.as_ref().unwrap().targets["b"] == Status::Missed);
            assert_eq!(rule.next, Some(86460));
        }
    }
}
