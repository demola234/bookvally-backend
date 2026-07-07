use std::sync::Arc;
use axum::Router;
use serde_json::json;
use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

use http_kit::{ErrorDetail, ErrorResponse};

use crate::container::Container;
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
        (name = "social",       description = "Friends, invites, notifications, push"),
        (name = "stats",        description = "Dashboard and analytics projections"),
        (name = "profile",      description = "Profile, settings, reminders"),
        (name = "upload",       description = "Central image upload with blurhash")
    ),
    paths(crate::upload::upload_image),
    components(schemas(UploadResponse, UploadImageRequest, ErrorResponse, ErrorDetail)),
    servers(
        (url = "http://localhost:8080", description = "Local development"),
        (url = "https://api.bookvally.com", description = "Production"),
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

    let profile_state = feat_profile::wiring::ProfileState::new(
        container.db.clone(),
        container.jwt.clone(),
        container.redis.clone(),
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
        feat_library::wiring::LibraryState::new(container.db.clone(), container.jwt.clone(), container.kafka.clone());

    let tts_state = feat_tts::wiring::TtsState::new(container.db.clone(), container.jwt.clone());

    let plans_state =
        feat_plans::wiring::PlansState::new(container.db.clone(), container.jwt.clone());

    let discover_state = feat_discover::wiring::DiscoverState::new(
        container.db.clone(),
        container.jwt.clone(),
        container.redis.clone(),
    );

    let social_state = feat_social::wiring::SocialState::new(
        container.db.clone(),
        container.jwt.clone(),
        container.kafka.clone(),
    );

    let stats_state = feat_stats::wiring::StatsState::new(
        container.db.clone(),
        container.jwt.clone(),
        container.redis.clone(),
    );

    let streaks_state = feat_streaks::wiring::StreaksState::new(
        container.db.clone(),
        container.jwt.clone(),
        rust_decimal_macros::dec!(15), // 15 min daily goal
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
    // Post-process: serialize → strip nulls → factor allOf envelope → Arc.
    // SwaggerUi registers its copy of the original spec at /api-docs/openapi.json (never
    // exposed to the UI). We serve the processed spec at /docs/openapi.json from our own
    // handler and override SwaggerUi's config to point the UI there. No middleware, no
    // route conflict, no duplicate "default" entry in the Swagger UI dropdown.
    let processed_spec: Arc<serde_json::Value> = {
        let mut val = serde_json::to_value(&openapi).expect("openapi serialize");
        factor_envelope(&mut val);
        Arc::new(val)
    };

    // No .url() call — SwaggerUi only serves its static assets (JS/CSS/HTML).
    // The spec itself is served by our custom /docs/openapi.json route above.
    // Config with a named URL suppresses the "default" dropdown entry.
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
        .merge(swagger_ui)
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

/// Returns true when `schema` is an inlined ApiResponse envelope object
/// (has exactly `data`, `status`, and `message` properties).
fn is_envelope(schema: &serde_json::Value) -> bool {
    let props = &schema["properties"];
    !props["data"].is_null() && !props["status"].is_null() && !props["message"].is_null()
}

/// Post-processes the OpenAPI JSON value to:
/// 1. Register `ApiEnvelope` (status + message) as a shared `$ref` component.
/// 2. Replace every inlined `{data, status, message}` response schema with
///    `allOf: [$ref ApiEnvelope, {properties: {data: <original>}}]`.
///
/// This means adding a field to the envelope (e.g. `requestId`) only requires
/// changing one `ApiEnvelope` schema entry rather than ~40 inlined copies.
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
    let Some(paths) = spec["paths"].as_object_mut() else { return };

    for (path, path_item) in paths.iter_mut() {
        for method in &methods {
            // IMPORTANT: use get_mut, NOT path_item[method]. The Index operator on a
            // serde_json Object inserts "key": null for missing keys, which reintroduces
            // exactly the phantom null operations we're trying to eliminate.
            let Some(op) = path_item.get_mut(method).and_then(|v| v.as_object_mut()) else { continue };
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

            let Some(responses) = op.get_mut("responses").and_then(|v| v.as_object_mut()) else { continue };
            for response in responses.values_mut() {
                let Some(content) = response.get_mut("content").and_then(|v| v.as_object_mut()) else { continue };
                for media in content.values_mut() {
                    let Some(schema) = media.get_mut("schema") else { continue };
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
