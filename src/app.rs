use laravel::config::{Section, app::Environment};
use laravel::foundation::ApplicationBuilder;
use laravel::{Application, inertia};

use crate::fleet::Fleet;
use crate::http::middleware::{HandleInertiaRequests, headers};
use crate::routes;

laravel::db::migrations!(fn migrations = "database/migrations");

#[derive(Clone, Section)]
struct Interface {
    #[env("LANG", default = "en")]
    language: String,
}

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_views(|views, config| {
            let language = config.section::<Interface>().language.trim();
            // Ignore inherited OS locales such as de_DE.UTF-8.
            let tag = language.split('-').all(|part| {
                !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
            });
            views.share("language", if tag { language } else { "en" });
        })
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
            errors.dont_flash([
                "compose",
                "env",
                "access",
                "secret",
                "privacy",
                "backup_password",
                "username",
            ]);
        })
}
