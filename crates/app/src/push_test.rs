use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde::Deserialize;

use auth_kit::{JwtAuthExtractor, JwtConfig};
use feat_notifications::application::ports::PushGateway;
use feat_notifications::domain::PushMessage;
use http_kit::{ErrorResponse, HttpError};
use kernel::AppError;

#[derive(Clone)]
pub struct PushTestState {
    pub push: Arc<dyn PushGateway>,
    pub jwt: JwtConfig,
}

impl AsRef<JwtConfig> for PushTestState {
    fn as_ref(&self) -> &JwtConfig {
        &self.jwt
    }
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SendTestPushRequest {
    pub title: String,
    pub body: String,
}

/// Development-only: sends a push to the caller's own devices (e.g. to check FCM).
#[utoipa::path(
    post,
    summary = "[debug] Send test push to my devices",
    path = "/v1/debug/push",
    tag = "debug",
    request_body = SendTestPushRequest,
    responses(
        (status = 204, description = "Push attempted (see server logs for per-device delivery result)"),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
    ),
    security(("bearer_auth" = []))
)]
pub async fn send_test_push(
    State(state): State<PushTestState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Json(body): Json<SendTestPushRequest>,
) -> Result<axum::http::StatusCode, HttpError> {
    state
        .push
        .send(
            *user.id().as_uuid(),
            &PushMessage {
                title: body.title,
                body: body.body,
                data: [("kind".to_string(), "test".to_string())].into(),
                collapse_key: None,
            },
        )
        .await
        .map_err(AppError::internal)
        .map_err(HttpError::from)?;

    Ok(axum::http::StatusCode::NO_CONTENT)
}
