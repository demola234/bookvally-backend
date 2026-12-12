use auth_kit::JwtAuthExtractor;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{delete, get, post},
    Json, Router,
};
use chrono::Utc;
use http_kit::{v1, ApiResponse, ErrorResponse, HttpError};
use kernel::AppError;
use uuid::Uuid;

use crate::adapters::repository::PgNotificationRepository;
use crate::application::ports::{ListQuery, NotificationRepository, PreferenceChange};
use crate::http::cursor;
use crate::http::dto::*;
use crate::wiring::NotificationsState;

pub fn routes() -> Router<NotificationsState> {
    v1(Router::new()
        .route("/notifications", get(list_notifications))
        .route("/notifications/unread-count", get(unread_count))
        .route("/notifications/seen", post(mark_seen))
        .route("/notifications/read-all", post(mark_all_read))
        .route(
            "/notifications/preferences",
            get(get_preferences).patch(update_preferences),
        )
        .route("/notifications/{id}", delete(delete_notification))
        .route("/notifications/{id}/read", post(mark_read))
        // Deprecated aliases for app builds released before /v1/notifications.
        .route("/social/notifications", get(legacy_list_notifications))
        .route("/social/notifications/read-all", post(legacy_mark_all_read))
        .route("/social/notifications/{id}/read", post(legacy_mark_read)))
}

fn internal(e: anyhow::Error) -> HttpError {
    HttpError::from(AppError::internal(e))
}

fn invalid(msg: impl Into<String>) -> HttpError {
    HttpError::from(AppError::UnprocessableEntity(msg.into()))
}

#[utoipa::path(
    get,
    summary = "List notifications",
    description = "The inbox, newest first, a page at a time. Pass `nextCursor` back as `cursor` for older entries.",
    path = "/v1/notifications",
    tag = "notifications",
    security(("bearer_auth" = [])),
    params(ListNotificationsQuery),
    responses(
        (status = 200, body = inline(ApiResponse<NotificationPageResponse>)),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 422, description = "Invalid cursor", body = ErrorResponse),
    )
)]
pub async fn list_notifications(
    State(state): State<NotificationsState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Query(q): Query<ListNotificationsQuery>,
) -> Result<Json<ApiResponse<NotificationPageResponse>>, HttpError> {
    let limit = q.limit.unwrap_or(DEFAULT_PAGE_SIZE).clamp(1, MAX_PAGE_SIZE);
    let before = q
        .cursor
        .as_deref()
        .map(|c| cursor::decode(c).ok_or_else(|| invalid("invalid cursor")))
        .transpose()?;

    // One extra row tells whether another page exists.
    let mut items = state
        .repo
        .list(
            *user.id().as_uuid(),
            &ListQuery {
                limit: limit + 1,
                before,
                unread_only: q.unread_only.unwrap_or(false),
                category: q.category,
            },
        )
        .await
        .map_err(internal)?;
    let next_cursor = if items.len() as i64 > limit {
        items.truncate(limit as usize);
        items.last().map(|n| cursor::encode(n.created_at, n.id))
    } else {
        None
    };

    Ok(ApiResponse::ok(NotificationPageResponse {
        items: items.into_iter().map(Into::into).collect(),
        next_cursor,
    }))
}

#[utoipa::path(
    get,
    summary = "Unread and unseen counts",
    description = "Badge counts. `unseen` drops to 0 after `POST /v1/notifications/seen`; `unread` only as items are read.",
    path = "/v1/notifications/unread-count",
    tag = "notifications",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, body = inline(ApiResponse<UnreadCountResponse>)),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
    )
)]
pub async fn unread_count(
    State(state): State<NotificationsState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
) -> Result<Json<ApiResponse<UnreadCountResponse>>, HttpError> {
    let (unread, unseen) = state
        .repo
        .counts(*user.id().as_uuid())
        .await
        .map_err(internal)?;
    Ok(ApiResponse::ok(UnreadCountResponse { unread, unseen }))
}

#[utoipa::path(
    post,
    summary = "Mark notifications seen",
    description = "Call when the inbox is opened: clears the badge without marking anything read.",
    path = "/v1/notifications/seen",
    tag = "notifications",
    security(("bearer_auth" = [])),
    params(SeenQuery),
    responses(
        (status = 204, description = "Marked seen"),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
    )
)]
pub async fn mark_seen(
    State(state): State<NotificationsState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Query(q): Query<SeenQuery>,
) -> Result<StatusCode, HttpError> {
    state
        .repo
        .mark_seen(*user.id().as_uuid(), q.up_to.unwrap_or_else(Utc::now))
        .await
        .map_err(internal)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    summary = "Mark a notification read",
    path = "/v1/notifications/{id}/read",
    tag = "notifications",
    security(("bearer_auth" = [])),
    params(("id" = Uuid, Path, description = "Notification ID")),
    responses(
        (status = 204, description = "Marked read (also if it already was)"),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "No such notification", body = ErrorResponse),
    )
)]
pub async fn mark_read(
    State(state): State<NotificationsState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, HttpError> {
    let found = state
        .repo
        .mark_read(id, *user.id().as_uuid())
        .await
        .map_err(internal)?;
    if !found {
        return Err(HttpError::from(AppError::not_found("notification")));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    summary = "Mark all notifications read",
    path = "/v1/notifications/read-all",
    tag = "notifications",
    security(("bearer_auth" = [])),
    params(ReadAllQuery),
    responses(
        (status = 204, description = "Marked read"),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
    )
)]
pub async fn mark_all_read(
    State(state): State<NotificationsState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Query(q): Query<ReadAllQuery>,
) -> Result<StatusCode, HttpError> {
    state
        .repo
        .mark_all_read(*user.id().as_uuid(), q.before.unwrap_or_else(Utc::now))
        .await
        .map_err(internal)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete,
    summary = "Dismiss a notification",
    path = "/v1/notifications/{id}",
    tag = "notifications",
    security(("bearer_auth" = [])),
    params(("id" = Uuid, Path, description = "Notification ID")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "No such notification", body = ErrorResponse),
    )
)]
pub async fn delete_notification(
    State(state): State<NotificationsState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, HttpError> {
    let found = state
        .repo
        .delete(id, *user.id().as_uuid())
        .await
        .map_err(internal)?;
    if !found {
        return Err(HttpError::from(AppError::not_found("notification")));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    summary = "Get notification preferences",
    path = "/v1/notifications/preferences",
    tag = "notifications",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, body = inline(ApiResponse<PreferencesResponse>)),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
    )
)]
pub async fn get_preferences(
    State(state): State<NotificationsState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
) -> Result<Json<ApiResponse<PreferencesResponse>>, HttpError> {
    let s = state
        .repo
        .settings(*user.id().as_uuid())
        .await
        .map_err(internal)?;
    Ok(ApiResponse::ok(s.into()))
}

#[utoipa::path(
    patch,
    summary = "Update notification preferences",
    description = "Partial update: only the categories and flags sent change. `quietHours: null` turns quiet hours off.",
    path = "/v1/notifications/preferences",
    tag = "notifications",
    security(("bearer_auth" = [])),
    request_body = UpdatePreferencesRequest,
    responses(
        (status = 200, body = inline(ApiResponse<PreferencesResponse>)),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 422, description = "Invalid quiet hours", body = ErrorResponse),
    )
)]
pub async fn update_preferences(
    State(state): State<NotificationsState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Json(body): Json<UpdatePreferencesRequest>,
) -> Result<Json<ApiResponse<PreferencesResponse>>, HttpError> {
    let quiet_hours = body
        .quiet_hours
        .map(|q| q.map(|q| q.parse()).transpose())
        .transpose()
        .map_err(invalid)?;
    let changes: Vec<PreferenceChange> = body
        .categories
        .iter()
        .map(|c| PreferenceChange {
            category: c.category,
            in_app: c.in_app,
            push: c.push,
        })
        .collect();

    let user_id = *user.id().as_uuid();
    let s = persistence::transaction(&state.pool, |db| async move {
        PgNotificationRepository::with_db(db)
            .update_settings(user_id, &changes, quiet_hours)
            .await
    })
    .await
    .and_then(|r| r)
    .map_err(internal)?;
    Ok(ApiResponse::ok(s.into()))
}

// Deprecated aliases: same behaviour and response shape as before the move.

/// Most recent notifications this endpoint returned before paging existed.
const LEGACY_LIMIT: i64 = 50;

#[utoipa::path(
    get,
    summary = "List notifications (deprecated: use GET /v1/notifications)",
    path = "/v1/social/notifications",
    tag = "notifications",
    security(("bearer_auth" = [])),
    params(LegacyNotificationsQuery),
    responses(
        (status = 200, description = "The 50 most recent notifications", body = inline(ApiResponse<Vec<NotificationResponse>>)),
    )
)]
pub async fn legacy_list_notifications(
    State(state): State<NotificationsState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Query(q): Query<LegacyNotificationsQuery>,
) -> Result<Json<ApiResponse<Vec<NotificationResponse>>>, HttpError> {
    let items = state
        .repo
        .list(
            *user.id().as_uuid(),
            &ListQuery {
                limit: LEGACY_LIMIT,
                unread_only: q.unread_only.unwrap_or(false),
                ..ListQuery::default()
            },
        )
        .await
        .map_err(internal)?;
    Ok(ApiResponse::ok(items.into_iter().map(Into::into).collect()))
}

#[utoipa::path(
    post,
    summary = "Mark notification as read (deprecated: use POST /v1/notifications/{id}/read)",
    path = "/v1/social/notifications/{id}/read",
    tag = "notifications",
    security(("bearer_auth" = [])),
    params(("id" = Uuid, Path, description = "Notification ID")),
    responses((status = 204, description = "Marked as read")),
)]
pub async fn legacy_mark_read(
    State(state): State<NotificationsState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, HttpError> {
    state
        .repo
        .mark_read(id, *user.id().as_uuid())
        .await
        .map_err(internal)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    summary = "Mark all notifications as read (deprecated: use POST /v1/notifications/read-all)",
    path = "/v1/social/notifications/read-all",
    tag = "notifications",
    security(("bearer_auth" = [])),
    responses((status = 204, description = "All notifications marked as read")),
)]
pub async fn legacy_mark_all_read(
    State(state): State<NotificationsState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
) -> Result<StatusCode, HttpError> {
    state
        .repo
        .mark_all_read(*user.id().as_uuid(), Utc::now())
        .await
        .map_err(internal)?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    /// axum panics on overlapping routes when they're added.
    #[test]
    fn routes_do_not_conflict() {
        let _ = super::routes();
    }
}
