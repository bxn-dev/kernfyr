use laravel::config::app::Environment;
use laravel::foundation::ApplicationBuilder;
use laravel::{Application, inertia};

use crate::fleet::Fleet;
use crate::http::middleware::{HandleInertiaRequests, headers};
use crate::routes;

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
            routes.health("/up").web(routes::web::routes);
        })
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(headers)
                    .append(inertia::middleware(HandleInertiaRequests));
            });
        })
        .with_errors(|errors, _| {
            errors.dont_flash(["compose", "env"]);
        })
}
