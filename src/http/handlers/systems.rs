use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use super::page;
use crate::fleet::{self, Fleet};

#[derive(db::FromRow, Serialize)]
struct Activity {
    recorded: i64,
    result: String,
}

async fn activity() -> laravel::Result<Vec<Activity>> {
    // The browser groups these by local calendar day. Don't ship the full logs.
    let cutoff = updater_link::now() - 15 * 24 * 3600;
    db::query!("SELECT recorded, json_extract(outcome, '$.result') AS result FROM runs WHERE recorded >= {cutoff}")
        .select_as::<Activity>()
        .await
}

pub async fn index(fleet: Inject<Fleet>, request: Request) -> Page {
    page(
        "Overview",
        fleet,
        request,
        props! {
            system => Option::<String>::None,
            tab => "pakete",
            activity => inertia::lazy(activity),
        },
    )
    .await
}

pub async fn show(
    Params((system, tab)): Params<(String, Option<String>)>,
    fleet: Inject<Fleet>,
    request: Request,
) -> laravel::Result<Page> {
    let tab = tab.as_deref().unwrap_or("pakete");
    if !matches!(
        tab,
        "pakete" | "docker" | "dienste" | "laeufe" | "agent" | "updates" | "sicherung" | "zugang"
    ) {
        laravel::abort!(404);
    }
    let mut props = props! { system, tab, activity => inertia::lazy(activity) };
    if tab == "laeufe" {
        props.insert("runs", inertia::lazy(fleet::runs));
    }
    Ok(page("Overview", fleet, request, props).await)
}
