use super::{Fleet, page, props};
use laravel::inertia::Page;
use laravel::prelude::*;

pub async fn index(
    Params((system, project)): Params<(Option<String>, Option<String>)>,
    fleet: Inject<Fleet>,
    request: Request,
) -> Page {
    page("Docker", fleet, request, props! { system, project }).await
}
