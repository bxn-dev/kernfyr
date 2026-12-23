mod docker;
mod edit;
mod registry;

use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use tokio::process::Child;
use updater_link::{
    ComposePlan, ComposeProject, ComposeService, ComposeUpdate, ImageChange, Selection, now,
};
use uuid::Uuid;

use docker::{DRIFT, Phase, Project, Services};
pub(crate) use docker::{deploy, start};
use edit::Scope;
use registry::Registry;

const MOVED: &str = "Image seit der Freigabe verändert. Docker erneut prüfen.";
const DEPLOY: &str =
    "Compose-Update abgebrochen. Dateien und Container auf dem Gast prüfen. Kein Rollback.";
const VERIFY: &str =
    "Neue Container laufen nicht wie erwartet. Projekt auf dem Gast prüfen. Kein Rollback.";

pub(super) fn installed() -> bool {
    std::path::Path::new("/usr/bin/docker").exists()
        || std::path::Path::new("/var/run/docker.sock").exists()
}

pub(super) fn summary(plan: &ComposePlan) -> String {
    let services = plan.projects.iter().flat_map(|p| &p.services);
    let notes = services.clone().filter(|s| s.note.is_some()).count();
    format!(
        "Projekte: {} · Dienste: {} · Hinweise: {notes}.",
        plan.projects.len(),
        services.count()
    )
}

// A local inventory needs neither registry requests nor reading project files.
pub(super) async fn scan(
    scope: Option<&Selection>,
    mut step: impl FnMut(&str) -> Result<()>,
) -> Result<ComposePlan> {
    let inventory = docker::inventory(None).await?;
    let mut registry = Registry::new(
        inventory
            .values()
            .flat_map(|s| s.values().flatten())
            .map(|c| c.image.as_str()),
    )?;
    let mut projects = Vec::new();
    for (name, services) in &inventory {
        let selected = scope.filter(|s| services.keys().any(|service| s.service(name, service)));
        if selected.is_some() {
            step(&format!("Images prüfen · {name}"))?;
        }
        projects.push(inspect(name, services, &mut registry, selected).await);
    }
    let plan = ComposePlan {
        checked: now(),
        projects,
    };
    ensure!(
        serde_json::to_vec(&plan)?.len() <= 512 * 1024,
        "Docker-Bestand zu groß für den Agenten."
    );
    Ok(plan)
}

async fn inspect(
    name: &str,
    containers: &Services,
    registry: &mut Registry,
    scope: Option<&Selection>,
) -> ComposeProject {
    let mut services = Vec::new();
    let mut groups = BTreeMap::<(bool, Scope), Vec<ImageChange>>::new();
    let project = match scope {
        Some(_) => Project::load(name, containers).await,
        None => Err(anyhow::anyhow!("Nicht geprüft.")),
    };
    for (unit, group) in containers {
        let Some(first) = group.first() else { continue };
        let mut service = ComposeService {
            name: unit.clone(),
            image: first.image.clone(),
            running: group.iter().filter(|c| c.status == "running").count(),
            replicas: group.len(),
            digest: first.digest.clone(),
            note: None,
            skipped: scope.is_none_or(|s| !s.service(name, unit)),
        };
        if service.skipped {
            services.push(service);
            continue;
        }
        if let Ok(project) = &project {
            let result = async {
                project.check(&service)?;
                let tags = registry.candidates(&service.image).await?;
                for (major, tag) in [(false, Some(tags.regular)), (true, tags.major)] {
                    if let Some(tag) = tag
                        && let Some(mut change) = proposal(project, &service, registry, tag).await?
                    {
                        let scope = edit::describe(project, &mut change).await?;
                        groups.entry((major, scope)).or_default().push(change);
                    }
                }
                Ok::<_, anyhow::Error>(())
            }
            .await;
            service.note = result.err().map(|e| e.to_string());
        } else if let Err(error) = &project {
            service.note = Some(error.to_string());
        }
        services.push(service);
    }
    if let Ok(project) = &project
        && groups
            .keys()
            .any(|(_, scope)| matches!(scope, Scope::Variable(_)))
    {
        let template = project.template().await;
        groups.retain(|(_, scope), changes| {
            let Scope::Variable(key) = scope else {
                return true;
            };
            let check = match &template {
                Ok(model) => {
                    edit::check_variable(project, model, key, changes).map_err(|e| e.to_string())
                }
                Err(e) => Err(e.to_string()),
            };
            if let Err(note) = check {
                for service in &mut services {
                    if changes.iter().any(|c| c.service == service.name) {
                        service.note = Some(note.clone());
                    }
                }
                return false;
            }
            true
        });
    }

    // Regular changes share one project approval. Major versions require
    // separate approval per service or shared .env variable.
    let mut regular = Vec::new();
    let mut updates = Vec::new();
    for ((major, _), changes) in groups {
        if major {
            updates.push(ComposeUpdate {
                id: Uuid::new_v4(),
                major,
                changes,
            });
        } else {
            regular.extend(changes);
        }
    }
    if !regular.is_empty() {
        updates.insert(
            0,
            ComposeUpdate {
                id: Uuid::new_v4(),
                major: false,
                changes: regular,
            },
        );
    }
    ComposeProject {
        name: name.into(),
        basis: project.map_or_else(|_| String::new(), |p| p.basis),
        services,
        updates,
    }
}

// Pick exactly one destination per service. Regular changes are grouped
// per project; a major proposal can cover a shared variable and must stay
// indivisible. A scoped scan already rejected edits affecting other services.
pub(super) fn automatic(project: &ComposeProject, allow_major: bool) -> Option<ComposeUpdate> {
    let mut changes = BTreeMap::new();
    for update in project.updates.iter().filter(|u| !u.major || allow_major) {
        for change in &update.changes {
            if update.major || !changes.contains_key(&change.service) {
                changes.insert(&change.service, change);
            }
        }
    }
    (!changes.is_empty()).then(|| ComposeUpdate {
        id: Uuid::new_v4(),
        major: allow_major && project.updates.iter().any(|u| u.major),
        changes: changes.into_values().cloned().collect(),
    })
}

async fn proposal(
    project: &Project<'_>,
    service: &ComposeService,
    registry: &mut Registry,
    to: String,
) -> Result<Option<ImageChange>> {
    let manifest = registry.manifest(&to).await?;
    if service.image == to && manifest.matches(&service.digest) {
        return Ok(None);
    }
    Ok(Some(ImageChange {
        project: project.name.into(),
        service: service.name.clone(),
        from: service.image.clone(),
        to,
        previous: service.digest.clone(),
        digest: manifest.platform.clone(),
        source: None,
    }))
}

pub(super) async fn apply(
    approved: &ComposeProject,
    update: &ComposeUpdate,
    mut step: impl FnMut(&str) -> Result<()>,
) -> Result<()> {
    let inventory = docker::inventory(Some(&approved.name)).await?;
    let services = inventory.get(&approved.name).context(DRIFT)?;
    let project = Project::load(&approved.name, services).await?;
    ensure!(project.basis == approved.basis, DRIFT);

    let changes = &update.changes;
    let mut registry = Registry::new(changes.iter().map(|c| c.to.as_str()))?;
    let mut pulled = BTreeMap::new();
    for change in changes {
        step(&format!("Image laden · {}", change.service))?;
        let manifest = registry.manifest(&change.to).await?;
        ensure!(manifest.platform == change.digest, MOVED);
        if !pulled.contains_key(change.to.as_str()) {
            let id = docker::pull(&change.to).await?;
            ensure!(manifest.matches(&id), MOVED);
            pulled.insert(change.to.as_str(), id);
        }
    }

    // Pulling may take minutes. Re-read all inputs and replicas before
    // changing files or starting containers, not just before the download.
    let inventory = docker::inventory(Some(&approved.name)).await?;
    let before = inventory.get(&approved.name).context(DRIFT)?;
    let project = Project::load(&approved.name, before).await?;
    ensure!(project.basis == approved.basis, DRIFT);
    for (image, id) in &pulled {
        ensure!(docker::image_id(image).await? == *id, MOVED);
    }
    step("Konfiguration prüfen und Container neu erstellen")?;
    let files = edit::apply(&project, changes).await?;
    let create = match project.up(changes, Phase::Create) {
        Ok(child) => child,
        Err(error) => {
            edit::abort(files).await?;
            return Err(error);
        }
    };
    // Once Compose starts it can stop or replace containers. From this
    // point onward leave the deployed files in place, even on failure.
    drop(files);
    wait(create).await?;

    // Inspect the created containers, not just the tag. A local retag
    // during creation must not start an unapproved image. `compose start`
    // would also wake stopped dependencies; keep --no-deps in both phases.
    let created = verify(&project, changes, &pulled, "created")
        .await
        .context(DEPLOY)?;
    wait(project.up(changes, Phase::Start).context(DEPLOY)?).await?;
    let running = verify(&project, changes, &pulled, "running")
        .await
        .context(VERIFY)?;
    ensure!(created == running, VERIFY);
    Ok(())
}

async fn wait(mut child: Child) -> Result<()> {
    ensure!(child.wait().await.context(DEPLOY)?.success(), DEPLOY);
    Ok(())
}

async fn verify(
    project: &Project<'_>,
    changes: &[ImageChange],
    pulled: &BTreeMap<&str, String>,
    status: &str,
) -> Result<Vec<String>> {
    let mut inventory = docker::inventory(Some(project.name)).await?;
    let after = inventory.get_mut(project.name).context(VERIFY)?;
    let mut ids = Vec::new();
    for change in changes {
        let containers = after.remove(&change.service).context(VERIFY)?;
        ensure!(
            containers.len() == project.services[&change.service].len()
                && containers.iter().all(|c| {
                    c.status == status
                        && c.image_id == pulled[change.to.as_str()]
                        && c.image == change.to
                }),
            VERIFY
        );
        ids.extend(containers.into_iter().map(|c| c.id));
    }
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(service: &str, to: &str) -> ImageChange {
        ImageChange {
            project: "web".into(),
            service: service.into(),
            from: "image:1.0".into(),
            to: to.into(),
            previous: String::new(),
            digest: String::new(),
            source: None,
        }
    }

    #[test]
    fn automatic_picks_one_tag_per_service_and_keeps_shared_major_changes_together() {
        let mut project = ComposeProject {
            name: "web".into(),
            basis: String::new(),
            services: Vec::new(),
            updates: vec![
                ComposeUpdate {
                    id: Uuid::new_v4(),
                    major: true,
                    changes: vec![change("api", "image:2.0"), change("worker", "image:2.0")],
                },
                ComposeUpdate {
                    id: Uuid::new_v4(),
                    major: false,
                    changes: vec![change("api", "image:1.1"), change("cache", "image:1.2")],
                },
            ],
        };
        let minor = automatic(&project, false).unwrap();
        assert!(!minor.major);
        assert_eq!(minor.changes, project.updates[1].changes);
        let major = automatic(&project, true).unwrap();
        assert!(major.major);
        assert_eq!(
            major.changes,
            [
                change("api", "image:2.0"),
                change("cache", "image:1.2"),
                change("worker", "image:2.0"),
            ]
        );
        project.updates.pop();
        assert!(automatic(&project, false).is_none());
    }
}
