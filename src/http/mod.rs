pub mod handlers;
pub mod middleware;

use laravel::inertia::{Inertia, ValidationErrors};
use laravel::prelude::*;
use serde_json::json;

pub fn problem(code: u16, message: &str) -> Response {
    Json(json!({ "message": message })).with_status(code)
}

pub fn visit(request: &Request) -> Option<Inertia> {
    request.header("X-Inertia")?;
    request.inertia()
}

// Keep form errors on the submitting page without flashing any submitted secrets.
pub fn form_errors(
    request: &Request,
    field: &'static str,
) -> impl Fn(u16, &str) -> Response + use<> {
    let visit = visit(request);
    move |code, message| match &visit {
        Some(page) => page
            .back_with_errors(ValidationErrors::from_iter([(field, message)]))
            .into_response(),
        None => problem(code, message),
    }
}
