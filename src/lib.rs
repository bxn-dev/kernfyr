mod auth;
mod fleet;

use laravel::config::app::Environment;
use laravel::foundation::ApplicationBuilder;
use laravel::http::{File, Next, middleware};
use laravel::prelude::*;
use laravel::view::Html;
use serde_json::json;

use fleet::Fleet;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_services(|app| {
            app.singleton(async |_| Fleet::load().await);
        })
        .booted(async |app| {
            // Only the server connects to guests, never a migration, CLI command or test.
            if app.config().app.env != Environment::Testing && std::env::args_os().len() == 1 {
                app.resolve::<Fleet>().await?.start().await?;
            }
            Ok(())
        })
        .with_routing(|routes, _| {
            routes.health("/up").web(web);
        })
}

fn web(route: &mut Router) {
    // Downloads are generic: no credentials or deployment-specific pins.
    route.get("/download/updater-agent", async || {
        File::download(fleet::BINARY)
    });
    route.get("/download/updater-agent-amd64", async || {
        File::download("dist/updater-agent-amd64")
    });
    route.get("/download/updater-agent-arm64", async || {
        File::download("dist/updater-agent-arm64")
    });
    route.get("/download/updater-agent-armhf", async || {
        File::download("dist/updater-agent-armhf")
    });
    route.get("/download/install.sh", async || {
        File::download(fleet::INSTALLER)
    });
    route.middleware(headers).group(|route| {
        route.get("/", async || {
            Html::raw(include_str!("../resources/index.html"))
        });
        route.get("/api/session", auth::session);
        route.post("/api/setup", auth::setup);
        route.post("/api/login", auth::login);
        route.middleware(auth::authenticated).group(|route| {
            route.post("/api/logout", auth::logout);
            route.get("/api/fleet", fleet::overview);
            route.post("/api/targets", fleet::enroll);
            route.post("/api/targets/{id}/jobs", fleet::dispatch);
            route.post("/api/targets/{id}/deploy", fleet::deploy);
            route.post("/api/targets/{id}/packages", fleet::search);
            route.post("/api/automation", fleet::planner::edit);
            route.delete("/api/targets/{id}", fleet::remove);
            route.get("/api/history", fleet::history);
        });
    });
}

#[middleware]
async fn headers(request: Request, next: Next) -> Response {
    next.run(request).await.with_headers([
        ("cache-control", "no-store"),
        ("x-frame-options", "DENY"),
        ("referrer-policy", "no-referrer"),
        ("x-content-type-options", "nosniff"),
        ("content-security-policy", "default-src 'self'; base-uri 'none'; frame-ancestors 'none'; object-src 'none'; form-action 'self'"),
    ])
}

fn problem(code: u16, message: &str) -> Response {
    Json(json!({ "message": message })).with_status(code)
}
