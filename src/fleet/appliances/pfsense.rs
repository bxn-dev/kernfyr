use std::time::Duration;

use tokio::time::{sleep, timeout};

use super::monitors::{router_version, ssh_script};
use super::{
    Access, Component, Failure, Inventory, Result, Status, configuration, jobs::Worker,
    valid_digest,
};

const SCRIPT: &str = include_str!("pfsense.sh");

// CE uses 2.x.y, Plus uses YY.MM[.patch]. Never cross editions or infer the
// appliance's version from just one updated package (including _N revisions).
fn release(value: &str) -> Option<[u32; 3]> {
    if !value.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    let mut parts = value.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = match parts.next() {
        Some(value) => value.parse().ok()?,
        None if major >= 21 => 0,
        None => return None,
    };
    (parts.next().is_none() && (major == 2 || (21..=99).contains(&major)))
        .then_some([major, minor, patch])
}

fn offer(item: &mut Component, version: &str, digest: Option<&str>) -> Result<()> {
    item.latest = Some(router_version(version)?.into());
    item.status = Status::Manual;
    let Some(from) = item.installed.strip_suffix("-RELEASE").and_then(release) else {
        return Ok(());
    };
    let Some(to) = release(version) else {
        return Ok(());
    };
    if let Some(plan) = digest.filter(|s| valid_digest(s))
        && (from[0] == 2) == (to[0] == 2)
        && to > from
    {
        item.latest = Some(format!("{version}-RELEASE"));
        item.train = Some(version.into());
        item.major = from[..2] != to[..2];
        item.reboot = true;
        item.release = Some(plan.into());
        item.status = Status::Ready;
    }
    Ok(())
}

fn inventory(pin: &str, code: i32, output: &str) -> Result<Inventory> {
    match code {
        0 => {}
        75 => return Err(Failure::Busy),
        77 => return Err(Failure::Auth),
        _ => return Err(Failure::Failed),
    }
    let mut lines = output.lines();
    let mut installed = router_version(lines.next().ok_or(Failure::Invalid)?)?.to_owned();
    let patch: u32 = lines
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or(Failure::Invalid)?;
    if patch != 0 {
        installed.push_str(&format!("-p{patch}"));
    }
    let boot = lines
        .next()
        .filter(|s| s.parse::<u64>().is_ok_and(|v| v > 0))
        .ok_or(Failure::Invalid)?;
    let mut item = Component::new("system", "pfSense", &installed);
    match lines.next() {
        Some("current") => item.status = Status::Current,
        Some(version) => offer(&mut item, version, lines.next())?,
        None => {}
    }
    if lines.next().is_some() {
        return Err(Failure::Invalid);
    }
    let mut inventory = Inventory::new("pfsense", pin, item);
    inventory.boot = Some(boot.into());
    Ok(inventory)
}

async fn inspect(access: &Access, command: &'static str) -> Result<Inventory> {
    let (code, data) = ssh_script(access, command, SCRIPT).await?;
    inventory(&access.pin, code, &data)
}

pub(super) async fn read(access: &Access, scan: bool) -> Result<Inventory> {
    inspect(
        access,
        if scan {
            "/bin/sh -s -- scan"
        } else {
            "/bin/sh -s -- probe"
        },
    )
    .await
}

pub(super) async fn install(worker: &mut Worker, item: &Component) -> Result<Inventory> {
    worker.check(&read(&worker.access, true).await?)?;
    let digest = item
        .release
        .as_deref()
        .filter(|s| valid_digest(s))
        .ok_or(Failure::Changed)?;
    let version = item.latest.as_deref().ok_or(Failure::Changed)?;
    configuration::save(worker).await?;
    let command = format!("nohup /bin/sh -s -- install {digest}");
    worker.installing().await;
    match ssh_script(&worker.access, &command, SCRIPT).await {
        Ok((0, _)) | Err(Failure::Connection) => {}
        Ok((1 | 75 | 77, _)) => return Err(Failure::Failed),
        _ => return Err(Failure::Unknown),
    }
    worker
        .step("Auf Erreichbarkeit und Zielversion warten")
        .await;
    let mut healthy_boot = None;
    loop {
        sleep(Duration::from_secs(20)).await;
        let result = timeout(
            Duration::from_secs(30),
            inspect(&worker.access, "/bin/sh -s -- verify"),
        )
        .await;
        match result {
            Err(_) | Ok(Err(Failure::Busy | Failure::Connection)) => healthy_boot = None,
            Ok(Ok(current)) if current.boot == worker.before.boot => continue,
            Ok(Ok(current))
                if current.identity == worker.before.identity
                    && current.components[0].installed == version =>
            {
                if healthy_boot == current.boot {
                    return Ok(current);
                }
                healthy_boot = current.boot;
            }
            _ => return Err(Failure::Unknown),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_consistent_newer_release_of_the_same_edition_is_ready() {
        let digest = "f1".repeat(32);
        let parse = |from: &str, patch: u32, to: &str| {
            inventory(
                "pin",
                0,
                &format!("{from}-RELEASE\n{patch}\n126\n{to}\n{digest}\n"),
            )
            .unwrap()
            .components
            .remove(0)
        };
        let ce = parse("2.8.0", 0, "2.8.1");
        assert!(ce.status == Status::Ready && ce.reboot && !ce.major);
        assert_eq!(ce.latest.as_deref(), Some("2.8.1-RELEASE"));
        let plus = parse("25.07.1", 0, "25.11");
        assert!(plus.status == Status::Ready && plus.reboot && plus.major);
        assert!(parse("2.8.0", 1, "2.8.1").status == Status::Manual);
        for manual in ["2.7.2", "2.8.0", "2.9.0_1", "25.11", "2.9.0-RC"] {
            assert!(parse("2.8.0", 0, manual).status == Status::Manual);
        }
        let probe = "2.8.0-RELEASE\n0\n126\n";
        assert!(inventory("pin", 0, probe).unwrap().components[0].status == Status::Unknown);
        assert!(
            inventory("pin", 0, &format!("{probe}current\n"))
                .unwrap()
                .components[0]
                .status
                == Status::Current
        );
        assert!(
            inventory("pin", 0, &format!("{probe}2.8.1\n"))
                .unwrap()
                .components[0]
                .status
                == Status::Manual
        );
        assert!(matches!(inventory("pin", 75, ""), Err(Failure::Busy)));
        assert!(inventory("pin", 0, &format!("{probe}2.8.1\n{digest}\nextra")).is_err());
    }
}
