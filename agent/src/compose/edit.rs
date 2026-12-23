use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt, fchown};
use std::path::{Path, PathBuf};
use std::range::Range;

use anyhow::{Context, Result, bail, ensure};
use rustix::fs::{CWD, RenameFlags, llistxattr_query, renameat_with};
use rustix::io::Errno;
use serde_json::Value;
use tempfile::TempDir;
use updater_link::ImageChange;

use super::docker::{DRIFT, Project};

const AMBIGUOUS: &str = "Version nicht eindeutig in Compose oder lokaler .env zugeordnet.";
const UNSAFE: &str =
    "Die Änderung betrifft weitere Einstellungen oder Dienste. Lokal aktualisieren.";
const WRITE: &str = "Datei nicht sicher ersetzbar. Projekt auf dem Gast prüfen.";

struct Edit<'a> {
    file: &'a Path,
    range: Range<usize>,
    value: &'a str,
    variable: Option<&'a str>,
}

// Only edit simple block scalars. Compose itself checks the merged model
// before any file is replaced; never serialize a normalized model back to YAML.
fn scalar(value: &str) -> Option<&str> {
    let value = value.trim_start();
    let (token, rest) = if let Some(quote @ ('"' | '\'')) = value.chars().next() {
        value[1..].split_once(quote)?
    } else {
        value.split_once(char::is_whitespace).unwrap_or((value, ""))
    };
    let rest = rest.trim_start();
    (!token.is_empty() && (rest.is_empty() || rest.starts_with('#'))).then_some(token)
}

fn image_lines<'a>(content: &'a str, service: &'a str) -> impl Iterator<Item = &'a str> {
    let mut services = false;
    let mut service_indent = None;
    let mut selected = false;
    let mut property_indent = None;
    content.lines().filter_map(move |line| {
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            return None;
        }
        let indent = line.len() - trimmed.len();
        if indent == 0 {
            services = trimmed.starts_with("services:");
            service_indent = None;
            selected = false;
        } else if services {
            if indent <= *service_indent.get_or_insert(indent) {
                selected = trimmed
                    .split_once(':')
                    .is_some_and(|(key, _)| key.trim().trim_matches(['\'', '"']) == service);
                property_indent = None;
            } else if selected && indent == *property_indent.get_or_insert(indent) {
                return scalar(trimmed.strip_prefix("image:")?);
            }
        }
        None
    })
}

fn variable(tag: &str) -> Option<(&str, &str)> {
    let expression = tag.strip_prefix('$')?;
    let (name, suffix) = if let Some(braced) = expression.strip_prefix('{') {
        let (key, suffix) = braced.split_once('}')?;
        (key.split_once(":-").map_or(key, |(k, _)| k), suffix)
    } else {
        (expression, "")
    };
    (!name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
        .then_some((name, suffix))
}

fn env_value<'a>(content: &'a str, variable: &str) -> Option<&'a str> {
    let mut entries = content.lines().filter_map(|line| {
        let line = line.trim_start();
        let (key, raw) = line
            .strip_prefix("export ")
            .unwrap_or(line)
            .split_once('=')?;
        (key.trim() == variable).then_some(raw)
    });
    let value = scalar(entries.next()?)?;
    entries.next().is_none().then_some(value)
}

fn locate<'a>(project: &'a Project<'_>, change: &'a ImageChange) -> Option<Edit<'a>> {
    let mut matches = project.files.iter().flat_map(|file| {
        let content = &project.content[file];
        image_lines(content, &change.service).map(move |line| (file, content, line))
    });
    let (file, content, image) = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    let (file, content, old, value, variable) = if image == change.from {
        (file, content, image, change.to.as_str(), None)
    } else {
        let (old_repo, old_tag) = change.from.rsplit_once(':')?;
        let (new_repo, new_tag) = change.to.rsplit_once(':')?;
        if old_repo != new_repo {
            return None;
        }
        let tag = image.strip_prefix(old_repo)?.strip_prefix(':')?;
        let (key, suffix) = variable(tag)?;
        let (file, content) = project.content.get_key_value(&project.dir.join(".env"))?;
        if project.env.is_some_and(|env| env != file) {
            return None;
        }
        let old = env_value(content, key)?;
        if old != old_tag.strip_suffix(suffix)? {
            return None;
        }
        (file, content, old, new_tag.strip_suffix(suffix)?, Some(key))
    };
    let range = content.substr_range(old)?;
    Some(Edit {
        file,
        range,
        value,
        variable,
    })
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Scope {
    Service(String),
    Variable(String),
}

// Replacing a file would silently discard its ACL or other extended attributes.
// Check the staged file too: it may have inherited a different default ACL.
fn plain_file(path: &Path) -> bool {
    matches!(llistxattr_query(path), Ok(0) | Err(Errno::NOTSUP))
}

pub(super) async fn describe(project: &Project<'_>, change: &mut ImageChange) -> Result<Scope> {
    if change.from == change.to {
        return Ok(Scope::Service(change.service.clone()));
    }
    let edit = locate(project, change).context(AMBIGUOUS)?;
    let path = edit.file.to_owned();
    ensure!(
        tokio::task::spawn_blocking(move || plain_file(&path))
            .await
            .context(WRITE)?,
        "Datei mit erweiterten Attributen oder ACL. Lokal aktualisieren."
    );
    if let Some(key) = edit.variable {
        let scope = Scope::Variable(key.to_owned());
        change.source = Some(format!(".env · {key}"));
        return Ok(scope);
    }
    let name = edit
        .file
        .file_name()
        .and_then(|s| s.to_str())
        .context(AMBIGUOUS)?;
    change.source = Some(name.to_owned());
    Ok(Scope::Service(change.service.clone()))
}

fn references(text: &str, key: &str) -> bool {
    let mut rest = text;
    while let Some((_, tail)) = rest.split_once('$') {
        if let Some(literal) = tail.strip_prefix('$') {
            rest = literal;
            continue;
        }
        let name = tail.strip_prefix('{').unwrap_or(tail);
        if name.strip_prefix(key).is_some_and(|after| {
            !after.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
        }) {
            return true;
        }
        rest = tail;
    }
    false
}

// Inspect the whole template, including inactive services. Sharing a key
// is safe only when every use is one of the proposed image substitutions.
pub(super) fn check_variable(
    project: &Project<'_>,
    template: &Value,
    key: &str,
    changes: &[ImageChange],
) -> Result<()> {
    let env = project.dir.join(".env");
    let mut other = template.clone();
    let services = other["services"].as_object_mut().context(AMBIGUOUS)?;
    for service in services.values() {
        for file in service["env_file"].as_array().into_iter().flatten() {
            let path = file["path"].as_str().or_else(|| file.as_str());
            ensure!(!path.is_some_and(|p| Path::new(p) == env), UNSAFE);
        }
    }
    let mut target = None;
    for change in changes {
        let edit = locate(project, change).context(AMBIGUOUS)?;
        ensure!(
            target.replace(edit.value).is_none_or(|v| v == edit.value),
            UNSAFE
        );
        let service = services.get_mut(&change.service).context(AMBIGUOUS)?;
        service.as_object_mut().context(AMBIGUOUS)?.remove("image");
    }
    ensure!(!references(&other.to_string(), key), UNSAFE);
    Ok(())
}

fn modified(project: &Project<'_>, changes: &[ImageChange]) -> Result<BTreeMap<PathBuf, String>> {
    let mut replacements = BTreeMap::<&Path, BTreeMap<usize, (usize, &str)>>::new();
    for change in changes.iter().filter(|c| c.from != c.to) {
        let edit = locate(project, change).context(AMBIGUOUS)?;
        let file = replacements.entry(edit.file).or_default();
        let value = (edit.range.end, edit.value);
        ensure!(
            file.insert(edit.range.start, value)
                .is_none_or(|old| old == value),
            UNSAFE
        );
    }
    let mut modified = BTreeMap::new();
    for (file, edits) in replacements {
        let mut content = project.content[file].clone();
        for (start, (end, replacement)) in edits.into_iter().rev() {
            content.replace_range(start..end, replacement);
        }
        modified.insert(file.to_owned(), content);
    }
    Ok(modified)
}

pub(super) struct Staged {
    path: PathBuf,
    dir: TempDir,
    previous: fs::Metadata,
    next: fs::Metadata,
}

fn unchanged(path: &Path, expected: &fs::Metadata) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| {
        m.dev() == expected.dev()
            && m.ino() == expected.ino()
            && m.mode() == expected.mode()
            && m.uid() == expected.uid()
            && m.gid() == expected.gid()
            && m.nlink() == 1
            && m.len() == expected.len()
            && m.modified().ok() == expected.modified().ok()
            && plain_file(path)
    })
}

impl Staged {
    fn swap(&self) -> bool {
        renameat_with(
            CWD,
            self.dir.path().join("swap"),
            CWD,
            &self.path,
            RenameFlags::EXCHANGE,
        )
        .is_ok()
    }
}

fn stage(files: BTreeMap<PathBuf, String>) -> Result<Vec<Staged>> {
    let mut staged = Vec::new();
    for (path, content) in files {
        let metadata = fs::symlink_metadata(&path)?;
        ensure!(
            metadata.is_file() && metadata.nlink() == 1 && plain_file(&path),
            WRITE
        );
        let dir = tempfile::Builder::new()
            .prefix(".updater-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in(path.parent().context(WRITE)?)?;
        let mut tmp = fs::File::create_new(dir.path().join("swap"))?;
        tmp.write_all(content.as_bytes())?;
        fchown(&tmp, Some(metadata.uid()), Some(metadata.gid()))?;
        tmp.set_permissions(metadata.permissions())?;
        ensure!(plain_file(&dir.path().join("swap")), WRITE);
        tmp.sync_all()?;
        staged.push(Staged {
            path,
            dir,
            previous: metadata,
            next: tmp.metadata()?,
        });
    }
    Ok(staged)
}

// Undo an incomplete file edit only before Compose starts. Never undo a
// deployment or overwrite somebody else's intervening edit.
fn discard(files: Vec<Staged>) -> Result<()> {
    let mut complete = true;
    for file in files {
        if !unchanged(&file.path, &file.next)
            || !file.swap()
            || !unchanged(&file.dir.path().join("swap"), &file.next)
        {
            let _ = file.dir.keep();
            complete = false;
        }
    }
    ensure!(
        complete,
        "Dateiänderung unvollständig. Gesicherte Dateien unter .updater-*/swap im Projekt prüfen."
    );
    Ok(())
}

fn commit(files: Vec<Staged>, originals: Vec<String>) -> Result<Vec<Staged>> {
    ensure!(files.len() == originals.len(), WRITE);
    for (file, original) in files.iter().zip(&originals) {
        ensure!(
            unchanged(&file.path, &file.previous)
                && fs::read_to_string(&file.path).context(WRITE)? == *original,
            DRIFT
        );
    }
    let mut written = Vec::new();
    for file in files {
        if !file.swap() {
            discard(written)?;
            bail!(WRITE);
        }
        written.push(file);
    }
    // Check the actual files we displaced, not just what we saw before
    // the exchange. A concurrent rename must not destroy the other edit.
    for (file, original) in written.iter().zip(originals) {
        let old = file.dir.path().join("swap");
        if !unchanged(&old, &file.previous) || !fs::read_to_string(old).is_ok_and(|s| s == original)
        {
            discard(written)?;
            bail!(DRIFT);
        }
        if fs::File::open(file.path.parent().context(WRITE)?)
            .and_then(|f| f.sync_all())
            .is_err()
        {
            discard(written)?;
            bail!(WRITE);
        }
    }
    Ok(written)
}

pub(super) async fn abort(files: Vec<Staged>) -> Result<()> {
    tokio::task::spawn_blocking(move || discard(files))
        .await
        .context(WRITE)?
}

pub(super) async fn apply(project: &Project<'_>, changes: &[ImageChange]) -> Result<Vec<Staged>> {
    let files = modified(project, changes)?;
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let mut expected = project.model.clone();
    for change in changes {
        expected["services"][&change.service]["image"] = change.to.as_str().into();
    }
    let staged = tokio::task::spawn_blocking(move || stage(files))
        .await
        .context(WRITE)?
        .context(WRITE)?;
    let paths = staged
        .iter()
        .map(|file| (file.path.clone(), file.dir.path().join("swap")))
        .collect();
    ensure!(project.config(&paths).await? == expected, UNSAFE);
    let originals = staged
        .iter()
        .map(|f| project.content[&f.path].clone())
        .collect();
    let written = tokio::task::spawn_blocking(move || commit(staged, originals))
        .await
        .context(WRITE)??;
    // An env_file can read the original .env independently of --env-file.
    // Check the final paths too, while the original files are still available.
    let actual = project.config(&BTreeMap::new()).await;
    if actual.as_ref().ok() != Some(&expected) {
        abort(written).await?;
        actual?;
        bail!(UNSAFE);
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_version_requires_every_consumer_and_changes_only_the_tag() -> Result<()> {
        let dir = Path::new("/opt/portal");
        let env = dir.join(".env");
        let files = [dir.join("compose.yaml")];
        let project = Project {
            name: "portal",
            services: &BTreeMap::new(),
            dir,
            files: &files,
            env: None,
            model: Value::Null,
            hashes: BTreeMap::new(),
            content: BTreeMap::from([
                (env.clone(), "VER='1.0' # pin\r\nOTHER=1.0\r\n".into()),
                (files[0].clone(), "services:\n  web:\n    image: app:${VER:-1.0}\n  jobs:\n    image: app:${VER:-1.0}\n".into()),
            ]),
            basis: String::new(),
        };
        let changes = ["web", "jobs"].map(|service| ImageChange {
            project: "portal".into(),
            service: service.into(),
            from: "app:1.0".into(),
            to: "app:1.1".into(),
            previous: String::new(),
            digest: String::new(),
            source: None,
        });
        let mut template = serde_json::json!({"services": {
            "web": {"image": "app:${VER:-1.0}", "environment": {"OTHER": "$VERSION"}},
            "jobs": {"image": "app:${VER:-1.0}"}
        }});
        assert!(check_variable(&project, &template, "VER", &changes[..1]).is_err());
        check_variable(&project, &template, "VER", &changes)?;
        assert_eq!(
            modified(&project, &changes)?,
            BTreeMap::from([(env.clone(), "VER='1.1' # pin\r\nOTHER=1.0\r\n".into())])
        );
        template["services"]["web"]["environment"]["OTHER"] = "$VER".into();
        assert!(check_variable(&project, &template, "VER", &changes).is_err());
        template["services"]["web"]["environment"] = Value::Null;
        template["services"]["jobs"]["env_file"] = serde_json::json!([{"path": env}]);
        assert!(check_variable(&project, &template, "VER", &changes).is_err());
        Ok(())
    }

    #[test]
    fn incomplete_multi_file_edit_restores_the_originals() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let env = dir.path().join(".env");
        let yaml = dir.path().join("compose.yaml");
        fs::write(&env, "TAG=1.0\r\n")?;
        fs::set_permissions(&env, fs::Permissions::from_mode(0o600))?;
        fs::write(&yaml, "image: app:1.0")?;
        let files = stage(BTreeMap::from([
            (env.clone(), "TAG=1.1\r\n".into()),
            (yaml.clone(), "image: app:1.1".into()),
        ]))?;
        // Force a failure after the first rename.
        fs::remove_file(files[1].dir.path().join("swap"))?;
        assert!(commit(files, vec!["TAG=1.0\r\n".into(), "image: app:1.0".into()]).is_err());
        assert_eq!(fs::read_to_string(&env)?, "TAG=1.0\r\n");
        assert_eq!(fs::metadata(env)?.mode() & 0o777, 0o600);
        assert_eq!(fs::read_to_string(yaml)?, "image: app:1.0");
        assert_eq!(fs::read_dir(dir.path())?.count(), 2);
        Ok(())
    }

    #[test]
    fn concurrent_edits_are_not_overwritten() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("compose.yaml");
        fs::write(&path, "image: app:1.0")?;
        let files = stage(BTreeMap::from([(path.clone(), "image: app:1.1".into())]))?;
        fs::write(&path, "image: app:2.0")?;
        assert!(commit(files, vec!["image: app:1.0".into()]).is_err());
        assert_eq!(fs::read_to_string(&path)?, "image: app:2.0");
        assert_eq!(fs::metadata(path)?.nlink(), 1);
        Ok(())
    }

    #[test]
    fn never_replaces_files_with_extended_attributes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(".env");
        fs::write(&path, "TAG=1.0")?;
        match rustix::fs::setxattr(&path, "user.note", b"keep", rustix::fs::XattrFlags::CREATE) {
            Err(Errno::NOTSUP) => return Ok(()),
            result => result?,
        }
        assert!(stage(BTreeMap::from([(path.clone(), "TAG=1.1".into())])).is_err());
        assert_eq!(fs::read_to_string(path)?, "TAG=1.0");
        Ok(())
    }

    #[test]
    fn limits_changes_to_unambiguous_scalars() {
        let yaml = "services:\n  web:\n    image: 'app:1.0' # pin\n    environment:\n      image: ignored\n  db:\n    image: app:1.0\n";
        assert_eq!(image_lines(yaml, "web").collect::<Vec<_>>(), ["app:1.0"]);
        assert_eq!(
            env_value("export VER = \"1.1\" # keep\r\n", "VER"),
            Some("1.1")
        );
        assert_eq!(env_value("VER=1\nVER=1", "VER"), None);
        assert_eq!(env_value("VER=1 2", "VER"), None);
        assert_eq!(variable("${VER:-1.2}-alpine"), Some(("VER", "-alpine")));
        assert_eq!(variable("$VER"), Some(("VER", "")));
        assert_eq!(variable("$(cmd)"), None);
    }
}
