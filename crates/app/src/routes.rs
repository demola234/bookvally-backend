use std::sync::Arc;

use axum::Router;
use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

use http_kit::{ErrorDetail, ErrorResponse};

use crate::container::Container;
use crate::upload::{upload_image, UploadResponse, UploadState};

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Book Vally API",
        version = "0.1.0",
        description = "Social reading app — bring-your-own book files, read or listen, track streaks, share with friends.",
        contact(name = "Book Vally", email = "kolawoleoluwasegun567@gmail.com"),
        license(name = "MIT")
    ),
    tags(
        (name = "auth",         description = "OAuth login, JWT refresh, session management, device registration"),
        (name = "catalog",      description = "Books, file import from cloud, parsing"),
        (name = "library",      description = "User shelf, reading status, queue"),
        (name = "reader",       description = "Reading progress, highlights, bookmarks"),
        (name = "tts",          description = "Text-to-speech voices and playback"),
        (name = "streaks",      description = "Daily activity, streak freezes, rollover"),
        (name = "gamification", description = "XP, achievements, leagues"),
        (name = "plans",        description = "Reading plans, groups, progress"),
        (name = "discover",     description = "Search, trending, friends reading now"),
        (name = "social",       description = "Friends, invites, notifications, push"),
        (name = "stats",        description = "Dashboard and analytics projections"),
        (name = "profile",      description = "Profile, settings, reminders"),
        (name = "upload",       description = "Central image upload with blurhash")
    ),
    paths(crate::upload::upload_image),
    components(schemas(UploadResponse, ErrorResponse, ErrorDetail)),
    servers(
        (url = "http://localhost:8080", description = "Local development"),
    )
)]
pub struct ApiDoc;

pub fn all_routes(container: Arc<Container>) -> axum::Router {
    use http_kit::{request_id_layer, trace_layer};

    let auth_state = feat_auth::wiring::AuthState::new(
        container.db.clone(),
        container.jwt.clone(),
        container.config.auth.refresh_ttl_secs as i64,
        container.config.auth.access_ttl_secs,
        container.redis.clone(),
        container.kafka.clone(),
    );

    let profile_state =
        feat_profile::wiring::ProfileState::new(container.db.clone(), container.jwt.clone());

    let catalog_state = container.storage.as_ref().map(|s| {
        feat_catalog::wiring::CatalogState::new(
            container.db.clone(),
            container.jwt.clone(),
            s.clone(),
            container.redis.clone(),
        )
    });

    let library_state =
        feat_library::wiring::LibraryState::new(container.db.clone(), container.jwt.clone());

    let tts_state = feat_tts::wiring::TtsState::new(container.db.clone(), container.jwt.clone());

    let plans_state =
        feat_plans::wiring::PlansState::new(container.db.clone(), container.jwt.clone());

    let discover_state =
        feat_discover::wiring::DiscoverState::new(container.db.clone(), container.jwt.clone());

    let social_state =
        feat_social::wiring::SocialState::new(container.db.clone(), container.jwt.clone());

    let stats_state =
        feat_stats::wiring::StatsState::new(container.db.clone(), container.jwt.clone());

    let streaks_state = feat_streaks::wiring::StreaksState::new(
        container.db.clone(),
        container.jwt.clone(),
        rust_decimal_macros::dec!(15), // 15 min daily goal
    );

    let gamification_state =
        feat_gamification::wiring::GamificationState::new(container.db.clone(), container.jwt.clone());

    let upload_state = container.storage.as_ref().map(|s| UploadState {
        storage: s.clone(),
        jwt: container.jwt.clone(),
    });

    let reader_state = feat_reader::wiring::ReaderState::new(
        container.db.clone(),
        container.jwt.clone(),
        container.kafka.clone(),
    );

    let mut openapi = ApiDoc::openapi();
    openapi.merge(feat_auth::http::AuthApiDoc::openapi());
    openapi.merge(feat_profile::http::ProfileApiDoc::openapi());
    openapi.merge(feat_catalog::http::CatalogApiDoc::openapi());
    openapi.merge(feat_library::http::LibraryApiDoc::openapi());
    openapi.merge(feat_reader::http::ReaderApiDoc::openapi());
    openapi.merge(feat_tts::http::TtsApiDoc::openapi());
    openapi.merge(feat_plans::http::PlansApiDoc::openapi());
    openapi.merge(feat_discover::http::DiscoverApiDoc::openapi());
    openapi.merge(feat_social::http::SocialApiDoc::openapi());
    openapi.merge(feat_stats::http::StatsApiDoc::openapi());
    openapi.merge(feat_streaks::http::StreaksApiDoc::openapi());
    openapi.merge(feat_gamification::http::GamificationApiDoc::openapi());

    openapi.components = Some({
        let mut c = openapi.components.take().unwrap_or_default();
        c.add_security_scheme(
            "bearer_auth",
            SecurityScheme::Http(
                HttpBuilder::new()
                    .scheme(HttpAuthScheme::Bearer)
                    .bearer_format("JWT")
                    .build(),
            ),
        );
        c
    });
    // openapi.merge(feat_catalog::http::CatalogApiDoc::openapi());  — add as features are built

    Router::new()
        .route("/health", axum::routing::get(|| async { "ok" }))
        .merge({
            let mut r = axum::Router::new();
            if let Some(state) = upload_state {
                r = r.route(
                    "/v1/upload",
                    axum::routing::post(upload_image).with_state(state),
                );
            }
            r
        })
        .merge(SwaggerUi::new("/docs").url("/docs/openapi.json", openapi))
        .merge(feat_auth::http::routes::routes().with_state(auth_state))
        .merge(feat_profile::http::routes::routes().with_state(profile_state))
        .merge({
            let mut r = axum::Router::new();
            if let Some(state) = catalog_state {
                r = r.merge(feat_catalog::http::routes::routes().with_state(state));
            }
            r
        })
        .merge(feat_library::http::routes::routes().with_state(library_state))
        .merge(feat_reader::http::routes::routes().with_state(reader_state))
        .merge(feat_tts::http::routes::routes().with_state(tts_state))
        .merge(feat_plans::http::routes::routes().with_state(plans_state))
        .merge(feat_discover::http::routes::routes().with_state(discover_state))
        .merge(feat_social::http::routes::routes().with_state(social_state))
        .merge(feat_stats::http::routes::routes().with_state(stats_state))
        .merge(feat_streaks::http::routes::routes().with_state(streaks_state))
        .merge(feat_gamification::http::routes::routes().with_state(gamification_state))
        .layer(trace_layer())
        .layer(request_id_layer())
        .with_state(container)
}
