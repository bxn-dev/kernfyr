use laravel::testing::prelude::*;

fn application() -> Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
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
