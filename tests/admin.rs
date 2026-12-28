use laravel::testing::prelude::*;

#[path = "admin/appliances.rs"]
mod appliances;

fn application() -> Application {
    application_with_language("de_DE.UTF-8")
}

fn german_application() -> Application {
    application_with_language("de")
}

fn application_with_language(language: &str) -> Application {
    let root = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(
        concat!(env!("CARGO_MANIFEST_DIR"), "/resources"),
        root.path().join("resources"),
    )
    .unwrap();
    for path in ["storage", "dist", "agent"] {
        std::fs::create_dir(root.path().join(path)).unwrap();
    }
    for name in [
        "updater-agent",
        "updater-agent-amd64",
        "updater-agent-arm64",
        "updater-agent-armhf",
    ] {
        std::fs::write(root.path().join("dist").join(name), name).unwrap();
    }
    std::fs::write(root.path().join("dist/agent-version"), "0.10.0\n").unwrap();
    std::fs::write(root.path().join("agent/install.sh"), "installer").unwrap();
    app::configure()
        .for_testing(root.path())
        .with_services(move |app| {
            app.instance(root);
        })
        .with_envs([
            ("LANG", language),
            ("DB_CONNECTION", "sqlite"),
            ("DATABASE_URL", "sqlite::memory:"),
            ("SESSION_DRIVER", "database"),
            ("CACHE_STORE", "database"),
            ("BCRYPT_ROUNDS", "4"),
        ])
        .refresh_database()
        .create()
}

#[laravel::test(app = application)]
async fn web_login_checks_confirmation_and_revokes_page_access_on_logout(app: Application) {
    for path in [
        "/",
        "/docker",
        "/inventar",
        "/jobs",
        "/einstellungen",
        "/verlauf",
    ] {
        app.get(path).await.assert_redirect_to("/anmelden");
    }
    let login = app.get("/anmelden").await;
    login
        .assert_ok()
        .assert_see(r#"<html lang="en">"#)
        .assert_header("x-frame-options", "DENY")
        .assert_inertia()
        .component("Login")
        .equals("setup", true)
        .missing("fleet");

    let password = "first test password";
    let bad = app
        .post("/einrichten")
        .header("X-Inertia", "true")
        .with_cookies_from(&login)
        .from("/anmelden")
        .json(json!({"password": password, "password_confirmation": "wrong"}))
        .await;
    bad.assert_redirect_to("/anmelden");
    let retry = app.get("/anmelden").with_cookies_from(&bad).await;
    retry
        .assert_inertia()
        .equals("setup", true)
        .has("errors.password")
        .missing("password");
    let signed_in = app
        .post("/einrichten")
        .header("X-Inertia", "true")
        .with_cookies_from(&retry)
        .json(json!({"password": password, "password_confirmation": password}))
        .await;
    signed_in.assert_redirect_to("/");
    let logged_out = app
        .post("/abmelden")
        .header("X-Inertia", "true")
        .with_cookies_from(&signed_in)
        .await;
    logged_out.assert_redirect_to("/anmelden");
    app.get("/docker")
        .with_cookies_from(&signed_in)
        .await
        .assert_redirect_to("/anmelden");
    let restored = app
        .get("/anmelden")
        .header("X-Inertia", "true")
        .with_cookies_from(&logged_out)
        .await;
    restored
        .assert_header("cache-control", "no-store")
        .assert_json(json!({"component": "Login", "clearHistory": true}))
        .assert_inertia()
        .missing("fleet");
    app.post("/anmelden")
        .header("X-Inertia", "true")
        .with_cookies_from(&restored)
        .json(json!({"password": password}))
        .await
        .assert_redirect_to("/");
}

#[laravel::test(app = german_application)]
async fn pages_expose_the_right_snapshot_and_only_reload_changes(app: Application) {
    let admin = app
        .post("/api/setup")
        .json(json!({"password": "first test password"}))
        .await;
    for (url, name) in [
        ("/", "Overview"),
        ("/systeme/test/laeufe", "Overview"),
        ("/docker", "Docker"),
        ("/docker/test/edge", "Docker"),
        ("/inventar", "Inventory"),
        ("/einstellungen", "Settings"),
        ("/jobs", "Jobs"),
        ("/verlauf", "History"),
    ] {
        let response = app.get(url).with_cookies_from(&admin).await;
        response.assert_see(r#"<html lang="de">"#);
        let page = response.assert_ok().assert_inertia();
        page.component(name)
            .has("fleet.central.version")
            .has_count("fleet.targets", 0)
            .missing("admin");
        match url {
            "/" => {
                page.has_count("activity", 0).missing("runs");
            }
            "/systeme/test/laeufe" => {
                page.equals("system", "test")
                    .equals("tab", "laeufe")
                    .has_count("runs", 0);
            }
            "/docker/test/edge" => {
                page.equals("system", "test").equals("project", "edge");
            }
            "/verlauf" => {
                page.has_count("runs", 0);
            }
            _ => {}
        }
    }
    let snapshot = app.get("/api/fleet").with_cookies_from(&admin).await;
    let data = snapshot.json();
    let revision = data["revision"].as_str().unwrap();
    let poll = || {
        app.get("/")
            .with_cookies_from(&admin)
            .header("X-Inertia", "true")
            .header("X-Inertia-Partial-Component", "Overview")
            .header("X-Inertia-Partial-Data", "fleet,activity")
            .header("X-Updater-Revision", revision)
    };
    poll()
        .await
        .assert_inertia()
        .missing("fleet")
        .missing("activity");
    app.get("/verlauf")
        .with_cookies_from(&admin)
        .header("X-Inertia", "true")
        .header("X-Inertia-Partial-Component", "History")
        .header("X-Inertia-Partial-Data", "fleet,runs")
        .header("X-Updater-Revision", revision)
        .header("X-Updater-Oldest-Run", "1")
        .await
        .assert_inertia()
        .missing("fleet")
        .has_count("runs", 0);
    let saved = app
        .post("/automatisierung")
        .with_cookies_from(&admin)
        .header("X-Inertia", "true")
        .header(
            "X-Updater-Config",
            data["config_revision"].as_str().unwrap(),
        )
        .from("/einstellungen")
        .json(json!({"action": "settings", "allow_major": true}))
        .await;
    saved.assert_redirect_to("/einstellungen");
    app.get("/einstellungen")
        .with_cookies_from(&saved)
        .await
        .assert_inertia()
        .has_flash("notice")
        .equals("fleet.automation.allow_major", true);
    poll().await.assert_inertia().has("fleet").has("activity");
}

#[laravel::test(app = application)]
async fn stale_web_forms_cannot_restore_major_updates_or_approve_different_apt_hooks(
    app: Application,
) {
    let admin = app
        .post("/api/setup")
        .json(json!({"password": "first test password"}))
        .await;
    let snapshot = app.get("/api/fleet").with_cookies_from(&admin).await;
    let data = snapshot.json();
    let revision = data["config_revision"].as_str().unwrap();
    let old_policy = &data["automation"]["apt"];
    app.post("/api/automation")
        .with_cookies_from(&admin)
        .json(json!({
            "action": "settings", "allow_major": false,
            "apt": { "allow_removals": true, "autoremove": false, "autoclean": false }
        }))
        .await
        .assert_ok();

    for (url, body, text) in [
        (
            "/automatisierung",
            json!({"action": "settings", "allow_major": true, "apt": old_policy}),
            "Die Konfiguration wurde inzwischen geändert. Prüfe den neuen Stand, bevor du fortfährst.",
        ),
        (
            "/systeme/test/auftraege",
            json!({"action": "upgrade", "apt": old_policy, "plan": "test"}),
            "Die APT-Einstellungen haben sich geändert. Prüfe das Update erneut.",
        ),
    ] {
        let response = app
            .post(url)
            .with_cookies_from(&admin)
            .header("X-Inertia", "true")
            .header("X-Updater-Config", revision)
            .from("/")
            .json(body)
            .await;
        response.assert_redirect_to("/");
        app.get("/")
            .with_cookies_from(&response)
            .await
            .assert_inertia()
            .equals("errors.action", text)
            .equals("fleet.automation.allow_major", false)
            .equals("fleet.automation.apt.autoremove", false);
    }
}

#[laravel::test(app = application)]
async fn web_forms_return_errors_to_the_originating_page_without_stack_content(app: Application) {
    let admin = app
        .post("/api/setup")
        .json(json!({"password": "first test password"}))
        .await;
    for (path, data, field) in [
        (
            "/systeme",
            json!({"host":"bad host","pin":"bad","port":9443}),
            "host",
        ),
        (
            "/systeme/test/auftraege",
            json!({"action":"scan"}),
            "action",
        ),
        (
            "/systeme/test/stacks",
            json!({"project":"!", "compose":"bad", "env":"TOKEN=sensitive-value"}),
            "project",
        ),
        ("/automatisierung", json!({"action":"unknown"}), "action"),
    ] {
        let failed = app
            .post(path)
            .with_cookies_from(&admin)
            .header("X-Inertia", "true")
            .from("/docker")
            .json(data)
            .await;
        failed.assert_redirect_to("/docker");
        app.get("/docker")
            .header("X-Inertia", "true")
            .with_cookies_from(&failed)
            .await
            .assert_dont_see("sensitive-value")
            .assert_inertia()
            .has(&format!("errors.{field}"));
    }
}

#[laravel::test(app = application)]
async fn installer_and_architecture_downloads_match_the_fleet(app: Application) {
    for name in [
        "install.sh",
        "updater-agent",
        "updater-agent-amd64",
        "updater-agent-arm64",
        "updater-agent-armhf",
    ] {
        app.get(format!("/download/{name}"))
            .await
            .assert_ok()
            .assert_download(name)
            .assert_see(if name == "install.sh" {
                "installer"
            } else {
                name
            });
    }
    let signed_in = app
        .post("/api/setup")
        .json(json!({"password": "first test password"}))
        .await;
    app.get("/api/fleet")
        .with_cookies_from(&signed_in)
        .await
        .assert_json(json!({
            "central": {
                "binary": updater_link::checksum(b"updater-agent"),
                "installer": updater_link::checksum(b"installer")
            }
        }));
}

async fn connect_guest(
    app: &Application,
    admin: &laravel::testing::TestResponse,
    report: &updater_link::Report,
) -> anyhow::Result<(String, updater_link::Channel)> {
    use std::time::Duration;
    use tokio::net::TcpListener;
    use tokio::time::timeout;
    use updater_link::{Command, Event, Identity};

    let fleet = app.get("/api/fleet").with_cookies_from(admin).await;
    let pin = fleet.json()["central"]["pin"].as_str().unwrap().parse()?;
    let dir = tempfile::tempdir()?;
    let agent = Identity::load(&dir.path().join("guest.pem"))?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let enroll = app
        .post("/api/targets")
        .with_cookies_from(admin)
        .json(json!({"host":"127.0.0.1", "port":port, "pin":agent.pin.to_string()}));
    let connect = async {
        let (socket, _) = listener.accept().await?;
        let mut channel = agent.accept(socket, pin).await?;
        channel
            .send(&Event::State(Box::new(report.clone())))
            .await?;
        assert!(matches!(channel.receive().await?, Command::Ping));
        anyhow::Ok(channel)
    };
    let (response, channel) = timeout(Duration::from_secs(5), async {
        tokio::join!(async { enroll.await }, connect)
    })
    .await?;
    response.assert_status(201);
    let id = response.json()["id"].as_str().unwrap().to_owned();
    Ok((format!("/api/targets/{id}/jobs"), channel?))
}

#[laravel::test(app = application)]
async fn a_legacy_guest_can_still_scan_but_cannot_receive_an_update(
    app: Application,
) -> anyhow::Result<()> {
    use updater_link::{Action, Command, checksum};

    let admin = app
        .post("/api/setup")
        .json(json!({"password": "first test password"}))
        .await;
    let report = serde_json::from_value(json!({
        "hostname":"lab", "os":"Debian", "arch":"x86_64", "version":"0.5.0",
        "reboot_required":false, "state":{"pending_ack":false}
    }))?;
    let (url, mut channel) = connect_guest(&app, &admin, &report).await?;
    let digest = checksum(b"updater-agent-amd64");
    app.post(&url)
        .with_cookies_from(&admin)
        .json(json!({"action":"agent_update", "plan":digest}))
        .await
        .assert_status(409);
    app.post(&url)
        .with_cookies_from(&admin)
        .json(json!({"action":"scan"}))
        .await
        .assert_status(202);
    assert!(matches!(channel.receive().await?, Command::Run(job) if job.action == Action::Scan));
    Ok(())
}

#[laravel::test(app = application)]
async fn agent_update_requires_approval_and_delivers_the_signed_guest_build(
    app: Application,
) -> anyhow::Result<()> {
    use std::time::Duration;
    use tokio::time::timeout;
    use updater_link::{
        Action, Command, Event, Outcome, Progress, Report, ResultCode, checksum, now,
    };

    let admin = app
        .post("/api/setup")
        .json(json!({"password": "first test password"}))
        .await;
    let mut report: Report = serde_json::from_value(json!({
        "hostname":"lab", "os":"Debian", "arch":"arm", "version":"0.9.9",
        "self_update":true, "reboot_required":false, "state":{"pending_ack":false}
    }))?;
    let (url, mut channel) = connect_guest(&app, &admin, &report).await?;
    let fleet = || app.get("/api/fleet").with_cookies_from(&admin);
    let bytes = b"updater-agent-armhf";
    let digest = checksum(bytes);
    let offer = &fleet().await.json()["targets"][0]["agent_update"];
    assert_eq!(offer["version"], "0.10.0");
    assert_eq!(offer["sha256"], digest);
    let approval = |plan: &str| {
        app.post(&url)
            .json(json!({"action":"agent_update", "plan":plan}))
    };
    approval(&digest).await.assert_status(401);
    approval("stale")
        .with_cookies_from(&admin)
        .await
        .assert_status(409);
    let queued = approval(&digest).with_cookies_from(&admin).await;
    queued.assert_status(202);
    let Command::Run(job) = timeout(Duration::from_secs(3), channel.receive()).await?? else {
        panic!("expected approved job")
    };
    assert_eq!(job.id.to_string(), queued.json()["job"]);
    let Action::AgentUpdate(update) = &job.action else {
        panic!("expected agent update")
    };
    report.state.running = Some(Progress {
        job: job.clone(),
        started: now(),
        step: "Receiving".into(),
    });
    channel
        .send(&Event::State(Box::new(report.clone())))
        .await?;
    let received = timeout(
        Duration::from_secs(3),
        channel.receive_agent(job.id, update),
    )
    .await??;
    assert_eq!(received, bytes);
    approval(&digest)
        .with_cookies_from(&admin)
        .await
        .assert_status(409);
    assert_eq!(
        fleet().await.json()["targets"][0]["report"]["state"]["running"]["job"]["action"]["kind"],
        "agent_update"
    );

    report.version = update.version.clone();
    report.state.pending_ack = true;
    report.state.last = Some(Outcome {
        progress: report.state.running.take().unwrap(),
        finished: now(),
        result: ResultCode::Success,
        detail: "OK".into(),
        packages: Default::default(),
        images: Vec::new(),
    });
    channel.send(&Event::State(Box::new(report))).await?;
    let ack = timeout(Duration::from_secs(3), channel.receive()).await??;
    assert!(matches!(ack, Command::Ack(id) if id == job.id));
    assert!(fleet().await.json()["targets"][0]["agent_update"].is_null());
    let history = app.get("/api/history").with_cookies_from(&admin).await;
    assert_eq!(
        history.json()["runs"][0]["outcome"]["progress"]["job"]["id"],
        queued.json()["job"]
    );
    Ok(())
}

#[laravel::test(app = application)]
async fn apt_settings_are_admin_only_and_independent_of_docker_major_updates(app: Application) {
    let apt = json!({"allow_removals": false, "autoremove": false, "autoclean": true});
    let settings = json!({"action": "settings", "allow_major": false, "apt": apt});
    app.post("/api/automation")
        .json(&settings)
        .await
        .assert_status(401);
    let signed_in = app
        .post("/api/setup")
        .json(json!({"password": "first test password"}))
        .await;
    app.get("/api/fleet")
        .with_cookies_from(&signed_in)
        .await
        .assert_json(json!({
            "automation": {"allow_major": false, "apt": {
                "allow_removals": true, "autoremove": true, "autoclean": true
            }}
        }));
    app.post("/api/automation")
        .with_cookies_from(&signed_in)
        .json(json!({"action": "settings", "allow_major": true, "apt": {"autoremove": false}}))
        .await
        .assert_status(422);
    app.post("/api/automation")
        .with_cookies_from(&signed_in)
        .json(settings)
        .await
        .assert_ok();
    app.assert_database_has("automation", json!({"id": 1}))
        .await;
    // Saving Docker settings from a pre-0.4 dashboard must not reset either opt-out.
    app.post("/api/automation")
        .with_cookies_from(&signed_in)
        .json(json!({"action": "settings", "allow_major": true}))
        .await
        .assert_ok();
    app.get("/api/fleet")
        .with_cookies_from(&signed_in)
        .await
        .assert_json(json!({
            "automation": {"allow_major": true, "apt": apt}
        }));
}

#[laravel::test(app = application)]
async fn only_the_first_setup_works_and_local_reset_revokes_access(app: Application) {
    let first = json!({"password": "first test password"});
    let second = "another test password";
    app.get("/api/session")
        .await
        .assert_json(json!({"setup": true, "authenticated": false}));
    app.get("/api/history").await.assert_status(401);
    app.post("/api/setup")
        .json(json!({"password": "short"}))
        .await
        .assert_status(422);
    let signed_in = app.post("/api/setup").json(&first).await;
    signed_in.assert_ok();
    app.get("/api/history")
        .with_cookies_from(&signed_in)
        .await
        .assert_json(json!({"runs": []}));
    app.post("/api/setup")
        .json(json!({"password": second}))
        .await
        .assert_status(409);

    app.command("admin:reset")
        .expects_password("Neues Passwort", second)
        .expects_password("Passwort wiederholen", second)
        .await
        .assert_successful();
    app.get("/api/history")
        .with_cookies_from(&signed_in)
        .await
        .assert_status(401);
    app.post("/api/login").json(first).await.assert_status(401);
    let signed_in = app
        .post("/api/login")
        .json(json!({"password": second}))
        .await;
    signed_in.assert_ok();
    app.post("/api/logout")
        .with_cookies_from(&signed_in)
        .await
        .assert_ok();
    app.get("/api/history")
        .with_cookies_from(&signed_in)
        .await
        .assert_status(401);
}
