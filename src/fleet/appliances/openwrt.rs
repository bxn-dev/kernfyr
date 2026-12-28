use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::time::{sleep, timeout};
use updater_link::checksum;
use uuid::Uuid;

use super::{
    Access, Component, Failure, Inventory, Result, Status, configuration,
    jobs::Worker,
    monitors::{router_version, ssh},
    text,
};

// `show` includes every option: even one hook or package override adds a line.
// owut reads the named owut section but the *first* server section.
const STOCK: &str = r#"test "$(uci -q show attendedsysupgrade.owut)" = 'attendedsysupgrade.owut=owut' && test "$(uci -q get 'attendedsysupgrade.@server[0].url')" = 'https://sysupgrade.openwrt.org'"#;
const BOOT: &str = "cat /proc/sys/kernel/random/boot_id";

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
pub(super) struct Image {
    target: String,
    profile: String,
    filesystem: String,
    revision: String,
    packages: String,
}

async fn command(access: &Access, cmd: &str) -> Result<String> {
    let (code, output) = ssh(access, cmd).await?;
    if code != 0 {
        return Err(Failure::Failed);
    }
    Ok(output)
}

fn patch(version: &str) -> Option<u32> {
    let n: u32 = version.strip_prefix("25.12.")?.parse().ok()?;
    (format!("25.12.{n}") == version).then_some(n)
}

fn revision(value: &str) -> bool {
    let Some((number, hash)) = value.strip_prefix('r').and_then(|v| v.split_once('-')) else {
        return false;
    };
    (1..=10).contains(&number.len())
        && number.bytes().all(|c| c.is_ascii_digit())
        && (7..=40).contains(&hash.len())
        && hash.bytes().all(|c| c.is_ascii_hexdigit())
}

fn field<'a>(output: &'a str, name: &str) -> Result<&'a str> {
    let mut entries = output.lines().filter_map(|line| line.strip_prefix(name));
    let value = entries.next().ok_or(Failure::Invalid)?.trim();
    if entries.next().is_some() || value.is_empty() {
        return Err(Failure::Invalid);
    }
    Ok(value)
}

fn check<'a>(item: &mut Component, output: &'a str, board: &Value) -> Result<Option<&'a str>> {
    if output.contains("WARNING:")
        || output.contains("ERROR:")
        || output.to_ascii_lowercase().contains("downgrade")
    {
        return Err(Failure::Failed);
    }
    let release = |key| {
        let mut fields = field(output, key)?.split_whitespace();
        let version = router_version(fields.next().ok_or(Failure::Invalid)?)?;
        let code = fields.next().ok_or(Failure::Invalid)?;
        if !code.starts_with('r') || fields.next() != Some("(kernel") {
            return Err(Failure::Invalid);
        }
        Ok((version, code))
    };
    let (from, old) = release("Version-from ")?;
    let (next, new) = release("Version-to ")?;
    if from != item.installed || board["release"]["revision"] != old {
        return Err(Failure::Changed);
    }
    let safe = output.contains("It is safe to proceed with an upgrade");
    let unchanged = output.contains("There are no changes, upgrade not necessary");
    item.latest = Some(next.into());
    item.status = match (safe, unchanged) {
        (true, false) => Status::Manual,
        (false, true) if next == from && new == old => Status::Current,
        _ => return Err(Failure::Invalid),
    };
    // Let owut report other branches and package-only changes, but never flash them.
    let eligible = safe
        && patch(from).zip(patch(next)).is_some_and(|(a, b)| a < b)
        && revision(new)
        && revision(old)
        && old != new
        && field(output, "ASU-Server ")? == "https://sysupgrade.openwrt.org"
        && field(output, "Upstream ")? == "https://downloads.openwrt.org"
        && field(output, "Target ")? == board["release"]["target"];
    Ok(eligible.then_some(new))
}

fn image(request: &Value, version: &str) -> Result<Image> {
    let packages = &request["packages_versions"];
    let revision = text(&request["version_code"])?;
    if request["version"] != version
        || !request["client"]
            .as_str()
            .is_some_and(|s| s.starts_with("owut/"))
        || request["diff_packages"] != true
        || !request["defaults"].is_null()
        || !request["rootfs_size_mb"].is_null()
        || !request["repositories"].is_null()
            && !request["repositories"]
                .as_object()
                .is_some_and(|v| v.is_empty())
        || !request["repository_keys"].is_null()
            && !request["repository_keys"]
                .as_array()
                .is_some_and(Vec::is_empty)
        || !packages["dropbear"].is_string()
        || !packages["owut"].is_string()
    {
        return Err(Failure::Changed);
    }
    // owut lists installed packages in a different order than the ASU manifest.
    let ordered = packages
        .as_object()
        .ok_or(Failure::Invalid)?
        .iter()
        .collect::<BTreeMap<_, _>>();
    Ok(Image {
        target: text(&request["target"])?.into(),
        profile: text(&request["profile"])?.into(),
        filesystem: text(&request["filesystem"])?.into(),
        revision: revision.into(),
        packages: checksum(&serde_json::to_vec(&ordered).map_err(|_| Failure::Invalid)?),
    })
}

async fn board(access: &Access) -> Result<Value> {
    let raw = command(access, "ubus call system board").await?;
    let data: Value = serde_json::from_str(&raw).map_err(|_| Failure::Invalid)?;
    if data["release"]["distribution"] != "OpenWrt" {
        return Err(Failure::Invalid);
    }
    text(&data["board_name"])?;
    router_version(text(&data["release"]["version"])?)?;
    Ok(data)
}

pub(super) async fn read(access: &Access, scan: bool) -> Result<Inventory> {
    let board = board(access).await?;
    let mut item = Component::new("system", "OpenWrt", text(&board["release"]["version"])?);
    let mut boot = None;
    if scan {
        let output = command(access, "owut check").await?;
        if let Some(code) = check(&mut item, &output, &board)?
            && access.username == "root"
        {
            let (status, data) =
                ssh(access, &format!("{STOCK} || exit 42; {BOOT} && owut blob")).await?;
            if status == 0 {
                let (id, blob) = data.split_once('\n').ok_or(Failure::Invalid)?;
                let request = serde_json::from_str(blob).map_err(|_| Failure::Invalid)?;
                let plan = image(&request, item.latest.as_deref().ok_or(Failure::Invalid)?)?;
                if plan.revision != code
                    || plan.target != board["release"]["target"]
                    || plan.filesystem != board["rootfs_type"]
                    || field(&output, "Profile ")?.split_whitespace().next() != Some(&plan.profile)
                {
                    return Err(Failure::Changed);
                }
                boot = Some(
                    Uuid::parse_str(id)
                        .map_err(|_| Failure::Invalid)?
                        .to_string(),
                );
                item.image = Some(plan);
                item.status = Status::Ready;
                item.reboot = true;
            } else if status != 42 {
                return Err(Failure::Failed);
            }
        }
    }
    let mut inventory = Inventory::new("openwrt", &access.pin, item);
    inventory.boot = boot;
    Ok(inventory)
}

fn verify(plan: &Image, version: &str, data: &str, file: &str) -> Result<()> {
    let (line, body) = data.split_once('\n').ok_or(Failure::Invalid)?;
    let (sha, path) = line.split_once("  ").ok_or(Failure::Invalid)?;
    let result: Value = serde_json::from_str(body).map_err(|_| Failure::Invalid)?;
    let request = &result["request"];
    let packages = request["packages_versions"]
        .as_object()
        .ok_or(Failure::Invalid)?;
    if path != file
        || sha.len() != 64
        || !sha.bytes().all(|c| c.is_ascii_hexdigit())
        || result["status"] != 200
        || result["imagebuilder_status"] != "done"
        || request["distro"] != "openwrt"
        || image(request, version)? != *plan
        || result["version_number"] != version
        || result["version_code"] != plan.revision
        || result["target"] != plan.target
        || result["id"] != plan.profile
        || !packages
            .iter()
            .all(|(name, value)| value.is_string() && result["manifest"][name] == *value)
        || !result["images"].as_array().is_some_and(|images| {
            images.iter().any(|img| {
                img["sha256"] == sha
                    && img["filesystem"] == plan.filesystem
                    && matches!(
                        img["type"].as_str(),
                        Some("sysupgrade" | "combined" | "combined-efi")
                    )
            })
        })
    {
        return Err(Failure::Changed);
    }
    Ok(())
}

async fn prepare(worker: &Worker, dir: &str, plan: &Image, version: &str) -> Result<()> {
    // Only canonical release and revision tokens can enter the remote command.
    if patch(version).is_none() || !revision(&plan.revision) {
        return Err(Failure::Invalid);
    }
    worker.step("OpenWrt-Image erstellen und prüfen").await;
    let base = format!("{dir}/firmware");
    let download = format!(
        "{STOCK} && owut download --version-to {version} --rev-code {} --image {base}.bin",
        plan.revision
    );
    let output = command(&worker.access, &download).await?;
    if output.contains("WARNING:") || output.contains("ERROR:") || !output.contains("Image saved") {
        return Err(Failure::Failed);
    }
    let manifest = command(
        &worker.access,
        &format!("cat {base}.sha256sums {base}-manifest.json"),
    )
    .await?;
    verify(plan, version, &manifest, &format!("{base}.bin"))?;
    worker.check(&read(&worker.access, true).await?)?;
    configuration::capture_openwrt(worker).await
}

pub(super) async fn install(worker: &mut Worker, item: &Component) -> Result<Inventory> {
    worker.check(&read(&worker.access, true).await?)?;
    let plan = item.image.as_ref().ok_or(Failure::Changed)?;
    let version = item.latest.as_deref().ok_or(Failure::Changed)?;
    let dir = format!("/tmp/kernfyr-{}", Uuid::new_v4());
    command(&worker.access, &format!("umask 077 && mkdir {dir}")).await?;
    if let Err(error) = prepare(worker, &dir, plan, version).await {
        let _ = ssh(&worker.access, &format!("rm -f {dir}/firmware.bin {dir}/firmware.sha256sums {dir}/firmware-manifest.json; rmdir {dir}")).await;
        return Err(error);
    }
    worker.installing().await;
    // owut install rechecks the digest and sysupgrade compatibility. A dropped
    // SSH connection is expected during flash and must never trigger a retry.
    let cmd = format!("{STOCK} && owut install --image {dir}/firmware.bin");
    match timeout(Duration::from_secs(90), ssh(&worker.access, &cmd)).await {
        Ok(Ok((0, _)) | Err(Failure::Connection)) | Err(_) => {}
        _ => return Err(Failure::Unknown),
    }
    worker
        .step("Auf Erreichbarkeit und Zielversion warten")
        .await;
    loop {
        sleep(Duration::from_secs(12)).await;
        let boot = match command(&worker.access, BOOT).await {
            Ok(id) => Uuid::parse_str(id.trim())
                .map_err(|_| Failure::Unknown)?
                .to_string(),
            Err(Failure::Connection) => continue,
            Err(_) => return Err(Failure::Unknown),
        };
        if Some(&boot) == worker.before.boot.as_ref() {
            continue;
        }
        let board = board(&worker.access).await.map_err(|_| Failure::Unknown)?;
        if board["release"]["version"] != version
            || board["release"]["revision"] != plan.revision
            || board["release"]["target"] != plan.target
            || board["rootfs_type"] != plan.filesystem
        {
            return Err(Failure::Unknown);
        }
        let mut current = Inventory::new(
            "openwrt",
            &worker.access.pin,
            Component::new("system", "OpenWrt", version),
        );
        current.boot = Some(boot);
        return Ok(current);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_safe_patch_on_the_confirmed_branch_can_be_flashed() {
        let board = json!({"release":{"revision":"r33311-981c978eff","target":"x86/64"}});
        let offer = "ASU-Server     https://sysupgrade.openwrt.org
Upstream       https://downloads.openwrt.org
Target         x86/64
Version-from   25.12.6 r33311-981c978eff (kernel 6.12.112)
Version-to     25.12.7 r33553-be3d18fc70 (kernel 6.12.122)
It is safe to proceed with an upgrade (re-run with '--verbose' for details)";
        let mut item = Component::new("system", "OpenWrt", "25.12.6");
        assert_eq!(
            check(&mut item, offer, &board),
            Ok(Some("r33553-be3d18fc70"))
        );
        for value in ["25.12.6", "25.12.5", "25.12", "25.12.8-rc1", "26.1.0"] {
            assert_eq!(
                check(&mut item, &offer.replace("25.12.7", value), &board),
                Ok(None)
            );
            assert!(item.status == Status::Manual);
        }
        for rejected in [
            format!("WARNING: installed packages missing\n{offer}"),
            format!("{offer}\n{offer}"),
            offer.replace("25.12.6", "25.12.4"),
            offer.replace("25.12.7", "25.12.7;false"),
        ] {
            assert!(check(&mut item, &rejected, &board).is_err());
        }
        assert!(!revision("r123-1234567;false"));
        assert!(patch("25.12.7\n").is_none());
    }

    #[test]
    fn build_may_reorder_packages_but_not_change_the_approved_image() {
        let blob = json!({
            "version":"25.12.7", "version_code":"r33553-be3d18fc70", "client":"owut/test",
            "diff_packages":true, "target":"x86/64", "profile":"generic", "filesystem":"ext4",
            "packages_versions":{"owut":"1", "dropbear":"2"}
        });
        let plan = image(&blob, "25.12.7").unwrap();
        let sha = "a".repeat(64);
        let path = "/tmp/example/firmware.bin";
        let mut build = json!({
            "status":200, "imagebuilder_status":"done", "version_number":"25.12.7",
            "version_code":"r33553-be3d18fc70", "target":"x86/64", "id":"generic",
            "request":blob, "manifest":{"dropbear":"2", "owut":"1"},
            "images":[{"type":"combined","filesystem":"ext4","sha256":sha}]
        });
        build["request"]["distro"] = json!("openwrt");
        build["request"]["packages_versions"] = json!({"dropbear":"2", "owut":"1"});
        let verify_build =
            |data: &Value| verify(&plan, "25.12.7", &format!("{sha}  {path}\n{data}"), path);
        assert_eq!(verify_build(&build), Ok(()));
        for pointer in [
            "/request/packages_versions/owut",
            "/request/defaults",
            "/manifest/dropbear",
            "/version_code",
            "/images/0/sha256",
            "/images/0/filesystem",
            "/target",
        ] {
            let mut invalid = build.clone();
            invalid["request"]["defaults"] = Value::Null;
            *invalid.pointer_mut(pointer).unwrap() = json!("other");
            assert_eq!(verify_build(&invalid), Err(Failure::Changed), "{pointer}");
        }
    }
}
