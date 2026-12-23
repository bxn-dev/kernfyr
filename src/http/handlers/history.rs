use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use super::page;
use crate::fleet::{self, Fleet};

pub async fn index(fleet: Inject<Fleet>, request: Request) -> Page {
    page(
        "History",
        fleet,
        request,
        props! {
            runs => inertia::lazy(fleet::runs)
        },
    )
    .await
}
