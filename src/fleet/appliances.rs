mod client;
mod configuration;
mod dsm;
mod homeassistant;
mod jobs;
mod monitors;
mod openwrt;
mod opnsense;
mod pfsense;
mod truenas;
mod unraid;

use std::time::Duration;

use laravel::prelude::*;
use laravel::{crypt, db};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::timeout;
use updater_link::{Pin, checksum, now};
use uuid::Uuid;

use super::{Fleet, Registry, body, form_errors, valid_host, visit};

pub(crate) use configuration::backup;
pub(crate) use jobs::dispatch;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Opnsense,
    HomeAssistant,
    Truenas,
    Unraid,
    UnraidSsh,
    Dsm,
    DsmHttps,
    Pfsense,
    Openwrt,
}

impl Kind {
    fn switches_protocol(self, other: Self) -> bool {
        matches!(
            (self, other),
            (Self::Unraid, Self::UnraidSsh)
                | (Self::UnraidSsh, Self::Unraid)
                | (Self::Dsm, Self::DsmHttps)
                | (Self::DsmHttps, Self::Dsm)
        )
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Access {
    kind: Kind,
    host: String,
    port: u16,
    #[serde(default)]
    pin: String,
    #[serde(default)]
    username: String,
    secret: String,
    #[serde(default)]
    privacy: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Enrollment {
    #[serde(default)]
    label: String,
    access: Access,
    #[serde(default)]
    confirm_host_key: bool,
}

impl Enrollment {
    fn parse(request: &Request) -> Option<Self> {
        let mut form: Self = body(request)?;
        form.label = form.label.trim().to_owned();
        (form.label.chars().count() <= 64 && form.access.valid()).then_some(form)
    }
}

impl Access {
    fn valid(&mut self) -> bool {
        self.host = self.host.trim().to_ascii_lowercase();
        self.username = self.username.trim().to_owned();
        self.pin = self.pin.trim().to_owned();
        if !valid_host(&self.host) || self.port == 0 || self.secret.trim().is_empty() {
            return false;
        }
        let username = !self.username.is_empty()
            && self.username.len() <= 256
            && !self.username.chars().any(char::is_control);
        match self.kind {
            Kind::Pfsense | Kind::Openwrt | Kind::UnraidSsh => return monitors::valid_ssh(self),
            Kind::Dsm => return monitors::valid_snmp(self),
            Kind::Opnsense if !username || self.username.contains(':') => return false,
            Kind::Truenas | Kind::DsmHttps if !username => return false,
            Kind::Unraid | Kind::HomeAssistant if !self.username.is_empty() => return false,
            _ => {}
        }
        if !self.pin.is_empty() {
            let Ok(pin) = self.pin.parse::<Pin>() else {
                return false;
            };
            self.pin = pin.to_string();
        }
        self.privacy.is_empty()
            && self.secret.len() <= 8192
            && if self.kind == Kind::DsmHttps {
                !self.secret.chars().any(char::is_control)
            } else {
                self.secret.bytes().all(|c| c.is_ascii_graphic())
            }
    }

    async fn read(&self, scan: bool) -> Result<Inventory> {
        match self.kind {
            Kind::Opnsense => opnsense::read(self, scan).await,
            Kind::HomeAssistant => homeassistant::read(self, scan).await,
            Kind::Truenas => truenas::read(self, scan).await,
            Kind::Unraid => monitors::unraid(self, scan).await,
            Kind::UnraidSsh => unraid::read(self, scan).await,
            Kind::Dsm => monitors::dsm(self).await,
            Kind::DsmHttps => dsm::probe(self).await,
            Kind::Pfsense => pfsense::read(self, scan).await,
            Kind::Openwrt => openwrt::read(self, scan).await,
        }
    }

    async fn probe(&self) -> Result<Inventory> {
        timeout(Duration::from_secs(30), self.read(false))
            .await
            .map_err(|_| Failure::Timeout)?
    }
}

// Only this projection and the run history may leave the controller. Access never
// contains a caller-supplied path, HTTP method, remote command or service name.
#[derive(Serialize)]
pub(super) struct Appliance {
    id: String,
    label: String,
    pub(super) host: String,
    pub(super) port: u16,
    seen: i64,
    backup_at: Option<i64>,
    report: Report,
    #[serde(skip)]
    access: String,
}

impl Appliance {
    pub(super) fn busy(&self) -> bool {
        self.report.running.is_some()
    }

    fn plan_at(&self, time: i64) -> Option<Uuid> {
        self.report
            .plan
            .filter(|_| (0..=1800).contains(&(time - self.seen)))
    }

    fn access(&self) -> Result<Access> {
        let credentials: Access = crypt::decrypt(&self.access).map_err(|_| Failure::Locked)?;
        if !self.matches(&credentials) {
            return Err(Failure::Changed);
        }
        Ok(credentials)
    }

    fn matches(&self, access: &Access) -> bool {
        self.host == access.host && self.port == access.port && self.report.kind == access.kind
    }
}

impl Registry {
    pub(super) fn expire_device_plans(&mut self, time: i64) {
        for device in self.appliances.values_mut() {
            if device.report.plan.is_some() && device.plan_at(time).is_none() {
                device.report.plan = None;
                self.revision = Uuid::new_v4();
            }
        }
    }
}

#[derive(Deserialize, Serialize)]
struct Report {
    kind: Kind,
    inventory: Inventory,
    plan: Option<Uuid>,
    running: Option<jobs::Progress>,
    last: Option<Value>,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
struct Inventory {
    identity: String,
    boot: Option<String>,
    components: Vec<Component>,
}

impl Inventory {
    fn new(kind: &str, identity: &str, component: Component) -> Self {
        Self {
            identity: format!("{kind}:{}", checksum(identity.as_bytes())),
            boot: None,
            components: vec![component],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Unknown,
    Current,
    Download,
    Downloading,
    Ready,
    Pending,
    Blocked,
    Manual,
    Advisory,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
struct Component {
    id: String,
    name: String,
    installed: String,
    latest: Option<String>,
    status: Status,
    reboot: bool,
    major: bool,
    train: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    image: Option<openwrt::Image>,
    #[serde(skip_serializing_if = "Option::is_none")]
    release: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    app_running: Option<bool>,
    changes: Vec<opnsense::Change>,
}

impl Component {
    fn new(id: &str, name: &str, installed: &str) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            installed: installed.into(),
            latest: None,
            status: Status::Unknown,
            reboot: false,
            major: false,
            train: None,
            image: None,
            release: None,
            app_running: None,
            changes: Vec::new(),
        }
    }
}

// Never pass through error bodies, headers, commands, or device logs to the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failure {
    Connection,
    Trust,
    Auth,
    Locked,
    Invalid,
    Busy,
    Changed,
    Backup,
    BackupApps,
    UpdateApps,
    Storage,
    Timeout,
    Failed,
    Unknown,
}

type Result<T> = std::result::Result<T, Failure>;

fn valid_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|c| c.is_ascii_hexdigit())
}

impl Failure {
    fn message(self) -> &'static str {
        match self {
            Self::Connection => "Gerät nicht erreichbar. Prüfe Adresse, Port und Netzwerk.",
            Self::Trust => "Zertifikat oder Fingerabdruck stimmt nicht. Prüfe das Gerät.",
            Self::Auth => "Anmeldung fehlgeschlagen. Prüfe Zugangsdaten und Rechte.",
            Self::Locked => "Zugang gesperrt. Prüfe den Schlüssel der Zentrale.",
            Self::Invalid => "Die Geräteantwort passt nicht zur unterstützten Schnittstelle.",
            Self::Busy => "Das Gerät ist beschäftigt oder wartet auf einen Neustart.",
            Self::Changed => "Gerät oder Update-Plan hat sich geändert. Prüfe erneut.",
            Self::Backup => "Sicherung nicht bestätigt. Kein Update gestartet.",
            Self::BackupApps => {
                "Backup bestätigt. Prüfe die zuvor laufenden Apps in Home Assistant. Kein Update gestartet."
            }
            Self::UpdateApps => {
                "Zielversion bestätigt. Nicht alle zuvor laufenden Apps sind wieder aktiv. Prüfe Home Assistant."
            }
            Self::Storage => "Speichern fehlgeschlagen. Prüfe den Speicher der Zentrale.",
            Self::Timeout => "Zeitüberschreitung beim Prüfen des Geräts.",
            Self::Failed => "Das Gerät meldet einen Fehler. Prüfe das Herstellerprotokoll.",
            Self::Unknown => "Ergebnis offen. Prüfe das Gerät, bevor du erneut aktualisierst.",
        }
    }
}

fn text(value: &Value) -> Result<&str> {
    value
        .as_str()
        .filter(|s| {
            !s.trim().is_empty()
                && *s != "unknown"
                && s.len() <= 256
                && !s.chars().any(char::is_control)
        })
        .ok_or(Failure::Invalid)
}

#[derive(db::FromRow)]
struct Stored {
    id: String,
    label: String,
    host: String,
    port: i64,
    seen: i64,
    backup_at: Option<i64>,
    access: String,
    report: String,
}

pub(super) async fn load(fleet: &Fleet) -> laravel::Result<()> {
    let rows = db::query!("SELECT id, label, host, port, seen, backup_at, access, report FROM targets WHERE access IS NOT NULL")
        .select_as::<Stored>().await?;
    for row in rows {
        let mut device = Appliance {
            id: row.id,
            label: row.label,
            host: row.host,
            port: row.port.try_into()?,
            seen: row.seen,
            backup_at: row.backup_at,
            access: row.access,
            report: serde_json::from_str(&row.report)?,
        };
        if device.busy() {
            jobs::finish(&mut device, Err(Failure::Unknown), false).await?;
        }
        fleet
            .live
            .lock()
            .await
            .appliances
            .insert(device.id.clone(), device);
    }
    Ok(())
}

pub(crate) async fn store(fleet: Inject<Fleet>, request: Request) -> laravel::Result<Response> {
    let problem = form_errors(&request, "host");
    let Some(Enrollment { label, access, .. }) = Enrollment::parse(&request) else {
        return Ok(problem(
            422,
            "Prüfe Gerätetyp, Adresse, Port und Zugangsdaten.",
        ));
    };
    let host = &access.host;
    let port = access.port;
    let duplicate = || problem(409, "Adresse oder Gerät ist bereits eingerichtet.");
    {
        let registry = fleet.live.lock().await;
        if registry
            .targets
            .values()
            .any(|t| t.host == *host && t.port == port)
            || registry
                .appliances
                .values()
                .any(|a| a.host == *host && a.port == port)
        {
            return Ok(duplicate());
        }
    }
    let inventory = match access.probe().await {
        Ok(inventory) => inventory,
        Err(error) => return Ok(problem(422, error.message())),
    };
    let id = Uuid::new_v4().to_string();
    let report = Report {
        kind: access.kind,
        inventory,
        plan: None,
        running: None,
        last: None,
    };
    let encrypted = crypt::encrypt(&access)?;
    let pin = &report.inventory.identity;
    let snapshot = serde_json::to_string(&report)?;
    let seen = now();
    let saved = db::query!(
        "INSERT INTO targets (id, label, host, port, pin, seen, report, access)
         VALUES ({id}, {label}, {host}, {port}, {pin}, {seen}, {snapshot}, {encrypted}) ON CONFLICT DO NOTHING"
    ).update().await?;
    if saved == 0 {
        return Ok(duplicate());
    }
    let appliance = Appliance {
        id: id.clone(),
        label,
        host: access.host,
        port,
        seen,
        backup_at: None,
        report,
        access: encrypted,
    };
    let mut registry = fleet.live.lock().await;
    registry.appliances.insert(id.clone(), appliance);
    registry.revision = Uuid::new_v4();
    registry.config_revision = registry.revision;
    if let Some(page) = visit(&request) {
        page.flash("notice", "System verbunden.");
        return Ok(Redirect::to(format!("/systeme/{id}")).into_response());
    }
    Ok(Json(json!({ "id": id })).with_status(201))
}

pub(crate) async fn update(
    Params(id): Params<String>,
    fleet: Inject<Fleet>,
    request: Request,
) -> laravel::Result<Response> {
    let problem = form_errors(&request, "host");
    let Some(Enrollment {
        label,
        access,
        confirm_host_key,
    }) = Enrollment::parse(&request)
    else {
        return Ok(problem(
            422,
            "Prüfe Gerätetyp, Adresse, Port und Zugangsdaten.",
        ));
    };
    let revision = request
        .header("X-Updater-Config")
        .and_then(|v| v.parse::<Uuid>().ok());
    let stale = || {
        problem(
            409,
            "Die Konfiguration wurde inzwischen geändert. Prüfe den neuen Stand, bevor du fortfährst.",
        )
    };
    let (last, rotating_host_key) = {
        let registry = fleet.live.lock().await;
        if revision != Some(registry.config_revision) {
            return Ok(stale());
        }
        let Some(device) = registry.appliances.get(&id) else {
            return Ok(problem(404, "Zielsystem nicht gefunden."));
        };
        if device.busy() {
            return Ok(problem(409, "Es läuft bereits ein Auftrag."));
        }
        if !device.matches(&access)
            && !(device.host == access.host && device.report.kind.switches_protocol(access.kind))
        {
            return Ok(problem(409, Failure::Changed.message()));
        }
        if registry
            .targets
            .values()
            .any(|t| t.host == access.host && t.port == access.port)
            || registry
                .appliances
                .values()
                .any(|a| a.id != id && a.host == access.host && a.port == access.port)
        {
            return Ok(problem(409, "Adresse oder Gerät ist bereits eingerichtet."));
        }
        // Never mix keys in the database if the original APP_KEY is missing.
        let previous = match device.access() {
            Ok(previous) => previous,
            Err(error) => return Ok(problem(409, error.message())),
        };
        let rotating = matches!(access.kind, Kind::Openwrt | Kind::Pfsense | Kind::UnraidSsh)
            && previous.kind == access.kind
            && previous.pin != access.pin;
        if rotating && !confirm_host_key {
            return Ok(problem(
                409,
                "Prüfe den neuen Hostschlüssel direkt am selben Gerät und bestätige den Wechsel.",
            ));
        }
        (device.report.last.clone(), rotating)
    };
    // Test only the new credentials, outside the registry lock. A job or a
    // competing edit may have changed the device while the probe was running.
    let inventory = match access.probe().await {
        Ok(inventory) => inventory,
        Err(error) => return Ok(problem(422, error.message())),
    };
    let mut registry = fleet.live.lock().await;
    if revision != Some(registry.config_revision) {
        return Ok(stale());
    }
    let Some(device) = registry.appliances.get_mut(&id) else {
        return Ok(stale());
    };
    if device.busy()
        || device.report.last != last
        // Only OpenWrt and pfSense identify the device by its SSH host key.
        // Unraid must retain its hardware UUID even during key rotation.
        || (device.report.inventory.identity != inventory.identity
            && !(rotating_host_key && matches!(access.kind, Kind::Openwrt | Kind::Pfsense)))
    {
        return Ok(problem(409, Failure::Changed.message()));
    }
    let report = Report {
        kind: access.kind,
        inventory,
        plan: None,
        running: None,
        last,
    };
    let encrypted = crypt::encrypt(&access)?;
    let snapshot = serde_json::to_string(&report)?;
    let pin = &report.inventory.identity;
    let seen = now();
    let host = &access.host;
    let port = access.port;
    let saved = db::query!(
        "UPDATE targets SET label = {label}, port = {port}, access = {encrypted}, pin = {pin}, report = {snapshot}, seen = {seen}
         WHERE id = {id} AND access IS NOT NULL
         AND NOT EXISTS (SELECT 1 FROM targets WHERE id != {id} AND (pin = {pin} OR (host = {host} AND port = {port})))"
    ).update().await;
    match saved {
        Ok(1) => {}
        Ok(0) => return Ok(problem(409, "Adresse oder Gerät ist bereits eingerichtet.")),
        _ => return Ok(problem(503, Failure::Storage.message())),
    }
    device.label = label;
    device.port = port;
    device.access = encrypted;
    device.report = report;
    device.seen = seen;
    registry.revision = Uuid::new_v4();
    registry.config_revision = registry.revision;
    if let Some(page) = visit(&request) {
        return Ok(page
            .flash("notice", "Zugang geprüft und gespeichert.")
            .back()
            .into_response());
    }
    Ok(Json(json!({ "saved": true })).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expired_plans_refresh_open_dialogs_once_without_invalidating_settings() {
        let mut registry = Registry::default();
        let id = Uuid::new_v4().to_string();
        let plan = Uuid::new_v4();
        registry.appliances.insert(
            id.clone(),
            Appliance {
                id: id.clone(),
                label: String::new(),
                host: "firewall.lan".into(),
                port: 443,
                seen: 100,
                backup_at: None,
                access: String::new(),
                report: Report {
                    kind: Kind::Opnsense,
                    inventory: Inventory::new(
                        "opnsense",
                        "firewall",
                        Component::new("firmware", "OPNsense", "26.7.10"),
                    ),
                    plan: Some(plan),
                    running: None,
                    last: None,
                },
            },
        );
        let initial = registry.revision;
        let config = registry.config_revision;
        registry.expire_device_plans(1900);
        assert_eq!(registry.revision, initial);
        assert_eq!(registry.appliances[&id].report.plan, Some(plan));
        registry.expire_device_plans(1901);
        assert_eq!(registry.appliances[&id].report.plan, None);
        let expired = registry.revision;
        assert_ne!(expired, initial);
        registry.expire_device_plans(1902);
        assert_eq!(registry.revision, expired);
        assert_eq!(registry.config_revision, config);
    }
}
