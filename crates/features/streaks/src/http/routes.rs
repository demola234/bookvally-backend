use auth_kit::JwtAuthExtractor;
use axum::{
    extract::{Path, State},
    routing::get,
    Json, Router,
};
use http_kit::{v1, ApiResponse, ErrorResponse, HttpError};
use kernel::AppError;
use uuid::Uuid;

use crate::application::ports::StreakRepository;
use crate::domain::Streak;
use crate::http::dto::StreakResponse;
use crate::wiring::StreaksState;

pub fn routes() -> Router<StreaksState> {
    v1(Router::new()
        .route("/streaks/me", get(get_my_streak))
        .route("/streaks/{user_id}", get(get_user_streak)))
}

#[utoipa::path(
    get,
    summary = "Get my streak",
    path = "/v1/streaks/me",
    tag = "streaks",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Current user streak", body = inline(ApiResponse<StreakResponse>)),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
    )
)]
pub async fn get_my_streak(
    State(state): State<StreaksState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
) -> Result<Json<ApiResponse<StreakResponse>>, HttpError> {
    let user_id = *user.id().as_uuid();
    let streak = state
        .repo
        .get_or_create(user_id)
        .await
        .map_err(AppError::internal)
        .map_err(HttpError::from)?;
    Ok(ApiResponse::ok(StreakResponse::from(streak)))
}

#[utoipa::path(
    get,
    summary = "Get a user's streak",
    path = "/v1/streaks/{user_id}",
    tag = "streaks",
    security(("bearer_auth" = [])),
    params(("user_id" = Uuid, Path, description = "Target user ID")),
    description = "Visible to the user themself, to anyone if their profile is public, and to accepted friends if it is friends-only. Otherwise 404, the same as for a user that doesn't exist.",
    responses(
        (status = 200, description = "User streak", body = inline(ApiResponse<StreakResponse>)),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
        (status = 404, description = "No such user, or their streak isn't visible to you", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "the requested resource was not found" }, "status": 404, "message": "Not found" })),
    )
)]
pub async fn get_user_streak(
    State(state): State<StreaksState>,
    JwtAuthExtractor(viewer): JwtAuthExtractor,
    Path(user_id): Path<Uuid>,
) -> Result<Json<ApiResponse<StreakResponse>>, HttpError> {
    let visible = persistence::can_view_user(&state.db, *viewer.id().as_uuid(), user_id)
        .await
        .map_err(AppError::internal)
        .map_err(HttpError::from)?;
    if !visible {
        return Err(HttpError::from(AppError::not_found("user")));
    }

    // Read-only: a user who has never read has no row, so report zeros
    // rather than creating one.
    let streak = state
        .repo
        .find(user_id)
        .await
        .map_err(AppError::internal)
        .map_err(HttpError::from)?
        .unwrap_or_else(|| Streak::new(user_id));
    Ok(ApiResponse::ok(StreakResponse::from(streak)))
}
