use laravel::console::{Console, command};
use laravel::db;
use laravel::hash::{self, Password, PasswordHash};
use laravel::http::{Next, middleware};
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::http::{form_errors, problem, visit};

const LIMIT_KEY: &str = "updater:admin";
const POLICY: &str = "Verwende mindestens 12 Zeichen und höchstens 72 Byte.";

#[derive(db::FromRow)]
struct Admin {
    password: PasswordHash,
    revision: String,
}

#[laravel::input]
struct Credentials {
    password: Password,
    password_confirmation: Option<Password>,
}

fn valid(password: &str) -> bool {
    password.trim().chars().count() >= 12 && password.len() <= 72
}

async fn revision() -> laravel::Result<Option<String>> {
    db::query!("SELECT revision FROM admin WHERE id = 1")
        .scalar()
        .await
}

pub async fn session(session: Session) -> laravel::Result<Json<Value>> {
    let active = revision().await?;
    Ok(Json(json!({
        "setup": active.is_none(),
        "authenticated": active.is_some() && active == session.get::<String>("revision"),
        "csrf": session.token(),
    })))
}

pub async fn create(session: Session) -> laravel::Result<Response> {
    let active = revision().await?;
    if active.is_some() && active == session.get::<String>("revision") {
        return Ok(Redirect::to("/").into_response());
    }
    Ok(
        inertia::render("Login", props! { setup => active.is_none() })
            .clear_history()
            .into_response(),
    )
}

#[middleware]
pub async fn authenticated(
    session: Session,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    let token = session.get::<String>("revision");
    if token.is_some() && token == revision().await? {
        return Ok(next.run(request).await);
    }
    if request.path().starts_with("/api/") {
        return Ok(problem(401, "Bitte erneut anmelden."));
    }
    Ok(Redirect::to("/anmelden").status(303).into_response())
}

async fn sign_in(session: Session, token: &str, request: &Request) -> laravel::Result<Response> {
    rate_limit::clear(LIMIT_KEY).await?;
    session.regenerate()?;
    session.put("revision", token);
    if visit(request).is_some() {
        return Ok(Redirect::to("/").into_response());
    }
    Ok(Json(json!({ "csrf": session.token() })).into_response())
}

async fn limit(request: &Request) -> laravel::Result<Option<Response>> {
    if let Err(limited) = rate_limit::attempt(LIMIT_KEY, Limit::per_minute(5)).await? {
        if visit(request).is_none() {
            return Err(limited.into());
        }
        return Ok(Some(form_errors(request, "password")(
            429,
            "Zu viele Versuche. Warte eine Minute und versuche es erneut.",
        )));
    }
    Ok(None)
}

pub async fn setup(session: Session, request: Request) -> laravel::Result<Response> {
    let reject = form_errors(&request, "password");
    let exists = || reject(409, "Das Konto besteht bereits. Bitte anmelden.");
    if revision().await?.is_some() {
        return Ok(exists());
    }
    let form: Credentials = request.json()?;
    if !valid(form.password.as_str()) {
        return Ok(reject(422, POLICY));
    }
    if visit(&request).is_some()
        && form.password_confirmation.as_ref().map(Password::as_str) != Some(form.password.as_str())
    {
        return Ok(reject(422, "Die Passwörter stimmen nicht überein."));
    }
    if let Some(response) = limit(&request).await? {
        return Ok(response);
    }
    let password = hash::make(&form.password).await?;
    let token = Uuid::new_v4().to_string();
    // Two simultaneous first visits cannot replace each other's password.
    let added = db::query!(
        "INSERT INTO admin (id, password, revision) VALUES (1, {password}, {token})
         ON CONFLICT(id) DO NOTHING"
    )
    .update()
    .await?;
    if added == 0 {
        return Ok(exists());
    }
    sign_in(session, &token, &request).await
}

pub async fn login(session: Session, request: Request) -> laravel::Result<Response> {
    let form: Credentials = request.json()?;
    if let Some(response) = limit(&request).await? {
        return Ok(response);
    }
    if let Some(admin) = db::query!("SELECT password, revision FROM admin WHERE id = 1")
        .select_one_as::<Admin>()
        .await?
        && hash::check(&form.password, &admin.password).await
    {
        return sign_in(session, &admin.revision, &request).await;
    }
    Ok(form_errors(&request, "password")(
        401,
        "Das Passwort stimmt nicht.",
    ))
}

pub async fn logout(session: Session, request: Request) -> laravel::Result<Response> {
    session.invalidate()?;
    if let Some(page) = visit(&request) {
        page.clear_history();
        return Ok(Redirect::to("/anmelden").into_response());
    }
    Ok(Json(json!({ "csrf": session.token() })).into_response())
}

/// Set the local administrator password and expire all previous sessions.
#[command("admin:reset")]
pub async fn reset(console: &mut Console) -> laravel::Result<()> {
    let password = console
        .password("Neues Passwort")
        .required(true)
        .validate(|value: &String| if valid(value) { Ok(()) } else { Err(POLICY) })
        .await?;
    let again = console
        .password("Passwort wiederholen")
        .required(true)
        .await?;
    if password != again {
        laravel::abort!(422, "Die Passwörter stimmen nicht überein.");
    }
    let password = hash::make(&Password::from(password)).await?;
    let token = Uuid::new_v4().to_string();
    db::query!(
        "INSERT INTO admin (id, password, revision) VALUES (1, {password}, {token})
         ON CONFLICT(id) DO UPDATE SET password = excluded.password, revision = excluded.revision"
    )
    .statement()
    .await?;
    rate_limit::clear(LIMIT_KEY).await?;
    console.success("Passwort gesetzt. Alle bisherigen Sitzungen sind ungültig.");
    Ok(())
}
