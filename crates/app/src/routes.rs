use axum::Router;
use serde_json::json;
use std::sync::Arc;
use tower_governor::GovernorLayer;
use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

use http_kit::{ErrorDetail, ErrorResponse};

use crate::container::Container;
use crate::push_test::{send_test_push, PushTestState, SendTestPushRequest};
use crate::upload::{upload_image, UploadImageRequest, UploadResponse, UploadState};

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Book Vally API",
        version = "0.1.0",
        description = "Social reading app — bring-your-own book files, read or listen, track streaks, share with friends.",
        contact(name = "Book Vally", email = "api@bookvally.com"),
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
        (name = "social",       description = "Friends and invites"),
        (name = "notifications", description = "In-app inbox, badges, notification preferences, quiet hours"),
        (name = "stats",        description = "Dashboard and analytics projections"),
        (name = "profile",      description = "Profile, settings, reminders"),
        (name = "upload",       description = "Central image upload with blurhash"),
        (name = "debug",        description = "Debug-only endpoints, not for production use")
    ),
    paths(crate::upload::upload_image, crate::push_test::send_test_push),
    components(schemas(UploadResponse, UploadImageRequest, ErrorResponse, ErrorDetail, SendTestPushRequest)),
    servers(
        (url = "http://localhost:8080", description = "Local development"),
        (url = "https://api.bookvally.com", description = "Production"),
    )
)]
pub struct ApiDoc;

/// Builds the merged, envelope-factored OpenAPI spec used by both the
/// `/docs/openapi.json` route and the `gen-schema` binary.
pub fn build_openapi_spec() -> serde_json::Value {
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
    openapi.merge(feat_notifications::http::NotificationsApiDoc::openapi());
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

    let mut val = serde_json::to_value(&openapi).expect("openapi serialize");
    factor_envelope(&mut val);
    val
}

pub fn all_routes(container: Arc<Container>) -> axum::Router {
    use http_kit::{request_id_layer, trace_layer};

    let auth_state = feat_auth::wiring::AuthState::new(
        container.db.clone(),
        container.jwt.clone(),
        container.config.auth.refresh_ttl_secs as i64,
        container.config.auth.access_ttl_secs,
        container.redis.clone(),
        container.id_token_verifier.clone(),
    );

    let profile_state = feat_profile::wiring::ProfileState::new(
        container.db.clone(),
        container.jwt.clone(),
        container.redis.clone(),
        container
            .storage
            .as_ref()
            .map(|s| s.public_url(crate::upload::UPLOADS_PREFIX)),
    );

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

    let tts_state = feat_tts::wiring::TtsState::new(
        container.db.clone(),
        container.jwt.clone(),
        container.storage.clone(),
        container.synthesizers.clone(),
        feat_tts::application::playlist::Quotas {
            neural: container.config.tts.neural_monthly_chars,
            pro: container.config.tts.pro_monthly_chars,
        },
    );

    let plans_state =
        feat_plans::wiring::PlansState::new(container.db.clone(), container.jwt.clone());

    let discover_state = feat_discover::wiring::DiscoverState::new(
        container.db.clone(),
        container.jwt.clone(),
        container.redis.clone(),
    );

    let social_state =
        feat_social::wiring::SocialState::new(container.db.clone(), container.jwt.clone());

    let notifications_state = feat_notifications::wiring::NotificationsState::new(
        container.db.clone(),
        container.jwt.clone(),
    );

    let stats_state = feat_stats::wiring::StatsState::new(
        container.db.clone(),
        container.jwt.clone(),
        container.redis.clone(),
    );

    let streaks_state = feat_streaks::wiring::StreaksState::new(
        container.db.clone(),
        container.jwt.clone(),
        rust_decimal::Decimal::from(container.config.streaks.daily_goal_minutes),
        container.kafka.clone(),
    );

    let gamification_state = feat_gamification::wiring::GamificationState::new(
        container.db.clone(),
        container.jwt.clone(),
        container.kafka.clone(),
        container.redis.clone(),
    );

    let upload_state = container.storage.as_ref().map(|s| UploadState {
        storage: s.clone(),
        jwt: container.jwt.clone(),
    });

    let push_test_state = PushTestState {
        push: container.push.clone(),
        jwt: container.jwt.clone(),
    };

    let reader_state =
        feat_reader::wiring::ReaderState::new(container.db.clone(), container.jwt.clone());

    let debug_routes = container.config.is_development();
    let mut spec = build_openapi_spec();
    if !debug_routes {
        if let Some(paths) = spec["paths"].as_object_mut() {
            paths.retain(|path, _| !path.starts_with("/v1/debug/"));
        }
    }
    let processed_spec: Arc<serde_json::Value> = Arc::new(spec);

    let swagger_ui = SwaggerUi::new("/docs").config(utoipa_swagger_ui::Config::new([
        utoipa_swagger_ui::Url::new("Book Vally API", "/docs/openapi.json"),
    ]));

    Router::new()
        .route("/health", axum::routing::get(|| async { "ok" }))
        // Serve the processed spec (null-stripped + allOf envelope).
        .route(
            "/docs/openapi.json",
            axum::routing::get({
                let spec = processed_spec.clone();
                move || async move { axum::Json((*spec).clone()) }
            }),
        )
        .merge(match upload_state {
            Some(state) => axum::Router::new().route(
                "/v1/upload",
                axum::routing::post(upload_image).with_state(state),
            ),
            None => storage_unavailable_routes(&["/v1/upload"]),
        })
        .merge({
            // Lets any logged-in user trigger pushes to their devices: dev only.
            let mut r = axum::Router::new();
            if debug_routes {
                r = r.route(
                    "/v1/debug/push",
                    axum::routing::post(send_test_push).with_state(push_test_state),
                );
            }
            r
        })
        .merge(swagger_ui)
        .merge(
            feat_auth::http::routes::routes()
                .with_state(auth_state)
                .layer(GovernorLayer::new({
                    let config =
                        http_kit::auth_rate_limit_config(container.client_ip_source.clone());
                    crate::rate_limit::spawn_cleanup(config.clone());
                    config
                })),
        )
        .merge(feat_profile::http::routes::routes().with_state(profile_state))
        .merge(match catalog_state {
            Some(state) => feat_catalog::http::routes::routes().with_state(state),
            None => storage_unavailable_routes(&["/v1/catalog", "/v1/catalog/{*rest}"]),
        })
        .merge(feat_library::http::routes::routes().with_state(library_state))
        .merge(feat_reader::http::routes::routes().with_state(reader_state))
        .merge(feat_tts::http::routes::routes().with_state(tts_state))
        .merge(feat_plans::http::routes::routes().with_state(plans_state))
        .merge(feat_discover::http::routes::routes().with_state(discover_state))
        .merge(feat_social::http::routes::routes().with_state(social_state))
        .merge(feat_notifications::http::routes::routes().with_state(notifications_state))
        .merge(feat_stats::http::routes::routes().with_state(stats_state))
        .merge(feat_streaks::http::routes::routes().with_state(streaks_state))
        .merge(feat_gamification::http::routes::routes().with_state(gamification_state))
        .layer(trace_layer())
        .layer(request_id_layer())
        .layer(GovernorLayer::new(crate::rate_limit::per_client_config(
            container.jwt.clone(),
            container.client_ip_source.clone(),
        )))
        .layer(GovernorLayer::new(
            crate::rate_limit::per_ip_ceiling_config(container.client_ip_source.clone()),
        ))
        // Outermost, so rate-limit and routing errors get the JSON shape too.
        .layer(axum::middleware::map_response(http_kit::json_errors))
        .with_state(container)
}

/// Answers 503 on routes that need file storage when none is configured.
fn storage_unavailable_routes<S: Clone + Send + Sync + 'static>(paths: &[&str]) -> axum::Router<S> {
    async fn unavailable() -> http_kit::HttpError {
        http_kit::HttpError::from(kernel::AppError::ServiceUnavailable(
            "file storage is not configured on this server".into(),
        ))
    }
    paths.iter().fold(axum::Router::new(), |r, path| {
        r.route(path, axum::routing::any(unavailable))
    })
}

/// Returns true when `schema` is an inlined ApiResponse envelope object
/// (has exactly `data`, `status`, and `message` properties).
fn is_envelope(schema: &serde_json::Value) -> bool {
    let props = &schema["properties"];
    !props["data"].is_null() && !props["status"].is_null() && !props["message"].is_null()
}

fn factor_envelope(spec: &mut serde_json::Value) {
    spec["components"]["schemas"]["ApiEnvelope"] = json!({
        "type": "object",
        "description": "Standard success envelope. Every 2xx response is wrapped in this shape.",
        "properties": {
            "status": {
                "type": "integer",
                "minimum": 100,
                "maximum": 599,
                "example": 200,
                "description": "HTTP status code mirrored in the body for client convenience"
            },
            "message": {
                "type": "string",
                "example": "success",
                "description": "Human-readable outcome description"
            }
        },
        "required": ["status", "message"]
    });

    let methods = ["get", "post", "put", "patch", "delete"];
    let Some(paths) = spec["paths"].as_object_mut() else {
        return;
    };

    for (path, path_item) in paths.iter_mut() {
        for method in &methods {
            let Some(op) = path_item.get_mut(method).and_then(|v| v.as_object_mut()) else {
                continue;
            };
            if path == "/v1/upload" {
                if let Some(rb) = op.get_mut("requestBody") {
                    if let Some(content) = rb.get_mut("content").and_then(|v| v.as_object_mut()) {
                        for media in content.values_mut() {
                            if let Some(schema) = media.get_mut("schema") {
                                if !schema.is_null() {
                                    *schema = json!({ "$ref": "#/components/schemas/UploadImageRequest" });
                                }
                            }
                        }
                    }
                }
            }

            let Some(responses) = op.get_mut("responses").and_then(|v| v.as_object_mut()) else {
                continue;
            };
            for response in responses.values_mut() {
                let Some(content) = response.get_mut("content").and_then(|v| v.as_object_mut())
                else {
                    continue;
                };
                for media in content.values_mut() {
                    let Some(schema) = media.get_mut("schema") else {
                        continue;
                    };
                    if is_envelope(schema) {
                        let data_schema = schema["properties"]["data"].clone();
                        *schema = json!({
                            "allOf": [
                                { "$ref": "#/components/schemas/ApiEnvelope" },
                                {
                                    "type": "object",
                                    "properties": { "data": data_schema },
                                    "required": ["data"]
                                }
                            ]
                        });
                    }
                }
            }
        }
    }
}
