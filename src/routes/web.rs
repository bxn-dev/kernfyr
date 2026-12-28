use laravel::http::File;
use laravel::prelude::*;

use crate::http::handlers::{docker, history, inventory, jobs, settings, systems};
use crate::{auth, fleet};

pub fn routes(route: &mut Router) {
    route.get("/anmelden", auth::create);
    route.post("/einrichten", auth::setup);
    route.post("/anmelden", auth::login);
    route.middleware(auth::authenticated).group(|route| {
        route.post("/abmelden", auth::logout);
        route.get("/", systems::index);
        route.get("/systeme/{id}/{tab?}", systems::show);
        route.post("/systeme", fleet::enroll);
        route.post("/appliances", fleet::appliances::store);
        route.put("/appliances/{id}", fleet::appliances::update);
        route.post("/appliances/{id}/auftraege", fleet::appliances::dispatch);
        route.delete("/systeme/{id}", fleet::remove);
        route.post("/systeme/{id}/auftraege", fleet::dispatch);
        route.post("/systeme/{id}/stacks", fleet::deploy);
        route.get("/docker/{id?}/{project?}", docker::index);
        route.get("/inventar", inventory::index);
        route.get("/jobs", jobs::index);
        route.get("/einstellungen", settings::show);
        route.post("/automatisierung", fleet::planner::edit);
        route.get("/verlauf", history::index);
    });

    // The existing JSON clients use the same session, CSRF and admin checks.
    route.get("/api/session", auth::session);
    route.post("/api/setup", auth::setup);
    route.post("/api/login", auth::login);
    route.middleware(auth::authenticated).group(|route| {
        route.post("/api/logout", auth::logout);
        route.get("/api/fleet", fleet::overview);
        route.post("/api/targets", fleet::enroll);
        route.post("/api/appliances", fleet::appliances::store);
        route.put("/api/appliances/{id}", fleet::appliances::update);
        route.post("/api/appliances/{id}/jobs", fleet::appliances::dispatch);
        route.get("/api/appliances/{id}/backup", fleet::appliances::backup);
        route.post("/api/targets/{id}/jobs", fleet::dispatch);
        route.post("/api/targets/{id}/deploy", fleet::deploy);
        route.post("/api/targets/{id}/packages", fleet::search);
        route.post("/api/automation", fleet::planner::edit);
        route.delete("/api/targets/{id}", fleet::remove);
        route.get("/api/history", fleet::history);
    });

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
    route.fallback(async || laravel::abort(404));
}
