use std::convert::Infallible;
use std::pin::Pin;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::server::conn::{http1, http2};
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::{TokioExecutor, TokioIo};
use laravel::db;
use laravel::testing::{TestResponse, prelude::*};
use openssl::pkey::PKey;
use openssl::ssl::{AlpnError, Ssl, SslContext, SslMethod, select_next_proto};
use openssl::x509::X509;
use serde_json::Value;
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{sleep, timeout};
use tokio_openssl::SslStream;
use tokio_tungstenite::{accept_async, tungstenite::Message};

use super::application;

const SECRET: &str = "device-access-secret";
const PASSWORD: &str = "only-for-this-backup";

// Exercise the real transport without contacting any external device.
struct Device {
    listener: TcpListener,
    context: SslContext,
    enrollment: Value,
}

impl Device {
    async fn new(kind: &str, user: &str) -> anyhow::Result<Self> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("device.pem");
        let identity = updater_link::Identity::load(&path)?;
        let pem = std::fs::read(path)?;
        let key = PKey::private_key_from_pem(&pem)?;
        let cert = X509::from_pem(&pem)?;
        let mut context = SslContext::builder(SslMethod::tls_server())?;
        context.set_private_key(&key)?;
        context.set_certificate(&cert)?;
        if kind == "opnsense" {
            context.set_alpn_select_callback(|_, offered| {
                select_next_proto(b"\x02h2", offered).ok_or(AlpnError::ALERT_FATAL)
            });
        }
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let enrollment = json!({"label":"Lab", "access":{
            "kind":kind, "host":"127.0.0.1", "port":listener.local_addr()?.port(),
            "username":user, "pin":identity.pin.to_string(), "secret":SECRET
        }});
        Ok(Self {
            listener,
            context: context.build(),
            enrollment,
        })
    }

    async fn accept(&self) -> anyhow::Result<SslStream<TcpStream>> {
        let (socket, _) = self.listener.accept().await?;
        let mut tls = SslStream::new(Ssl::new(&self.context)?, socket)?;
        Pin::new(&mut tls).accept().await?;
        Ok(tls)
    }

    async fn http(&self, reply: impl Fn(&Request<Incoming>) -> Value) -> anyhow::Result<()> {
        loop {
            let tls = self.accept().await?;
            let service = service_fn(|request| {
                let body = match reply(&request) {
                    Value::String(s) => s,
                    other => other.to_string(),
                };
                async { Ok::<_, Infallible>(Response::new(Full::new(Bytes::from(body)))) }
            });
            if self.enrollment["access"]["kind"] == "opnsense" {
                assert_eq!(tls.ssl().selected_alpn_protocol(), Some(b"h2".as_slice()));
                http2::Builder::new(TokioExecutor::new())
                    .serve_connection(TokioIo::new(tls), service)
                    .await?;
            } else {
                http1::Builder::new()
                    .serve_connection(TokioIo::new(tls), service)
                    .await?;
            }
        }
    }

    async fn dsm(
        &self,
        reply: impl Fn(&std::collections::BTreeMap<String, String>) -> Value,
    ) -> anyhow::Result<()> {
        loop {
            let tls = self.accept().await?;
            let service = service_fn(|request: Request<Incoming>| async {
                assert_eq!(request.method(), "POST");
                assert!(request.uri().query().is_none());
                assert_eq!(
                    request.headers()["content-type"],
                    "application/x-www-form-urlencoded"
                );
                let (parts, body) = request.into_parts();
                let bytes = body.collect().await?.to_bytes();
                let form: std::collections::BTreeMap<_, _> =
                    form_urlencoded::parse(&bytes).into_owned().collect();
                let auth = form["api"] == "SYNO.API.Auth";
                assert_eq!(
                    parts.uri.path(),
                    if auth {
                        "/webapi/auth.cgi"
                    } else {
                        "/webapi/entry.cgi"
                    }
                );
                let data = if auth && form["method"] == "login" {
                    assert_eq!(form["account"], "update user");
                    assert_eq!(form["passwd"], format!("{SECRET} +%&Ä"));
                    assert_eq!(form["enable_syno_token"], "yes");
                    assert!(!parts.headers.contains_key("x-syno-token"));
                    json!({"sid":"session+id", "synotoken":"nas-token"})
                } else {
                    assert_eq!(form["_sid"], "session+id");
                    assert_eq!(parts.headers["x-syno-token"], "nas-token");
                    assert!(!form.contains_key("passwd"));
                    if auth {
                        assert_eq!(form["method"], "logout");
                        json!({})
                    } else {
                        reply(&form)
                    }
                };
                let response = json!({"success":true,"data":data});
                Ok::<_, hyper::Error>(Response::new(Full::new(Bytes::from(response.to_string()))))
            });
            http1::Builder::new()
                .serve_connection(TokioIo::new(tls), service)
                .await?;
        }
    }

    async fn websocket(&self, mut reply: impl FnMut(&Value) -> Value) -> anyhow::Result<()> {
        let ha = self.enrollment["access"]["kind"] == "home_assistant";
        loop {
            let mut socket = accept_async(self.accept().await?).await?;
            if ha {
                socket
                    .send(Message::text(r#"{"type":"auth_required"}"#))
                    .await?;
            }
            while let Some(Ok(Message::Text(text))) = socket.next().await {
                let request: Value = serde_json::from_str(&text)?;
                let response = if request["type"] == "auth" {
                    assert_eq!(request["access_token"], SECRET);
                    json!({"type":"auth_ok"})
                } else if ha {
                    assert_eq!(request["type"], "supervisor/api");
                    let result = reply(&request);
                    if result.is_null() {
                        // Core stopped before it could return the update response.
                        break;
                    }
                    json!({"id":request["id"], "type":"result", "success":true, "result":result})
                } else {
                    assert_eq!(request["jsonrpc"], "2.0");
                    json!({"jsonrpc":"2.0", "id":request["id"], "result":reply(&request)})
                };
                socket.send(Message::text(response.to_string())).await?;
            }
        }
    }
}

struct Controller {
    app: Application,
    admin: TestResponse,
}

impl Controller {
    async fn new(app: Application) -> Self {
        let admin = app
            .post("/api/setup")
            .json(json!({"password":"first test password"}))
            .await;
        Self { app, admin }
    }

    async fn post(&self, url: &str, data: &Value) -> TestResponse {
        self.app
            .post(url)
            .with_cookies_from(&self.admin)
            .json(data)
            .await
    }

    async fn enroll(&self, device: &Device) -> String {
        let response = self.post("/api/appliances", &device.enrollment).await;
        response.assert_status(201);
        response.json()["id"].as_str().unwrap().to_owned()
    }

    async fn replace(&self, id: &str, data: &Value, revision: &Value) -> TestResponse {
        self.app
            .put(format!("/api/appliances/{id}"))
            .with_cookies_from(&self.admin)
            .header("X-Updater-Config", revision.as_str().unwrap())
            .json(data)
            .await
    }

    async fn get(&self, url: &str) -> Value {
        let response = self.app.get(url).with_cookies_from(&self.admin).await;
        response
            .assert_ok()
            .assert_dont_see(SECRET)
            .assert_dont_see(PASSWORD);
        response.json().clone()
    }

    async fn run(&self, url: &str, order: &Value) -> anyhow::Result<Value> {
        let queued = self.post(url, order).await;
        queued.assert_status(202);
        Ok(timeout(Duration::from_secs(60), async {
            loop {
                let mut fleet = self.get("/api/fleet").await;
                let report = &mut fleet["appliances"][0]["report"];
                if report["last"]["progress"]["job"]["id"] == queued.json()["job"] {
                    assert!(report["running"].is_null());
                    return report.take();
                }
                sleep(Duration::from_millis(100)).await;
            }
        })
        .await?)
    }
}

const XML: &str = "<opnsense><system><hostname>fw</hostname><domain>home</domain></system>\
    <revision><time>1767428232.42</time></revision><secret>firewall-password</secret></opnsense>";

#[laravel::test(app = application)]
async fn firewall_binds_the_plan_to_a_backup_and_checks_the_new_boot_and_sets(
    app: Application,
) -> anyhow::Result<()> {
    use std::cell::Cell;
    let c = Controller::new(app).await;
    let device = Device::new("opnsense", "api-key").await?;
    let installed = Cell::new(false);
    let downloads = Cell::new(0);
    let concurrent_edit = Cell::new(false);
    let server = device.http(|request| {
        assert!(request.headers()["authorization"].to_str().unwrap().starts_with("Basic "));
        if request.method() == "GET" {
            assert!(!request.headers().contains_key("content-type"));
        } else {
            assert_eq!(request.headers()["content-type"], "application/json");
        }
        let product = json!({"product_id":"opnsense", "product_version":if installed.get() {"26.7"} else {"26.1.12"}});
        match (request.method().as_str(), request.uri().path()) {
            ("GET","/api/core/firmware/running") => json!({"status":"ready"}),
            ("GET","/api/diagnostics/system/systemInformation") => json!({"name":"fw.home"}),
            ("GET","/api/diagnostics/system/systemTime") => {
                concurrent_edit.set(downloads.get() == 1);
                json!({
                    "config":"Sat Jan 3 8:17:12 UTC 2026",
                    "boottime":if installed.get() {"new boot"} else {"old boot"}
                })
            }
            ("GET","/api/core/firmware/status") => json!({"product":product}),
            ("POST","/api/core/firmware/status") => {
                let mut sets = json!({});
                for name in ["base", "kernel", "packages"] {
                    sets[name] = json!({"name":name, "reason":"upgrade", "old":"26.1", "new":"26.7", "repository":"OPNsense"});
                }
                json!({
                    "api_version":"2","connection":"ok","repository":"ok","status":"upgrade",
                    "product_id":"opnsense","product_target":"opnsense","product_version":"26.1.12",
                    "product":{"product_version":"26.1.12","product_check":{"last_check":"fresh"}},
                    "last_check":"fresh","status_reboot":"1","upgrade_major_version":"26.7",
                    "remove_packages":[],"downgrade_packages":[],"reinstall_packages":[],
                    "all_packages":[],"all_sets":sets
                })
            }
            ("GET","/api/core/backup/download/this") => {
                downloads.set(downloads.get() + 1);
                json!(XML)
            }
            ("GET","/api/core/backup/backups/this") => {
                let revision = if concurrent_edit.get() { "1767428232.43" } else { "1767428232.42" };
                json!({"items":[{"time":revision,"time_iso":"2026-01-03T08:17:12+00:00"}]})
            }
            ("POST","/api/core/firmware/upgrade") => {
                assert_eq!(downloads.get(), 2);
                assert!(!installed.replace(true));
                json!({"status":"ok","msg_uuid":"firmware-worker"})
            }
            ("GET","/api/core/firmware/upgradestatus") => json!({"status":"reboot"}),
            ("GET","/api/core/firmware/info") => json!({"product_version":"26.7","package":[
                {"name":"base","installed":"1","version":"26.7"},
                {"name":"kernel","installed":"1","version":"26.7"}
            ]}),
            other => panic!("unexpected firewall call: {other:?}"),
        }
    });
    let test = async {
        c.app
            .post("/api/appliances")
            .json(&device.enrollment)
            .await
            .assert_status(401);
        let id = c.enroll(&device).await;
        c.post("/api/appliances", &device.enrollment)
            .await
            .assert_status(409);
        let url = format!("/api/appliances/{id}/jobs");
        let download = format!("/api/appliances/{id}/backup");
        c.app.get(&download).await.assert_status(401);
        c.app
            .get(&download)
            .with_cookies_from(&c.admin)
            .await
            .assert_status(404);
        c.post(
            &format!("/api/targets/{id}/jobs"),
            &json!({"action":"scan"}),
        )
        .await
        .assert_status(404);
        let raced = c.run(&url, &json!({"action":"backup"})).await?;
        assert_eq!(raced["last"]["result"], "error");
        c.app
            .get(&download)
            .with_cookies_from(&c.admin)
            .await
            .assert_status(404);
        let scan = c.run(&url, &json!({"action":"scan"})).await?;
        assert_eq!(scan["last"]["result"], "success");
        assert!(scan["plan"].is_string());
        let order = json!({"action":"upgrade", "component":"firmware", "version":"26.7",
            "plan":scan["plan"], "confirmed":true, "major":true, "reboot":true, "allow_latest":true});
        for field in ["major", "reboot", "confirmed", "allow_latest"] {
            let mut invalid = order.clone();
            invalid[field] = json!(false);
            c.post(&url, &invalid).await.assert_status(409);
        }
        let result = c.run(&url, &order).await?;
        assert_eq!(result["last"]["result"], "success", "{result}");
        assert_eq!(result["inventory"]["components"][0]["installed"], "26.7");
        c.post(&url, &order).await.assert_status(409);
        let before = c.get("/api/fleet").await;
        let mut replacement = device.enrollment.clone();
        replacement["access"]["secret"] = json!("replacement-secret");
        c.replace(&id, &replacement, &before["config_revision"])
            .await
            .assert_ok();
        let after = c.get("/api/fleet").await;
        assert_eq!(
            after["appliances"][0]["backup_at"],
            before["appliances"][0]["backup_at"]
        );
        c.app
            .get(&download)
            .with_cookies_from(&c.admin)
            .await
            .assert_download("opnsense-config.xml")
            .assert_see("firewall-password");
        let stored: String = db::query!("SELECT access || backup || report FROM targets")
            .scalar()
            .await
            .unwrap()
            .unwrap();
        assert!(
            !stored.contains(SECRET)
                && !stored.contains("firewall-password")
                && !stored.contains("replacement-secret")
        );
        let history = c.get("/api/history").await;
        assert_eq!(history["runs"].as_array().unwrap().len(), 3);
        assert!(!history.to_string().contains("firewall-password"));
        c.app
            .delete(format!("/api/targets/{id}"))
            .with_cookies_from(&c.admin)
            .await
            .assert_ok();
        assert_eq!(c.get("/api/fleet").await["appliances"], json!([]));
        assert_eq!(c.get("/api/history").await["runs"], json!([]));
        c.app
            .get(&download)
            .with_cookies_from(&c.admin)
            .await
            .assert_status(404);
        Ok(())
    };
    tokio::select! { result = server => result, result = test => result }
}

#[laravel::test(app = application)]
async fn firewall_verifies_dependency_cleanup_even_without_a_product_version_change(
    app: Application,
) -> anyhow::Result<()> {
    use std::cell::Cell;
    let c = Controller::new(app).await;
    let device = Device::new("opnsense", "api-key").await?;
    let installed = Cell::new(false);
    let server = device.http(|request| {
        let version = "26.7.11";
        match (request.method().as_str(), request.uri().path()) {
            ("GET", "/api/core/firmware/running") => json!({"status":"ready"}),
            ("GET", "/api/diagnostics/system/systemInformation") => json!({"name":"fw.home"}),
            ("GET", "/api/diagnostics/system/systemTime") => json!({
                "config":"Sat Jan 3 8:17:12 UTC 2026","boottime":"same boot"
            }),
            ("GET", "/api/core/firmware/status") => json!({
                "product":{"product_id":"opnsense","product_version":version}
            }),
            ("POST", "/api/core/firmware/status") => {
                let name = if installed.get() { "unrelated" } else { "dependency" };
                json!({
                    "api_version":"2","connection":"ok","repository":"ok","status":"update",
                    "product_id":"opnsense","product_target":"opnsense","product_version":version,
                    "product":{"product_version":version,"product_check":{"last_check":"fresh"}},
                    "last_check":"fresh","status_reboot":"0",
                    "remove_packages":[],"downgrade_packages":[],"reinstall_packages":[],
                    "all_packages":{(name):{"name":name,"old":"1","new":"2","repository":"OPNsense","reason":"upgrade"}},
                    "all_sets":[]
                })
            }
            ("GET", "/api/core/firmware/info") => json!({
                "changelog":"x".repeat(350_000),
                "product_version":version, "package":[{
                    "name":"dependency","repository":"OPNsense","automatic":"1","provided":"1",
                    "version":if installed.get() {"2"} else {"1"},
                    "installed":if installed.get() {"0"} else {"1"}
                }]
            }),
            ("GET", "/api/core/backup/download/this") => json!(XML),
            ("GET", "/api/core/backup/backups/this") => json!({
                "items":[{"time":"1767428232.42","time_iso":"2026-01-03T08:17:12+00:00"}]
            }),
            ("POST", "/api/core/firmware/update") => {
                assert!(!installed.replace(true));
                json!({"status":"ok","msg_uuid":"firmware-worker"})
            }
            ("GET", "/api/core/firmware/upgradestatus") => json!({"status":"done"}),
            other => panic!("unexpected firewall call: {other:?}"),
        }
    });
    let test = async {
        let id = c.enroll(&device).await;
        let url = format!("/api/appliances/{id}/jobs");
        let scan = c.run(&url, &json!({"action":"scan"})).await?;
        let order = json!({"action":"upgrade","component":"firmware","version":"26.7.11",
            "plan":scan["plan"],"confirmed":true,"major":false,"reboot":false,"allow_latest":true});
        let result = c.run(&url, &order).await?;
        assert_eq!(result["last"]["result"], "success", "{result}");
        assert_eq!(
            result["inventory"]["components"][0]["changes"][0]["name"],
            "unrelated"
        );
        assert!(result["plan"].is_null());
        Ok(())
    };
    tokio::select! { result = server => result, result = test => result }
}

#[laravel::test(app = application)]
async fn home_assistant_requires_a_verified_full_backup_before_staging_and_reboot(
    app: Application,
) -> anyhow::Result<()> {
    let c = Controller::new(app).await;
    let device = Device::new("home_assistant", "").await?;
    let mut backup_name = Value::Null;
    let mut backups = 0;
    let mut staged = false;
    let mut rebooted = false;
    let mut editor_running = true;
    let server = device.websocket(|req| {
        let version = if rebooted { "17.3" } else { "17.2" };
        match (
            req["method"].as_str().unwrap(),
            req["endpoint"].as_str().unwrap(),
        ) {
            ("get", "/info") => json!({
                "machine_id":"lab", "channel":"stable", "state":"running",
                "supervisor":"2026.12.3", "homeassistant":"2026.12.2", "hassos":version
            }),
            ("get", "/core/info") => {
                json!({"version":"2026.12.2","version_latest":"2026.12.3","update_available":true})
            }
            ("get", "/supervisor/info") => json!({
                "healthy":true, "supported":true, "version":"2026.12.3",
                "version_latest":"2026.12.4","update_available":true
            }),
            ("get", "/os/info") => json!({
                "version":version,"version_latest":"17.3","update_available":!staged,
                "version_pending":if staged && !rebooted {Some("17.3")} else {None},
                "boot":if rebooted {"B"} else {"A"}
            }),
            ("get", "/addons") => json!({"addons":[{
                "name":"File editor", "slug":"core_configurator", "version":"5.8.0",
                "version_latest":"5.8.1", "update_available":true, "available":true,
                "detached":false, "system_managed":false,
                "state":if editor_running {"started"} else {"stopped"}
            }]}),
            ("post", "/reload_updates" | "/store/reload") => json!({}),
            ("post", "/backups/new/full") => {
                assert_eq!(req["data"]["password"], PASSWORD);
                assert_eq!(req["data"]["homeassistant_exclude_database"], false);
                assert_eq!(req["data"]["background"], false);
                backup_name = req["data"]["name"].clone();
                backups += 1;
                if backups == 5 {
                    editor_running = false;
                }
                json!({"slug":"backup1"})
            }
            ("get", "/backups/backup1/info") => json!({
                "type":"full", "name":backup_name, "slug":"backup1", "protected":backups > 1,
                "homeassistant":"2026.12.2", "supervisor_version":"2026.12.3",
                "homeassistant_exclude_database":false, "size_bytes":1024,
                "folders":match backups {
                    2 => json!(["share", "addons/local", "ssl"]),
                    4 => json!(["share", "apps/local", "ssl", "media"]),
                    _ => json!(["share", "addons/local", "ssl", "media"]),
                },
                "addons":[{"slug":"core_configurator","version":"5.8.0"}]
            }),
            ("post", "/os/update") => {
                assert_eq!(backups, 3);
                assert!(!staged);
                assert_eq!(req["data"], json!({"version":"17.3"}));
                staged = true;
                json!({})
            }
            ("post", "/host/reboot") => {
                assert!(staged && !rebooted);
                rebooted = true;
                json!({})
            }
            other => panic!("unexpected Supervisor call: {other:?}"),
        }
    });
    let test = async {
        let id = c.enroll(&device).await;
        let url = format!("/api/appliances/{id}/jobs");
        let scan = c.run(&url, &json!({"action":"scan"})).await?;
        let items = scan["inventory"]["components"].as_array().unwrap();
        assert_eq!(items.len(), 4);
        assert!(items.iter().all(|item| item["status"] == "ready"));
        let mut order = json!({
            "action":"upgrade", "component":"os", "version":"17.3", "plan":scan["plan"],
            "confirmed":true, "major":false, "reboot":true
        });
        c.post(&url, &order).await.assert_status(409);
        order["backup_password"] = json!(PASSWORD);
        for item in &items[2..] {
            let mut app = order.clone();
            app["component"] = item["id"].clone();
            app["version"] = item["latest"].clone();
            app["reboot"] = json!(false);
            c.post(&url, &app).await.assert_status(409);
        }
        let blocked = c.run(&url, &order).await?;
        assert_eq!(blocked["last"]["result"], "error");
        assert!(c.get("/api/fleet").await["appliances"][0]["backup_at"].is_null());
        assert!(
            blocked["last"]["detail"]
                .as_str()
                .unwrap()
                .contains("Sicherung")
        );
        assert!(blocked["plan"].is_null());
        let second = c.run(&url, &json!({"action":"scan"})).await?;
        c.post(&url, &order).await.assert_status(409);
        order["plan"] = second["plan"].clone();
        let incomplete = c.run(&url, &order).await?;
        assert_eq!(incomplete["last"]["result"], "error");
        assert_eq!(incomplete["last"]["detail"], blocked["last"]["detail"]);
        assert!(c.get("/api/fleet").await["appliances"][0]["backup_at"].is_null());
        let third = c.run(&url, &json!({"action":"scan"})).await?;
        order["plan"] = third["plan"].clone();
        let done = c.run(&url, &order).await?;
        assert_eq!(done["last"]["result"], "success", "{done}");
        assert_eq!(done["inventory"]["components"][1]["installed"], "17.3");
        assert_eq!(done["inventory"]["boot"], "B");
        assert!(c.get("/api/fleet").await["appliances"][0]["backup_at"].is_number());
        for password in [
            None,
            Some("short"),
            Some("🔐🔐🔐"),
            Some(" ends with space "),
        ] {
            c.post(
                &url,
                &json!({"action":"backup", "backup_password":password}),
            )
            .await
            .assert_status(409);
        }
        let saved = c
            .run(
                &url,
                &json!({"action":"backup", "backup_password":PASSWORD}),
            )
            .await?;
        assert_eq!(saved["last"]["result"], "success", "{saved}");
        assert_eq!(
            saved["last"]["progress"]["job"]["action"]["kind"],
            "appliance_backup"
        );
        // Supervisor can report a complete backup despite a failed App restart.
        let backup = json!({"action":"backup", "backup_password":PASSWORD});
        let outage = c.run(&url, &backup).await?;
        assert_eq!(outage["last"]["result"], "error", "{outage}");
        assert!(outage["last"]["detail"].as_str().unwrap().contains("Apps"));
        assert!(outage["plan"].is_null());
        // An App that was already stopped must not prevent a manual backup.
        let stopped = c.run(&url, &backup).await?;
        assert_eq!(stopped["last"]["result"], "success", "{stopped}");
        c.app
            .get(format!("/api/appliances/{id}/backup"))
            .with_cookies_from(&c.admin)
            .await
            .assert_status(404);
        let stored: String = db::query!("SELECT report FROM targets WHERE backup IS NULL")
            .scalar()
            .await
            .unwrap()
            .unwrap();
        assert!(!stored.contains(PASSWORD));
        let history = c.get("/api/history").await;
        assert_eq!(history["runs"].as_array().unwrap().len(), 9);
        assert!(!history.to_string().contains(PASSWORD));
        Ok(())
    };
    tokio::select! { result = server => result, result = test => result }
}

#[laravel::test(app = application)]
async fn home_assistant_refreshes_the_store_and_updates_one_component_at_a_time(
    app: Application,
) -> anyhow::Result<()> {
    let c = Controller::new(app).await;
    let device = Device::new("home_assistant", "").await?;
    let mut core = "2026.12.2";
    let mut supervisor = "2026.12.3";
    let mut editor = "5.8.0";
    let mut offered = editor;
    let mut backup_name = Value::Null;
    let mut backups = 0;
    let server = device.websocket(|req| {
        match (
            req["method"].as_str().unwrap(),
            req["endpoint"].as_str().unwrap(),
        ) {
            ("post", "/reload_updates") => json!({}),
            ("post", "/store/reload") => {
                offered = "5.8.1";
                json!({})
            }
            ("get", "/info") => json!({
                "machine_id":"lab", "channel":"stable", "state":"running",
                "supervisor":supervisor, "homeassistant":core, "hassos":"18.4"
            }),
            ("get", "/supervisor/info") => json!({
                "healthy":true, "supported":true, "version":supervisor,
                "version_latest":"2026.12.4", "update_available":supervisor != "2026.12.4"
            }),
            ("get", "/core/info") => json!({
                "version":core, "version_latest":"2026.12.3", "update_available":core != "2026.12.3"
            }),
            ("get", "/os/info") => json!({
                "version":"18.4", "version_latest":"18.4", "update_available":false,
                "version_pending":null, "boot":"A"
            }),
            ("get", "/addons") => json!({"addons":[{
                "slug":"core_configurator", "name":"File editor", "version":editor,
                "version_latest":offered, "update_available":editor != offered, "state":"started",
                "available":true, "detached":false, "system_managed":false
            }]}),
            ("post", "/backups/new/full") => {
                assert_eq!(req["data"]["password"], PASSWORD);
                backup_name = req["data"]["name"].clone();
                backups += 1;
                json!({"slug":"backup1"})
            }
            ("get", "/backups/backup1/info") => json!({
                "type":"full", "name":backup_name, "slug":"backup1", "protected":true,
                "homeassistant":core, "supervisor_version":supervisor,
                "homeassistant_exclude_database":false, "size_bytes":1024,
                "folders":["share", "apps/local", "ssl", "media"],
                "apps":[{"slug":"core_configurator","version":editor}]
            }),
            ("post", "/core/update") => {
                assert_eq!(backups, 1);
                assert_eq!(core, "2026.12.2");
                assert_eq!(req["data"], json!({"version":"2026.12.3", "backup":false}));
                core = "2026.12.3";
                Value::Null
            }
            ("post", "/supervisor/update") => {
                assert_eq!(backups, 2);
                assert_eq!(supervisor, "2026.12.3");
                assert_eq!(req["data"], json!({}));
                supervisor = "2026.12.4";
                json!({})
            }
            ("post", "/addons/core_configurator/update") => {
                assert_eq!(backups, 3);
                assert_eq!(editor, "5.8.0");
                assert_eq!(req["data"], json!({"backup":false}));
                editor = offered;
                json!({})
            }
            other => panic!("unexpected Supervisor call: {other:?}"),
        }
    });
    let test = async {
        let id = c.enroll(&device).await;
        let url = format!("/api/appliances/{id}/jobs");
        for (index, component, version) in [
            (0, "core", "2026.12.3"),
            (2, "supervisor", "2026.12.4"),
            (3, "app:core_configurator", "5.8.1"),
        ] {
            let scan = c.run(&url, &json!({"action":"scan"})).await?;
            assert_eq!(scan["inventory"]["components"][3]["latest"], "5.8.1");
            let mut order = json!({
                "action":"upgrade", "component":component, "version":version, "plan":scan["plan"],
                "confirmed":true, "major":false, "reboot":false, "backup_password":PASSWORD,
                "allow_latest":component == "core"
            });
            c.post(&url, &order).await.assert_status(409);
            order["allow_latest"] = json!(component != "core");
            let done = c.run(&url, &order).await?;
            assert_eq!(done["last"]["result"], "success", "{done}");
            assert_eq!(done["inventory"]["components"][index]["installed"], version);
            assert!(done["plan"].is_null());
            c.post(&url, &order).await.assert_status(409);
        }
        Ok(())
    };
    tokio::select! { result = server => result, result = test => result }
}

#[laravel::test(app = application)]
async fn truenas_rechecks_the_train_and_requires_a_new_boot_after_the_job(
    app: Application,
) -> anyhow::Result<()> {
    let c = Controller::new(app).await;
    let device = Device::new("truenas", "operator").await?;
    let mut installed = false;
    let mut booted = false;
    let server = device.websocket(|req| match req["method"].as_str().unwrap() {
        "auth.login_ex" => {
            assert_eq!(
                req["params"],
                json!([{"mechanism":"API_KEY_PLAIN","username":"operator","api_key":SECRET}])
            );
            json!({"response_type":"SUCCESS"})
        }
        "system.host_id" => json!("server-1"),
        "system.info" => json!({"license":null, "version":if booted {"25.10.8"} else {"25.10.7"}}),
        "system.reboot.info" => {
            json!({"boot_id":if booted {"boot-2"} else {"boot-1"}, "reboot_required_reasons":[]})
        }
        "update.status" => json!({"code":"NORMAL","status":{
            "current_version":{"train":"25.10","matches_profile":true},
            "new_version":{"version":"25.10.8","manifest":{"train":"25.10","version":"25.10.8"}}
        }}),
        "update.run" => {
            assert_eq!(
                req["params"],
                json!([{"train":"25.10","version":"25.10.8","reboot":true}])
            );
            assert!(!installed);
            installed = true;
            json!(42)
        }
        "core.get_jobs" => {
            assert_eq!(req["params"], json!([[["id", "=", 42]]]));
            assert!(installed);
            booted = true;
            json!([{"id":42,"method":"update.run","state":"SUCCESS"}])
        }
        other => panic!("unexpected TrueNAS call: {other}"),
    });
    let test = async {
        let id = c.enroll(&device).await;
        let url = format!("/api/appliances/{id}/jobs");
        let scan = c.run(&url, &json!({"action":"scan"})).await?;
        let mut order = json!({"action":"upgrade","component":"system","version":"25.10.8",
            "plan":scan["plan"],"confirmed":true,"reboot":false,"major":false});
        c.post(&url, &order).await.assert_status(409);
        order["reboot"] = json!(true);
        let done = c.run(&url, &order).await?;
        assert_eq!(done["last"]["result"], "success");
        assert_eq!(done["inventory"]["boot"], "boot-2");
        assert_eq!(done["inventory"]["components"][0]["installed"], "25.10.8");
        Ok(())
    };
    tokio::select! { result = server => result, result = test => result }
}

#[laravel::test(app = application)]
async fn replacing_credentials_checks_identity_and_invalidates_only_the_open_plan(
    app: Application,
) -> anyhow::Result<()> {
    use std::cell::Cell;
    const NEW: &str = "replacement-key";
    let c = Controller::new(app).await;
    let device = Device::new("truenas", "operator").await?;
    let host = Cell::new("nas-1");
    let rotated = Cell::new(false);
    let server = device.websocket(|req| match req["method"].as_str().unwrap() {
        "auth.login_ex" => {
            let key = req["params"][0]["api_key"].as_str().unwrap();
            if rotated.get() {
                assert_eq!(key, NEW);
            }
            match key {
                SECRET | NEW => json!({"response_type":"SUCCESS"}),
                _ => json!({"response_type":"AUTH_ERR"}),
            }
        }
        "system.host_id" => json!(host.get()),
        "system.info" => json!({"license":null, "version":"25.10.8"}),
        "system.reboot.info" => json!({"boot_id":"first", "reboot_required_reasons":[]}),
        "update.status" => json!({"code":"NORMAL","status":{
            "current_version":{"train":"25.10","matches_profile":true},
            "new_version":{"version":"25.10.10","manifest":{"train":"25.10","version":"25.10.10"}}
        }}),
        other => panic!("unexpected TrueNAS call: {other}"),
    });
    let test = async {
        let id = c.enroll(&device).await;
        let url = format!("/api/appliances/{id}");
        let jobs = format!("{url}/jobs");
        let first = c.run(&jobs, &json!({"action":"scan"})).await?;
        assert!(first["plan"].is_string());
        let before = c.get("/api/fleet").await;
        let revision = &before["config_revision"];
        let mut edit = device.enrollment.clone();
        edit["label"] = json!("Storage");
        edit["access"]["secret"] = json!("invalid");
        c.app.put(&url).json(&edit).await.assert_status(401);
        c.app
            .put(&url)
            .with_cookies_from(&c.admin)
            .json(&edit)
            .await
            .assert_status(409);
        c.replace(&id, &edit, revision).await.assert_status(422);
        edit["access"]["secret"] = json!(NEW);
        host.set("another-nas");
        c.replace(&id, &edit, revision)
            .await
            .assert_status(409)
            .assert_dont_see(NEW);
        host.set("nas-1");
        let mut moved = edit.clone();
        moved["access"]["host"] = json!("localhost");
        c.replace(&id, &moved, revision).await.assert_status(409);
        assert_eq!(
            c.get("/api/fleet").await["appliances"],
            before["appliances"]
        );
        c.replace(&id, &edit, revision)
            .await
            .assert_ok()
            .assert_dont_see(NEW);
        rotated.set(true);
        c.replace(&id, &device.enrollment, revision)
            .await
            .assert_status(409);
        let after = c.get("/api/fleet").await;
        assert!(!after.to_string().contains(NEW));
        assert_ne!(after["config_revision"], *revision);
        let updated = &after["appliances"][0];
        assert_eq!(updated["id"], id);
        assert_eq!(updated["label"], "Storage");
        assert_eq!(updated["report"]["last"], first["last"]);
        assert!(updated["report"]["plan"].is_null());
        let scan = c.run(&jobs, &json!({"action":"scan"})).await?;
        assert_eq!(scan["last"]["result"], "success");
        assert_ne!(scan["plan"], first["plan"]);
        assert_eq!(
            c.get("/api/history").await["runs"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        Ok(())
    };
    tokio::select! { result = server => result, result = test => result }
}

#[laravel::test(app = application)]
async fn a_reset_during_reboot_is_not_a_certificate_mismatch(
    app: Application,
) -> anyhow::Result<()> {
    let c = Controller::new(app).await;
    let mut device = Device::new("truenas", "operator").await?;
    let (response, ()) = tokio::join!(c.post("/api/appliances", &device.enrollment), async {
        drop(device.listener.accept().await.unwrap());
    });
    response.assert_status(422).assert_dont_see(SECRET);
    assert_eq!(
        response.json()["message"],
        "Gerät nicht erreichbar. Prüfe Adresse, Port und Netzwerk."
    );

    device.enrollment["access"]["pin"] = json!("");
    let (response, handshake) = tokio::join!(
        c.post("/api/appliances", &device.enrollment),
        device.accept()
    );
    assert!(handshake.is_err());
    response.assert_status(422).assert_dont_see(SECRET);
    assert_eq!(
        response.json()["message"],
        "Zertifikat oder Fingerabdruck stimmt nicht. Prüfe das Gerät."
    );
    assert_eq!(c.get("/api/fleet").await["appliances"], json!([]));
    Ok(())
}

#[laravel::test(app = application)]
async fn a_wrong_certificate_never_receives_the_api_key(app: Application) -> anyhow::Result<()> {
    use tokio::io::AsyncReadExt;
    let c = Controller::new(app).await;
    let mut device = Device::new("unraid", "").await?;
    device.enrollment["access"]["pin"] = json!("ab".repeat(32));
    let (response, tls) = tokio::join!(
        c.post("/api/appliances", &device.enrollment),
        device.accept()
    );
    response.assert_status(422).assert_dont_see(SECRET);
    let mut bytes = Vec::new();
    let _ = tls?.read_to_end(&mut bytes).await;
    assert!(bytes.is_empty());
    assert_eq!(c.get("/api/fleet").await["appliances"], json!([]));
    Ok(())
}

#[laravel::test(app = application)]
async fn check_only_unraid_has_no_install_or_backup_route(app: Application) -> anyhow::Result<()> {
    use std::cell::Cell;
    let c = Controller::new(app).await;
    let device = Device::new("unraid", "").await?;
    let uuid = Cell::new(uuid::Uuid::new_v4());
    let server = device.http(|req| {
        assert_eq!(req.uri().path(), "/graphql");
        assert_eq!(req.headers()["x-api-key"], SECRET);
        json!({"data":{"info":{"system":{"uuid":uuid.get()},"versions":{"core":{"unraid":"7.3.0"}}}}})
    });
    let test = async {
        let id = c.enroll(&device).await;
        let url = format!("/api/appliances/{id}/jobs");
        let snapshot = c.get("/api/fleet").await;
        assert_eq!(snapshot["targets"], json!([]));
        assert!(!snapshot.to_string().contains(&uuid.get().to_string()));
        uuid.set(uuid::Uuid::nil());
        c.replace(&id, &device.enrollment, &snapshot["config_revision"])
            .await
            .assert_status(422);
        uuid.set(uuid::Uuid::new_v4());
        c.replace(&id, &device.enrollment, &snapshot["config_revision"])
            .await
            .assert_status(409);
        assert_eq!(
            c.get("/api/fleet").await["appliances"],
            snapshot["appliances"]
        );
        assert_eq!(
            snapshot["appliances"][0]["report"]["inventory"]["components"][0]["installed"],
            "7.3.0"
        );
        c.post(&url, &json!({"action":"backup"}))
            .await
            .assert_status(409);
        c.post(
            &url,
            &json!({"action":"upgrade", "component":"system", "version":"7.4.0",
            "plan":uuid::Uuid::new_v4(), "confirmed":true, "major":false, "reboot":true}),
        )
        .await
        .assert_status(409);
        c.post(&url, &json!({"action":"scan", "command":"ignored"}))
            .await
            .assert_status(422);
        Ok(())
    };
    tokio::select! { result = server => result, result = test => result }
}

#[laravel::test(app = application)]
async fn dsm_separates_download_and_install_and_checks_the_actual_reboot(
    app: Application,
) -> anyhow::Result<()> {
    use std::cell::Cell;
    const FROM: &str = "DSM 7.3.2-86009 Update 5";
    const TO: &str = "DSM 7.4.1-90080 Update 1";
    let c = Controller::new(app).await;
    let mut device = Device::new("dsm_https", "update user").await?;
    device.enrollment["access"]["secret"] = json!(format!("{SECRET} +%&Ä"));
    let staged = Cell::new(true);
    let interrupted = Cell::new(false);
    let warning = Cell::new(true);
    let installed = Cell::new(false);
    let rebooted = Cell::new(false);
    let changed = Cell::new(false);
    let server = device.dsm(|form| {
        match (form["api"].as_str(), form["method"].as_str(), form["version"].as_str()) {
            ("SYNO.Core.System","info","1") => json!({
                "serial":"TEST-SERIAL","firmware_ver":if installed.get() {TO} else {FROM}
            }),
            ("SYNO.Core.Upgrade.Server","check","3") if installed.get() => {
                json!({"update":{"available":false},"promotion":{"available":false}})
            }
            ("SYNO.Core.Upgrade.Server","check","3") => json!({
                "promotion":{"available":true},
                "update":{
                    "available":true,"type":"system","reboot":"now","rss_result":"success","version":TO,
                    "version_details":{"major":7,"minor":4,"micro":1,"buildnumber":90080,"nano":1,"os_name":"DSM"}
                }
            }),
            ("SYNO.Core.Upgrade","basic_status","1") if staged.get() && interrupted.replace(false) => Value::Null,
            ("SYNO.Core.Upgrade","basic_status","1") if staged.get() => json!({
                "status":"ready_upgrade","target":"update","allow_upgrade":true,
                "patch_info":{"upgradetype":"dsm","reboot":"now","changed":changed.get()}
            }),
            ("SYNO.Core.Upgrade","basic_status","1") => json!({"status":"none","allow_upgrade":true}),
            ("SYNO.Core.Upgrade.Server.Download","progress","2") => json!({"status":"none"}),
            ("SYNO.Core.Upgrade.Server.Download","start","2") => {
                assert_eq!(form["target"], "\"update\"");
                assert!(!staged.replace(true));
                json!({})
            }
            ("SYNO.Core.Upgrade","status","1") => {
                assert_eq!(form["feasibility_check"], "true");
                json!({"check_type":"none"})
            }
            ("SYNO.Core.Upgrade.PreCheck","start","2") => {
                assert_eq!(form["type"], "\"server\"");
                json!({"precheck":false, "eulacheck":warning.get()})
            }
            ("SYNO.DSM.Info","getinfo","2") => {
                // First login after the install already reports TO, but it has not rebooted.
                let booted = installed.get() && rebooted.replace(true);
                json!({"uptime":if booted {15} else {30000}})
            }
            ("SYNO.Core.Upgrade","start","1") => {
                assert_eq!(form["type"], "\"server\"");
                assert_eq!(form["force"], "false");
                assert!(!warning.get() && !changed.get() && staged.replace(false));
                assert!(!installed.replace(true));
                json!({})
            }
            other => panic!("unexpected DSM call: {other:?}"),
        }
    });
    let test = async {
        let id = c.enroll(&device).await;
        let url = format!("/api/appliances/{id}/jobs");
        let scan = json!({"action":"scan"});
        let foreign = c.run(&url, &scan).await?;
        assert_eq!(foreign["inventory"]["components"][0]["status"], "blocked");
        assert!(foreign["plan"].is_null());
        staged.set(false);
        let offer = c.run(&url, &scan).await?;
        assert_eq!(offer["inventory"]["components"][0]["status"], "download");
        let download = json!({"action":"download","plan":offer["plan"],"version":TO});
        let mut order = json!({"action":"upgrade","component":"system","plan":offer["plan"],
            "confirmed":true,"version":TO,"staged_version":TO,"backup_confirmed":true,"allow_staged":true,
            "major":true,"reboot":true});
        c.post(&url, &order).await.assert_status(409);
        let ready = c.run(&url, &download).await?;
        assert_eq!(ready["last"]["result"], "success", "{ready}");
        assert_eq!(ready["inventory"]["components"][0]["status"], "ready");
        assert!(!installed.get());
        c.post(&url, &download).await.assert_status(409);
        c.post(&url, &order).await.assert_status(409);
        order["plan"] = ready["plan"].clone();
        for (field, value) in [
            ("backup_confirmed", json!(false)),
            ("allow_staged", json!(false)),
            ("allow_latest", json!(true)),
            ("reboot", json!(false)),
            ("major", json!(false)),
            ("staged_version", json!(FROM)),
            ("staged_version", Value::Null),
        ] {
            let mut invalid = order.clone();
            invalid[field] = value;
            c.post(&url, &invalid).await.assert_status(409);
        }
        // A confirmed start survives a failed follow-up request. A rescan
        // must not download again or reuse either prior approval.
        staged.set(false);
        let fresh = c.run(&url, &scan).await?;
        assert_eq!(fresh["inventory"]["components"][0]["status"], "download");
        let again = json!({"action":"download", "plan":fresh["plan"], "version":TO});
        interrupted.set(true);
        let lost = c.run(&url, &again).await?;
        assert_eq!(lost["last"]["result"], "error");
        assert_eq!(lost["inventory"]["components"][0]["status"], "downloading");
        assert!(lost["plan"].is_null());
        c.post(&url, &again).await.assert_status(409);
        c.post(&url, &order).await.assert_status(409);
        let resumed = c.run(&url, &scan).await?;
        assert_eq!(resumed["inventory"]["components"][0]["status"], "ready");
        order["plan"] = resumed["plan"].clone();
        changed.set(true);
        assert_eq!(c.run(&url, &order).await?["last"]["result"], "error");
        changed.set(false);
        order["plan"] = c.run(&url, &scan).await?["plan"].take();
        assert_eq!(c.run(&url, &order).await?["last"]["result"], "error");
        assert!(!installed.get());
        warning.set(false);
        order["plan"] = c.run(&url, &scan).await?["plan"].take();
        let result = c.run(&url, &order).await?;
        assert_eq!(result["last"]["result"], "success", "{result}");
        assert!(rebooted.get());
        assert_eq!(result["inventory"]["components"][0]["installed"], TO);
        c.post(&url, &order).await.assert_status(409);
        let current = c.run(&url, &scan).await?;
        assert_eq!(current["inventory"]["components"][0]["status"], "current");
        assert!(current["plan"].is_null());
        let json = c.get("/api/history").await.to_string();
        assert!(!json.contains("session+id") && !json.contains("nas-token"));
        Ok(())
    };
    tokio::select! { result = server => result, result = test => result }
}

#[laravel::test(app = application)]
async fn failed_history_commit_keeps_the_device_locked_without_a_new_approval(
    app: Application,
) -> anyhow::Result<()> {
    let c = Controller::new(app).await;
    let device = Device::new("opnsense", "api-key").await?;
    let server = device.http(|request| match request.uri().path() {
        "/api/core/firmware/running" => json!({"status":"ready"}),
        "/api/diagnostics/system/systemInformation" => json!({"name":"fw.home"}),
        "/api/diagnostics/system/systemTime" => json!({"boottime":"old boot"}),
        "/api/core/firmware/status" if request.method() == "GET" => {
            json!({"product":{"product_id":"opnsense","product_version":"26.7.10"}})
        }
        "/api/core/firmware/status" => json!({
            "api_version":"2","connection":"ok","repository":"ok","status":"update",
            "product_id":"opnsense","product_target":"opnsense","product_version":"26.7.10",
            "product":{"product_version":"26.7.10","product_check":{"last_check":"fresh"}},
            "last_check":"fresh","status_reboot":"0",
            "remove_packages":[],"downgrade_packages":[],"reinstall_packages":[],
            "all_packages":{"opnsense":{"name":"opnsense","reason":"upgrade",
                "repository":"OPNsense","old":"26.7.10","new":"26.7.11"}}, "all_sets":[]
        }),
        other => panic!("unexpected firewall call: {other}"),
    });
    let test = async {
        let id = c.enroll(&device).await;
        let url = format!("/api/appliances/{id}/jobs");
        db::query!("CREATE TRIGGER reject_run BEFORE INSERT ON runs BEGIN SELECT RAISE(ABORT, 'no space'); END")
            .statement().await.unwrap();
        let order = json!({"action":"scan"});
        c.post(&url, &order).await.assert_status(202);
        timeout(Duration::from_secs(5), async {
            loop {
                let fleet = c.get("/api/fleet").await;
                let report = &fleet["appliances"][0]["report"];
                assert!(report["plan"].is_null());
                assert!(report["last"].is_null());
                if report["running"]["step"]
                    .as_str()
                    .unwrap()
                    .starts_with("Speichern fehlgeschlagen")
                {
                    break;
                }
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await?;
        let stored: String = db::query!("SELECT report FROM targets")
            .scalar()
            .await
            .unwrap()
            .unwrap();
        assert!(serde_json::from_str::<Value>(&stored)?["running"].is_object());
        c.post(&url, &order).await.assert_status(409);
        c.app
            .delete(format!("/api/targets/{id}"))
            .with_cookies_from(&c.admin)
            .await
            .assert_status(409);
        assert_eq!(c.get("/api/history").await["runs"], json!([]));
        Ok(())
    };
    tokio::select! { result = server => result, result = test => result }
}
