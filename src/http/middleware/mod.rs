mod handle_inertia_requests;

pub use handle_inertia_requests::HandleInertiaRequests;
use laravel::http::{Next, middleware};
use laravel::prelude::*;

#[middleware]
pub async fn headers(request: Request, next: Next) -> Response {
    // Only the local Vite server needs the refresh preamble and HMR websocket.
    let policy = if laravel::config().app.env.is_local() {
        "default-src 'self' http://localhost:5173 ws://localhost:5173 'unsafe-inline'; base-uri 'none'; frame-ancestors 'none'; object-src 'none'; form-action 'self'"
    } else {
        "default-src 'self'; base-uri 'none'; frame-ancestors 'none'; object-src 'none'; form-action 'self'"
    };
    next.run(request).await.with_headers([
        ("cache-control", "no-store"),
        ("x-frame-options", "DENY"),
        ("referrer-policy", "same-origin"),
        ("x-content-type-options", "nosniff"),
        ("content-security-policy", policy),
    ])
}
