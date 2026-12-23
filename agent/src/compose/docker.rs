use std::collections::BTreeMap;
use std::env::consts::ARCH;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::process::{Child, Command};
use tokio::time::timeout;
use updater_link::{ComposeService, ImageChange, Stack, checksum};

const ENGINE: &str = "Docker nicht erreichbar. Auf dem Gast als root „docker ps“ prüfen.";
const INVALID: &str = "Docker-Daten unvollständig. Projekt lokal prüfen.";
const CONFIG: &str =
    "Compose-Konfiguration nicht lesbar. Auf dem Gast „docker compose config“ prüfen.";
const CONTEXT: &str = "Compose-Dateien oder Projektpfad fehlen oder sind widersprüchlich.";
pub(super) const DRIFT: &str = "Projekt seit der Prüfung verändert. Docker erneut prüfen.";

// The registry resolver and Docker pull both use the guest's native platform.
fn native_platform(platform: &str) -> bool {
    matches!(
        (ARCH, platform),
        ("x86_64", "linux/amd64") | ("aarch64", "linux/arm64" | "linux/arm64/v8")
    )
}

fn docker() -> Command {
    let mut command = Command::new("docker");
    command
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .env("HOME", "/root")
        .env("LC_ALL", "C")
        .env("COMPOSE_REMOVE_ORPHANS", "0")
        .args(["--host", "unix:///var/run/docker.sock"])
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    command
}

// Inspect/config output may contain credentials. Never forward raw output,
// command arguments, or parser errors over the agent connection.
async fn query(command: &mut Command, reason: &'static str) -> Result<String> {
    let output = timeout(Duration::from_secs(30), command.kill_on_drop(true).output())
        .await
        .context(reason)?
        .context(reason)?;
    ensure!(output.status.success(), reason);
    String::from_utf8(output.stdout).context(reason)
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Inspect {
    id: String,
    image: String,
    image_manifest_descriptor: Option<Descriptor>,
    config: Config,
    state: Status,
}

#[derive(Deserialize)]
struct Descriptor {
    digest: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Config {
    image: String,
    labels: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Status {
    #[serde(rename = "Status")]
    status: String,
}

#[derive(Serialize)]
pub(super) struct Container {
    pub id: String,
    pub image: String,
    pub image_id: String,
    pub digest: String,
    pub status: String,
    hash: String,
    dir: PathBuf,
    files: Vec<PathBuf>,
    env: Option<PathBuf>,
}

pub(super) type Services = BTreeMap<String, Vec<Container>>;

pub(super) async fn inventory(project: Option<&str>) -> Result<BTreeMap<String, Services>> {
    let filter = "label=com.docker.compose.project";
    let filter = project.map_or_else(|| filter.to_owned(), |p| format!("{filter}={p}"));
    let ids = query(
        docker().args(["ps", "--all", "--quiet", "--no-trunc", "--filter", &filter]),
        ENGINE,
    )
    .await?;
    let ids: Vec<_> = ids.lines().collect();
    ensure!(
        ids.len() <= 512,
        "Mehr als 512 Compose-Container. Bestand lokal prüfen."
    );
    let mut projects = BTreeMap::<String, Services>::new();
    for batch in ids.chunks(32) {
        let output = query(
            docker()
                .args(["inspect", "--type", "container"])
                .args(batch),
            ENGINE,
        )
        .await?;
        let containers: Vec<Inspect> = serde_json::from_str(&output).context(INVALID)?;
        for item in containers {
            let label = |key: &str| {
                item.config
                    .labels
                    .get(&format!("com.docker.compose.{key}"))
                    .map_or("", String::as_str)
            };
            if label("oneoff").eq_ignore_ascii_case("true") {
                continue;
            }
            let name = label("project");
            let service = label("service");
            if name.is_empty() || service.is_empty() {
                continue;
            }
            let env = label("project.environment_file");
            projects
                .entry(name.to_owned())
                .or_default()
                .entry(service.to_owned())
                .or_default()
                .push(Container {
                    id: item.id,
                    image: item.config.image,
                    digest: item
                        .image_manifest_descriptor
                        .map(|d| d.digest)
                        .unwrap_or_else(|| item.image.clone()),
                    image_id: item.image,
                    status: item.state.status,
                    hash: label("config-hash").into(),
                    dir: label("project.working_dir").into(),
                    files: label("project.config_files")
                        .split(',')
                        .map(PathBuf::from)
                        .collect(),
                    env: (!env.is_empty()).then(|| PathBuf::from(env)),
                });
        }
    }
    for group in projects.values_mut().flat_map(|p| p.values_mut()) {
        group.sort_by(|a, b| a.id.cmp(&b.id));
    }
    if project.is_none() {
        query(
            docker().args(["compose", "version"]),
            "Docker Compose fehlt. Auf dem Gast das Compose-Plugin installieren.",
        )
        .await?;
    }
    Ok(projects)
}

pub(crate) async fn start(project: &str, service: Option<&str>) -> Result<String> {
    let before = inventory(Some(project)).await?;
    let services = before.get(project).context(DRIFT)?;
    let ids: Vec<_> = services
        .iter()
        .filter(|(name, _)| service.is_none_or(|s| s == name.as_str()))
        .flat_map(|(_, group)| group)
        .filter(|c| matches!(c.status.as_str(), "created" | "exited"))
        .map(|c| &c.id)
        .collect();
    ensure!(!ids.is_empty(), "Keine gestoppten Container gefunden.");
    // Start precisely the stopped replicas, without waking dependencies or
    // replacing any container from a possibly changed compose.yaml.
    let reason = "Containerstart fehlgeschlagen. Docker-Protokoll prüfen.";
    let status = docker()
        .args(["container", "start"])
        .args(&ids)
        .stdout(Stdio::null())
        .status()
        .await
        .context(reason)?;
    ensure!(status.success(), reason);
    let after = inventory(Some(project)).await?;
    let running = after.get(project).context(DRIFT)?;
    ensure!(
        ids.iter().all(|id| running
            .values()
            .flatten()
            .any(|c| &c.id == *id && c.status == "running")),
        "Nicht alle gestarteten Container laufen. Docker-Protokoll prüfen."
    );
    Ok(format!("{project} · {} Container gestartet.", ids.len()))
}

pub(crate) async fn deploy(stack: &Stack) -> Result<String> {
    use tokio::fs;

    ensure!(stack.valid(), "Stack-Name oder Compose-Datei ungültig.");
    let project = &stack.project;
    let root = Path::new(crate::DIR).join("stacks");
    let dir = root.join(project);
    let config = dir.join("compose.yaml");
    let env = dir.join(".env");
    let pending = dir.join(".updater-pending");
    let reason = "Stack-Dateien nicht gespeichert.";
    let taken = "Projektname bereits vergeben.";
    let retry = pending.is_file();
    if retry {
        let same = "Unvollständiger Stack. Zum Fortsetzen dieselben Dateien verwenden.";
        ensure!(
            fs::read_to_string(&config).await.context(same)? == stack.compose,
            same
        );
        ensure!(
            if stack.env.is_empty() {
                !env.try_exists().context(same)?
            } else {
                fs::read_to_string(&env).await.context(same)? == stack.env
            },
            same
        );
    } else {
        ensure!(!inventory(None).await?.contains_key(project), taken);
    }
    fs::create_dir_all(&root).await.context(reason)?;
    if !retry {
        fs::create_dir(&dir)
            .await
            .context("Stack-Verzeichnis bereits vorhanden oder nicht verfügbar.")?;
    }

    let command = || {
        let mut cmd = docker();
        cmd.current_dir(&dir).args([
            "compose",
            "--project-name",
            project,
            "--file",
            "compose.yaml",
        ]);
        cmd
    };
    let prepare = async {
        if !retry {
            fs::write(&config, &stack.compose).await.context(reason)?;
            if !stack.env.is_empty() {
                fs::write(&env, &stack.env).await.context(reason)?;
            }
        }
        let services = query(
            command().args(["config", "--services"]),
            "Compose-Datei ungültig. YAML, Variablen und Dienstnamen prüfen.",
        )
        .await?;
        ensure!(
            !services.trim().is_empty(),
            "Keine aktiven Dienste in der Compose-Datei."
        );
        if let Some(existing) = inventory(Some(project)).await?.get(project) {
            ensure!(
                retry
                    && existing
                        .values()
                        .flatten()
                        .all(|c| { c.dir == dir && c.files == std::slice::from_ref(&config) }),
                taken
            );
        }
        if !retry {
            fs::write(&pending, []).await.context(reason)?;
        }
        Ok::<_, anyhow::Error>(services)
    }
    .await;
    let expected = match prepare {
        Ok(services) => services,
        Err(error) if !retry => {
            // Only remove files we just created, never an existing stack.
            let _ = fs::remove_file(config).await;
            let _ = fs::remove_file(env).await;
            let _ = fs::remove_dir(dir).await;
            return Err(error);
        }
        Err(error) => return Err(error),
    };
    let failed = format!(
        "Stack unvollständig. Mit denselben Dateien erneut starten: {}",
        dir.display()
    );
    let status = command()
        .args(["up", "--detach", "--no-build", "--no-recreate"])
        .stdout(Stdio::null())
        .status()
        .await
        .context(failed.clone())?;
    ensure!(status.success(), "{failed}");
    let result = inventory(Some(project)).await?;
    let services = result.get(project).context(failed.clone())?;
    ensure!(
        expected
            .lines()
            .all(|s| services.get(s).is_some_and(|group| {
                !group.is_empty() && group.iter().all(|c| c.status == "running")
            })),
        "{failed}"
    );
    fs::remove_file(pending).await.context(reason)?;
    Ok(format!(
        "Stack {project} gestartet · {} Dienste.",
        services.len()
    ))
}

pub(super) enum Phase {
    Create,
    Start,
}

pub(super) struct Project<'a> {
    pub name: &'a str,
    pub services: &'a Services,
    pub files: &'a [PathBuf],
    pub dir: &'a Path,
    pub env: Option<&'a Path>,
    pub model: Value,
    pub hashes: BTreeMap<String, String>,
    pub content: BTreeMap<PathBuf, String>,
    pub basis: String,
}

impl<'a> Project<'a> {
    pub async fn load(name: &'a str, services: &'a Services) -> Result<Self> {
        let mut containers = services.values().flatten();
        let first = containers.next().context(CONTEXT)?;
        ensure!(
            first.dir.is_absolute()
                && first.files.iter().all(|p| p.is_absolute())
                && first.env.as_ref().is_none_or(|p| p.is_absolute())
                && containers
                    .all(|c| c.dir == first.dir && c.files == first.files && c.env == first.env),
            CONTEXT
        );
        let mut project = Self {
            name,
            services,
            dir: &first.dir,
            files: &first.files,
            env: first.env.as_deref(),
            content: BTreeMap::new(),
            model: Value::Null,
            hashes: BTreeMap::new(),
            basis: String::new(),
        };
        let env = project
            .env
            .map(Path::to_owned)
            .unwrap_or_else(|| project.dir.join(".env"));
        for path in project.files.iter().chain(std::iter::once(&env)) {
            if path == &env
                && project.env.is_none()
                && !tokio::fs::try_exists(path).await.context(CONTEXT)?
            {
                continue;
            }
            let metadata = tokio::fs::symlink_metadata(path).await.context(CONTEXT)?;
            ensure!(
                metadata.is_file() && metadata.len() <= 2 * 1024 * 1024,
                "Nur lokale, reguläre Compose- und Env-Dateien bis 2 MiB werden unterstützt."
            );
            project.content.insert(
                path.clone(),
                tokio::fs::read_to_string(path).await.context(CONTEXT)?,
            );
        }
        project.model = project.config(&BTreeMap::new()).await?;
        let hashes = query(
            project
                .command(&BTreeMap::new())
                .args(["config", "--hash=*"]),
            CONFIG,
        )
        .await?;
        for line in hashes.lines() {
            let (service, hash) = line.split_once(' ').context(CONFIG)?;
            project.hashes.insert(service.into(), hash.trim().into());
        }
        project.basis = checksum(
            &serde_json::to_vec(&(
                name,
                services,
                &project.content,
                &project.model,
                &project.hashes,
            ))
            .context(CONFIG)?,
        );
        Ok(project)
    }

    fn command(&self, replace: &BTreeMap<PathBuf, PathBuf>) -> Command {
        let mut command = docker();
        command
            .current_dir(self.dir)
            .args([
                "compose",
                "--project-name",
                self.name,
                "--project-directory",
            ])
            .arg(self.dir)
            .args(["--profile", "*"]);
        for file in self.files {
            command.arg("--file").arg(replace.get(file).unwrap_or(file));
        }
        let default_env = self.dir.join(".env");
        if let Some(env) = self.env.or_else(|| {
            replace
                .contains_key(&default_env)
                .then_some(default_env.as_path())
        }) {
            command
                .arg("--env-file")
                .arg(replace.get(env).map_or(env, PathBuf::as_path));
        }
        command
    }

    pub async fn config(&self, replace: &BTreeMap<PathBuf, PathBuf>) -> Result<Value> {
        let output = query(
            self.command(replace).args(["config", "--format", "json"]),
            CONFIG,
        )
        .await?;
        serde_json::from_str(&output).context(CONFIG)
    }

    // Keep references and env_file paths visible when checking whether a
    // version variable also has another consumer. No files are staged on scan.
    pub async fn template(&self) -> Result<Value> {
        // Debian's Compose 2.26 retains env_file with --no-interpolate
        // but predates the separate --no-env-resolution switch.
        let flags = query(docker().args(["compose", "config", "--help"]), CONFIG).await?;
        let mut command = self.command(&BTreeMap::new());
        command.args(["config", "--no-interpolate", "--format", "json"]);
        if flags.contains("--no-env-resolution") {
            command.arg("--no-env-resolution");
        }
        let output = query(
            &mut command,
            "Variablen nicht prüfbar. Compose-Plugin und Projekt auf dem Gast prüfen.",
        )
        .await?;
        serde_json::from_str(&output).context(CONFIG)
    }

    pub fn check(&self, service: &ComposeService) -> Result<()> {
        let name = &service.name;
        let model = &self.model["services"][name];
        ensure!(!name.starts_with('-') && !model.is_null(), CONFIG);
        ensure!(
            service.running == service.replicas,
            "Nicht alle Container laufen. Kein automatischer Start."
        );
        ensure!(
            model.get("build").is_none(),
            "Lokaler Build. Auf dem Gast aktualisieren."
        );
        ensure!(
            model["platform"].as_str().is_none_or(native_platform),
            "Abweichende Image-Plattform. Auf dem Gast aktualisieren."
        );
        ensure!(
            model["pull_policy"] != "never",
            "Image-Download deaktiviert."
        );
        ensure!(
            model["image"] == service.image
                && self.services[name].iter().all(|c| {
                    c.image == service.image
                        && c.digest == service.digest
                        && self.hashes.get(name) == Some(&c.hash)
                }),
            "Container und lokale Konfiguration weichen ab. Auf dem Gast prüfen."
        );
        Ok(())
    }

    pub fn up(&self, changes: &[ImageChange], phase: Phase) -> Result<Child> {
        let mut command = self.command(&BTreeMap::new());
        command.args(["up", "--no-deps", "--no-build", "--pull", "never"]);
        command.args(match phase {
            Phase::Create => ["--no-start", "--force-recreate"],
            Phase::Start => ["--detach", "--no-recreate"],
        });
        for change in changes {
            command.arg("--scale").arg(format!(
                "{}={}",
                change.service,
                self.services[&change.service].len()
            ));
        }
        command
            .args(changes.iter().map(|c| &c.service))
            .stdout(Stdio::null())
            .spawn()
            .context(ENGINE)
    }
}

pub(super) async fn pull(image: &str) -> Result<String> {
    let reason = "Image nicht geladen. Auf dem Gast „docker pull“ prüfen.";
    let status = docker()
        .args(["image", "pull", "--quiet", image])
        .stdout(Stdio::null())
        .status()
        .await
        .context(reason)?;
    ensure!(status.success(), reason);
    image_id(image).await
}

pub(super) async fn image_id(image: &str) -> Result<String> {
    let output = query(
        docker().args([
            "image",
            "inspect",
            "--format",
            "{{.Id}} {{.Os}}/{{.Architecture}}",
            image,
        ]),
        "Geladenes Image fehlt. Auf dem Gast prüfen.",
    )
    .await?;
    let (id, platform) = output.trim().split_once(' ').context(INVALID)?;
    ensure!(
        native_platform(platform),
        "Geladenes Image passt nicht zur Plattform des Gasts."
    );
    Ok(id.to_owned())
}
