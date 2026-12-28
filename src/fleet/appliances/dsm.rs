use std::time::{Duration, Instant};

use form_urlencoded::Serializer;
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use updater_link::checksum;

use super::{Access, Component, Failure, Inventory, Result, Status, jobs::Worker, text};

const AUTH: &str = "/webapi/auth.cgi";
const ENTRY: &str = "/webapi/entry.cgi";
const UPGRADE: &str = "SYNO.Core.Upgrade";
const DOWNLOAD: &str = "SYNO.Core.Upgrade.Server.Download";

struct Session {
    sid: String,
    token: Option<String>,
}

fn data(bytes: &[u8]) -> Result<Value> {
    let mut response: Value = serde_json::from_slice(bytes).map_err(|_| Failure::Invalid)?;
    match response["success"].as_bool() {
        Some(true) => Ok(response["data"].take()),
        Some(false)
            if matches!(
                response["error"]["code"].as_u64(),
                Some(105 | 106 | 107 | 119)
            ) =>
        {
            Err(Failure::Auth)
        }
        Some(false) => Err(Failure::Failed),
        None => Err(Failure::Invalid),
    }
}

impl Session {
    async fn login(access: &Access) -> Result<Self> {
        let body = Serializer::new(String::new())
            .extend_pairs([
                ("api", "SYNO.API.Auth"),
                ("version", "6"),
                ("method", "login"),
                ("session", "Kernfyr"),
                ("format", "sid"),
                ("enable_syno_token", "yes"),
                ("account", &access.username),
                ("passwd", &access.secret),
            ])
            .finish();
        let bytes = access.endpoint().form(AUTH, None, body).await?;
        let auth = data(&bytes).map_err(|_| Failure::Auth)?;
        Ok(Self {
            sid: text(&auth["sid"])?.to_owned(),
            token: auth
                .get("synotoken")
                .map(text)
                .transpose()?
                .map(String::from),
        })
    }

    async fn logout(self, access: &Access) {
        let body = Serializer::new(String::new())
            .extend_pairs([
                ("api", "SYNO.API.Auth"),
                ("version", "6"),
                ("method", "logout"),
                ("session", "Kernfyr"),
                ("_sid", &self.sid),
            ])
            .finish();
        let endpoint = access.endpoint();
        let request = endpoint.form(AUTH, self.token.as_deref(), body);
        let _ = timeout(Duration::from_secs(5), request).await;
    }

    async fn call(
        &self,
        access: &Access,
        api: &str,
        method: &str,
        version: &str,
        params: &[(&str, &str)],
    ) -> Result<Value> {
        // DSM expects JSON literals for Core parameters, but raw auth fields.
        // Neither the password nor session identifiers belong in a URL.
        let body = Serializer::new(String::new())
            .extend_pairs([
                ("api", api),
                ("version", version),
                ("method", method),
                ("_sid", &self.sid),
            ])
            .extend_pairs(params)
            .finish();
        data(
            &access
                .endpoint()
                .form(ENTRY, self.token.as_deref(), body)
                .await?,
        )
    }

    async fn state(&self, access: &Access) -> Result<Value> {
        self.call(access, UPGRADE, "basic_status", "1", &[]).await
    }

    async fn uptime(&self, access: &Access) -> Result<u64> {
        self.call(access, "SYNO.DSM.Info", "getinfo", "2", &[])
            .await?["uptime"]
            .as_u64()
            .ok_or(Failure::Invalid)
    }

    async fn inventory(&self, access: &Access, scan: bool) -> Result<Inventory> {
        // The firmware-only subset lacks the serial used to bind the NAS.
        let info = self
            .call(access, "SYNO.Core.System", "info", "1", &[])
            .await?;
        let serial = text(&info["serial"])?;
        let installed = text(&info["firmware_ver"])?;
        if !super::monitors::valid_serial(serial) || version(installed).is_none() {
            return Err(Failure::Invalid);
        }
        let mut item = Component::new("system", "Synology DSM", installed);
        if scan {
            let check = self
                .call(
                    access,
                    "SYNO.Core.Upgrade.Server",
                    "check",
                    "3",
                    &[
                        ("user_reading", "true"),
                        ("need_auto_smallupdate", "true"),
                        ("need_promotion", "true"),
                    ],
                )
                .await?;
            offer(&mut item, &check)?;
        }
        Ok(Inventory::new("dsm", serial, item))
    }

    async fn progress(&self, access: &Access) -> Result<Value> {
        self.call(
            access,
            DOWNLOAD,
            "progress",
            "2",
            &[("need_download_target", "true")],
        )
        .await
    }

    async fn scan(&self, worker: &Worker) -> Result<Inventory> {
        let access = &worker.access;
        let mut inventory = self.inventory(access, true).await?;
        if inventory.components[0].status != Status::Download {
            return Ok(inventory);
        }
        let state = self.state(access).await?;
        if state["status"] == "none" && state["allow_upgrade"] == true {
            let progress = self.progress(access).await?;
            if progress["status"] == "none" {
                return Ok(inventory);
            }
        }
        // A server-acknowledged download can outlive the controller job. A
        // mere download offer is not authority to adopt a pre-existing image.
        inventory.components[0].status = Status::Downloading;
        let resuming = inventory == worker.before;
        if resuming && state["status"] != "ready_upgrade" {
            return Err(Failure::Busy);
        }
        inventory.components[0].status = Status::Download;
        if stage(&mut inventory.components[0], &state).is_err()
            || (!resuming && inventory != worker.before)
        {
            let item = &mut inventory.components[0];
            item.status = Status::Blocked;
            item.release = None;
        }
        Ok(inventory)
    }

    async fn download(&self, worker: &Worker) -> Result<Inventory> {
        let access = &worker.access;
        worker.check(&self.scan(worker).await?)?;
        worker.step("Update herunterladen").await;
        self.call(
            access,
            DOWNLOAD,
            "start",
            "2",
            &[("target", "\"update\""), ("need_auto_smallupdate", "true")],
        )
        .await?;
        worker.download_started().await?;
        let state = loop {
            sleep(Duration::from_secs(5)).await;
            let state = self.state(access).await?;
            if state["status"] == "ready_upgrade" {
                break state;
            }
            let progress = self.progress(access).await?;
            if !matches!(
                progress["status"].as_str(),
                Some("downloading" | "finished")
            ) {
                return Err(Failure::Failed);
            }
        };

        worker.step("Gerät prüfen").await;
        let mut inventory = self.inventory(access, true).await?;
        worker.check(&inventory)?;
        stage(&mut inventory.components[0], &state)?;
        if self.state(access).await? != state {
            return Err(Failure::Changed);
        }
        Ok(inventory)
    }

    async fn prepare(&self, worker: &Worker) -> Result<()> {
        let access = &worker.access;
        let mut inventory = self.inventory(access, true).await?;
        let state = self.state(access).await?;
        let kind = stage(&mut inventory.components[0], &state)?;
        worker.check(&inventory)?;
        let status = self
            .call(
                access,
                UPGRADE,
                "status",
                "1",
                &[("feasibility_check", "true")],
            )
            .await?;
        if status["check_type"] != "none"
            || ["upgrade", "poweroff"].iter().any(|key| {
                let messages = &status[*key]["check_msg"];
                !messages.is_null() && !messages.as_array().is_some_and(Vec::is_empty)
            })
        {
            return Err(Failure::Failed);
        }
        if kind == "dsm" {
            let pre = self
                .call(
                    access,
                    "SYNO.Core.Upgrade.PreCheck",
                    "start",
                    "2",
                    &[("lang", "\"enu\""), ("type", "\"server\"")],
                )
                .await?;
            if pre["precheck"] != false
                || !matches!(pre.get("eulacheck"), None | Some(Value::Bool(false)))
                || ![&pre["precheck_info"]["message"], &pre["eulacheck_content"]]
                    .iter()
                    .all(|s| s.is_null() || s.as_str() == Some(""))
            {
                return Err(Failure::Failed);
            }
        }
        if inventory.components[0].reboot && self.uptime(access).await? == 0 {
            return Err(Failure::Busy);
        }
        if self.state(access).await? != state {
            return Err(Failure::Changed);
        }
        Ok(())
    }

    async fn verify(
        &self,
        worker: &Worker,
        item: &Component,
        expected: [u32; 5],
        started: Instant,
    ) -> Result<Inventory> {
        let access = &worker.access;
        let current = self.inventory(access, false).await?;
        if current.identity != worker.before.identity {
            return Err(Failure::Changed);
        }
        let installed = &current.components[0].installed;
        if installed == &item.installed || self.state(access).await?["status"] != "none" {
            return Err(Failure::Busy);
        }
        if version(installed) != Some(expected) {
            return Err(Failure::Unknown);
        }
        // DSM can publish the new version before it actually restarts. A new
        // boot must be younger than the elapsed time since the install request.
        let elapsed = started.elapsed().as_secs();
        if item.reboot && self.uptime(access).await? >= elapsed {
            return Err(Failure::Busy);
        }
        Ok(current)
    }
}

// DSM "7.3.2-86009 Update 5" is not a semver prerelease. Order by build and
// update number within the release, and compare the display and numeric fields.
fn version(value: &str) -> Option<[u32; 5]> {
    let value = value.strip_prefix("DSM ").unwrap_or(value);
    let (release, nano) = value.split_once(" Update ").unwrap_or((value, "0"));
    let (release, build) = release.split_once('-')?;
    let mut parts = release.split('.');
    let parse = |s: &str| {
        s.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| s.parse::<u32>().ok())
            .flatten()
    };
    let parsed = [
        parse(parts.next()?)?,
        parse(parts.next()?)?,
        parse(parts.next()?)?,
        parse(build)?,
        parse(nano)?,
    ];
    (parts.next().is_none() && parsed[3] > 0).then_some(parsed)
}

fn offer(item: &mut Component, check: &Value) -> Result<()> {
    let update = &check["update"];
    if update.get("rss_result").is_some() && update["rss_result"] != "success" {
        return Err(Failure::Failed);
    }
    if !update["available"].as_bool().ok_or(Failure::Invalid)? {
        if check["promotion"]["available"] == true {
            item.status = Status::Manual;
            item.major = true;
            item.latest = check["promotion"]
                .get("version")
                .map(text)
                .transpose()?
                .map(String::from);
        } else {
            item.status = Status::Current;
        }
        return Ok(());
    }
    let from = version(&item.installed).ok_or(Failure::Invalid)?;
    let latest = text(&update["version"])?;
    let to = version(latest).ok_or(Failure::Invalid)?;
    let details = &update["version_details"];
    if update["rss_result"] != "success"
        || details["os_name"] != "DSM"
        || json!(to)
            != json!([
                details["major"],
                details["minor"],
                details["micro"],
                details["buildnumber"],
                details["nano"]
            ])
    {
        return Err(Failure::Invalid);
    }
    item.latest = Some(latest.to_owned());
    item.status = Status::Manual;
    if from[0] == 7
        && from[1] >= 2
        && to[0] == 7
        && to > from
        && matches!(update["type"].as_str(), Some("system" | "nano"))
        && matches!(update["reboot"].as_str(), Some("now" | "none"))
    {
        item.major = from[1] != to[1];
        item.reboot = update["reboot"] == "now";
        item.release = Some(
            if update["type"] == "system" {
                "dsm"
            } else {
                "smallupdate"
            }
            .into(),
        );
        item.status = Status::Download;
    }
    Ok(())
}

fn stage<'a>(item: &mut Component, state: &'a Value) -> Result<&'a str> {
    let patch = &state["patch_info"];
    let kind = text(&patch["upgradetype"])?;
    if item.status != Status::Download
        || state["status"] != "ready_upgrade"
        || state["allow_upgrade"] != true
        || state["target"] != "update"
        || item.release.as_deref() != Some(kind)
        || patch["reboot"] != if item.reboot { "now" } else { "none" }
        || patch.get("version").is_some_and(|v| {
            v.as_str().and_then(version) != item.latest.as_deref().and_then(version)
        })
    {
        return Err(Failure::Changed);
    }
    // basic_status can omit the build. This fingerprints metadata, not the
    // PAT file. The operator must approve DSM's staged package explicitly.
    item.release = Some(checksum(state.to_string().as_bytes()));
    item.status = Status::Ready;
    Ok(kind)
}

pub(super) async fn probe(access: &Access) -> Result<Inventory> {
    let session = Session::login(access).await?;
    let result = session.inventory(access, false).await;
    session.logout(access).await;
    result
}

pub(super) async fn scan(worker: &Worker) -> Result<Inventory> {
    let session = Session::login(&worker.access).await?;
    let result = session.scan(worker).await;
    session.logout(&worker.access).await;
    result
}

pub(super) async fn download(worker: &Worker) -> Result<Inventory> {
    let session = Session::login(&worker.access).await?;
    let result = session.download(worker).await;
    session.logout(&worker.access).await;
    result
}

pub(super) async fn install(worker: &mut Worker, item: &Component) -> Result<Inventory> {
    let expected = item
        .latest
        .as_deref()
        .and_then(version)
        .ok_or(Failure::Changed)?;
    let session = Session::login(&worker.access).await?;
    if let Err(error) = session.prepare(worker).await {
        session.logout(&worker.access).await;
        return Err(error);
    }
    worker.installing().await;
    let since = Instant::now();
    let started = session
        .call(
            &worker.access,
            UPGRADE,
            "start",
            "1",
            &[("type", "\"server\""), ("force", "false")],
        )
        .await;
    session.logout(&worker.access).await;
    match started {
        Ok(_) | Err(Failure::Connection | Failure::Timeout) => {}
        Err(error) => return Err(error),
    }
    worker
        .step("Auf Erreichbarkeit und Zielversion warten")
        .await;
    loop {
        sleep(Duration::from_secs(20)).await;
        let session = match Session::login(&worker.access).await {
            Err(Failure::Connection | Failure::Timeout) => continue,
            other => other?,
        };
        let result = session.verify(worker, item, expected, since).await;
        session.logout(&worker.access).await;
        match result {
            Err(Failure::Connection | Failure::Timeout | Failure::Busy) => continue,
            Err(_) => return Err(Failure::Unknown),
            Ok(current) => return Ok(current),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_promotion_is_not_a_regular_update_or_a_clean_scan() {
        let mut item = Component::new("system", "Synology DSM", "DSM 7.3.2-86009 Update 5");
        offer(
            &mut item,
            &json!({
                "update": {"available":false},
                "promotion":{"available":true, "version":"DSM 7.4.1-90080"}
            }),
        )
        .unwrap();
        assert!(item.status == Status::Manual && item.major);
        assert_eq!(item.latest.as_deref(), Some("DSM 7.4.1-90080"));
    }

    #[test]
    fn a_small_update_must_match_the_build_kind_and_reboot_policy() {
        let mut item = Component::new("system", "Synology DSM", "DSM 7.3.2-86009 Update 5");
        let version = "DSM 7.3.2-86009 Update 6";
        offer(&mut item, &json!({"update":{
            "available":true, "type":"nano", "reboot":"none", "rss_result":"success", "version": version,
            "version_details":{"major":7,"minor":3,"micro":2,"buildnumber":86009,"nano":6,"os_name":"DSM"}
        }})).unwrap();
        let state = json!({"status":"ready_upgrade","target":"update","allow_upgrade":true,
            "patch_info":{"upgradetype":"smallupdate","reboot":"none","version":version}});
        for (field, wrong) in [
            ("upgradetype", "dsm"),
            ("reboot", "now"),
            ("version", "DSM 7.3.2-86009 Update 7"),
        ] {
            let mut other = state.clone();
            other["patch_info"][field] = json!(wrong);
            assert_eq!(stage(&mut item, &other), Err(Failure::Changed));
        }
        stage(&mut item, &state).unwrap();
        assert!(item.status == Status::Ready && !item.reboot && !item.major);
    }
}
