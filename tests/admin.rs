use laravel::testing::prelude::*;

fn application() -> Application {
    let root = tempfile::tempdir().unwrap();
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
    std::fs::write(root.path().join("agent/install.sh"), "installer").unwrap();
    app::configure()
        .for_testing(root.path())
        .with_services(move |app| {
            app.instance(root);
        })
        .with_envs([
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
