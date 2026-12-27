use laravel::inertia::{self, Page, Props, props};
use laravel::prelude::*;

use crate::fleet::{self, Fleet};

pub mod docker;
pub mod history;
pub mod systems;

pub mod inventory {
    use super::*;

    pub async fn index(fleet: Inject<Fleet>, request: Request) -> Page {
        page("Inventory", fleet, request, Props::new()).await
    }
}

pub mod jobs {
    use super::*;

    pub async fn index(fleet: Inject<Fleet>, request: Request) -> Page {
        page("Jobs", fleet, request, Props::new()).await
    }
}

pub mod settings {
    use super::*;

    pub async fn show(fleet: Inject<Fleet>, request: Request) -> Page {
        page("Settings", fleet, request, Props::new()).await
    }
}

async fn page(component: &str, fleet: Inject<Fleet>, request: Request, mut props: Props) -> Page {
    // Omit unchanged data only for same-component partial reloads: Inertia keeps
    // the previous props. A direct visit always gets a complete snapshot.
    let since = request
        .header("X-Inertia-Partial-Component")
        .filter(|name| *name == component)
        .and_then(|_| request.header("X-Updater-Revision"));
    let snapshot = fleet::snapshot(&fleet, since).await;
    if snapshot.get("targets").is_some() {
        props.insert("fleet", snapshot);
    } else if !request
        .header("X-Updater-Oldest-Run")
        .and_then(|value| value.parse::<i64>().ok())
        .is_some_and(|recorded| recorded < updater_link::now() - fleet::RETENTION)
    {
        props = Props::new();
    }
    let secure = request.is_secure()
        || matches!(request.host().as_str(), "localhost" | "127.0.0.1" | "[::1]");
    inertia::render(component, props).encrypt_history(secure)
}
