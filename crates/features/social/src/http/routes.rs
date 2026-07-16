use auth_kit::JwtAuthExtractor;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{delete, get, post, put},
    Json, Router,
};
use chrono::Utc;
use http_kit::{v1, HttpError, ApiResponse, ErrorResponse};
use kernel::AppError;
use messaging::SOCIAL_EVENT;
use uuid::Uuid;

use crate::application::{
    add_friend::AddFriend,
    ports::SocialRepository,
    send_invite::SendInvite,
};
use crate::domain::{FriendshipStatus, InviteChannel};
use crate::events::{FriendAccepted, FRIEND_ACCEPTED};
use crate::http::dto::*;
use crate::wiring::SocialState;

pub fn routes() -> Router<SocialState> {
    v1(Router::new()
        // Friends
        .route("/social/friends", get(list_friends).post(add_friend))
        .route("/social/friends/pending", get(list_pending))
        .route("/social/friends/{friendship_id}", delete(remove_friend))
        .route("/social/friends/{friendship_id}/respond", put(respond_friend))
        // Invites
        .route("/social/invites", get(list_invites).post(create_invite))
        .route("/social/invites/{code}/accept", post(accept_invite))
        // Notifications
        .route("/social/notifications", get(list_notifications))
        .route("/social/notifications/read-all", post(mark_all_read))
        .route("/social/notifications/{id}/read", post(mark_read)))
}

// ── Friends ───────────────────────────────────────────────────────────────────

#[utoipa::path(
    get,
    summary = "List friends",
    path = "/v1/social/friends",
    tag = "social",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Accepted friends list", body = inline(ApiResponse<Vec<FriendResponse>>)),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
    )
)]
pub async fn list_friends(
    State(state): State<SocialState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
) -> Result<Json<ApiResponse<Vec<FriendResponse>>>, HttpError> {
    let user_id = *user.id().as_uuid();
    let friends = state.repo.list_friends(user_id).await.map_err(AppError::internal).map_err(HttpError::from)?;
    Ok(ApiResponse::ok(friends.into_iter().map(FriendResponse::from).collect()))
}

#[utoipa::path(
    post,
    summary = "Send friend request",
    path = "/v1/social/friends",
    tag = "social",
    security(("bearer_auth" = [])),
    request_body = AddFriendRequest,
    responses(
        (status = 201, description = "Friend request sent"),
        (status = 409, description = "Request already exists", body = ErrorResponse, example = json!({ "error": { "code": "CONFLICT", "detail": "resource already exists" }, "status": 409, "message": "Conflict" })),
        (status = 422, description = "Cannot add yourself", body = ErrorResponse, example = json!({ "error": { "code": "UNPROCESSABLE_ENTITY", "detail": "validation failed: check request body" }, "status": 422, "message": "Unprocessable entity" })),
    )
)]
pub async fn add_friend(
    State(state): State<SocialState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Json(body): Json<AddFriendRequest>,
) -> Result<StatusCode, HttpError> {
    let requester_id = *user.id().as_uuid();
    let uc = AddFriend { repository: state.repo.clone() };
    uc.execute(requester_id, body.addressee_id, body.context)
        .await
        .map_err(HttpError::from)?;
    Ok(StatusCode::CREATED)
}

#[utoipa::path(
    get,
    summary = "List pending friend requests",
    path = "/v1/social/friends/pending",
    tag = "social",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Incoming pending friend requests", body = inline(ApiResponse<Vec<FriendResponse>>)),
    )
)]
pub async fn list_pending(
    State(state): State<SocialState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
) -> Result<Json<ApiResponse<Vec<FriendResponse>>>, HttpError> {
    let user_id = *user.id().as_uuid();
    let pending = state.repo.list_pending_requests(user_id).await.map_err(AppError::internal).map_err(HttpError::from)?;
    Ok(ApiResponse::ok(pending.into_iter().map(FriendResponse::from).collect()))
}

#[utoipa::path(
    put,
    summary = "Accept or decline friend request",
    path = "/v1/social/friends/{friendship_id}/respond",
    tag = "social",
    security(("bearer_auth" = [])),
    params(("friendship_id" = Uuid, Path, description = "Friendship ID")),
    request_body = RespondFriendRequest,
    responses(
        (status = 200, description = "Response recorded", body = inline(ApiResponse<FriendResponse>)),
        (status = 422, description = "Invalid status value", body = ErrorResponse, example = json!({ "error": { "code": "UNPROCESSABLE_ENTITY", "detail": "validation failed: check request body" }, "status": 422, "message": "Unprocessable entity" })),
    )
)]
pub async fn respond_friend(
    State(state): State<SocialState>,
    JwtAuthExtractor(_user): JwtAuthExtractor,
    Path(friendship_id): Path<Uuid>,
    Json(body): Json<RespondFriendRequest>,
) -> Result<Json<ApiResponse<FriendResponse>>, HttpError> {
    let status = FriendshipStatus::try_from(body.status.clone())
        .map_err(|_| HttpError::from(AppError::UnprocessableEntity(format!("invalid status: {}", body.status))))?;
    let friendship = state
        .repo
        .respond_to_friend_request(friendship_id, status)
        .await
        .map_err(AppError::internal)
        .map_err(HttpError::from)?;

    if friendship.status == FriendshipStatus::Accepted {
        let event = kernel::EventEnvelope::new(
            FRIEND_ACCEPTED,
            FriendAccepted {
                requester_id: friendship.requester_id,
                addressee_id: friendship.addressee_id,
                friendship_id: friendship.id,
                accepted_at: Utc::now(),
            },
        );
        if let Err(e) = state
            .kafka
            .publish(SOCIAL_EVENT, &friendship.requester_id.to_string(), &event)
            .await
        {
            tracing::warn!("failed to publish friend.accepted: {e}");
        }
    }

    let profile = crate::domain::FriendProfile {
        user_id: friendship.requester_id,
        display_name: None,
        avatar_url: None,
        friendship_id: friendship.id,
        status: friendship.status,
        created_at: friendship.created_at,
    };
    Ok(ApiResponse::ok(FriendResponse::from(profile)))
}

#[utoipa::path(
    delete,
    summary = "Remove friend",
    path = "/v1/social/friends/{friendship_id}",
    tag = "social",
    security(("bearer_auth" = [])),
    params(("friendship_id" = Uuid, Path, description = "Friendship ID")),
    responses(
        (status = 204, description = "Friendship removed"),
    )
)]
pub async fn remove_friend(
    State(state): State<SocialState>,
    JwtAuthExtractor(_user): JwtAuthExtractor,
    Path(friendship_id): Path<Uuid>,
) -> Result<StatusCode, HttpError> {
    state.repo.remove_friend(friendship_id).await.map_err(AppError::internal).map_err(HttpError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

// ── Invites ───────────────────────────────────────────────────────────────────

#[utoipa::path(
    post,
    summary = "Create invite link",
    path = "/v1/social/invites",
    tag = "social",
    security(("bearer_auth" = [])),
    request_body = CreateInviteRequest,
    responses(
        (status = 201, description = "Invite created", body = inline(ApiResponse<InviteResponse>)),
        (status = 422, description = "Email required for email channel", body = ErrorResponse, example = json!({ "error": { "code": "UNPROCESSABLE_ENTITY", "detail": "validation failed: check request body" }, "status": 422, "message": "Unprocessable entity" })),
    )
)]
pub async fn create_invite(
    State(state): State<SocialState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Json(body): Json<CreateInviteRequest>,
) -> Result<(StatusCode, Json<InviteResponse>), HttpError> {
    let inviter_id = *user.id().as_uuid();
    let channel = InviteChannel::try_from(body.channel.clone())
        .map_err(|_| HttpError::from(AppError::UnprocessableEntity(format!("invalid channel: {}", body.channel))))?;
    let uc = SendInvite { repository: state.repo.clone() };
    let invite = uc.execute(inviter_id, channel, body.invited_email).await.map_err(HttpError::from)?;
    Ok((StatusCode::CREATED, Json(InviteResponse::from(invite))))
}

#[utoipa::path(
    get,
    summary = "List my invites",
    path = "/v1/social/invites",
    tag = "social",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "User's invites", body = inline(ApiResponse<Vec<InviteResponse>>)),
    )
)]
pub async fn list_invites(
    State(state): State<SocialState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
) -> Result<Json<ApiResponse<Vec<InviteResponse>>>, HttpError> {
    let user_id = *user.id().as_uuid();
    let invites = state.repo.list_invites(user_id).await.map_err(AppError::internal).map_err(HttpError::from)?;
    Ok(ApiResponse::ok(invites.into_iter().map(InviteResponse::from).collect()))
}

#[utoipa::path(
    post,
    summary = "Accept invite",
    path = "/v1/social/invites/{code}/accept",
    tag = "social",
    security(("bearer_auth" = [])),
    params(("code" = String, Path, description = "Invite code")),
    responses(
        (status = 200, description = "Invite accepted", body = inline(ApiResponse<InviteResponse>)),
        (status = 404, description = "Invite not found or already used", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "the requested resource was not found" }, "status": 404, "message": "Not found" })),
    )
)]
pub async fn accept_invite(
    State(state): State<SocialState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path(code): Path<String>,
) -> Result<Json<ApiResponse<InviteResponse>>, HttpError> {
    let user_id = *user.id().as_uuid();
    let invite = state
        .repo
        .accept_invite(&code, user_id)
        .await
        .map_err(AppError::internal)
        .map_err(HttpError::from)?;
    Ok(ApiResponse::ok(InviteResponse::from(invite)))
}

// ── Notifications ─────────────────────────────────────────────────────────────

#[utoipa::path(
    get,
    summary = "List notifications",
    path = "/v1/social/notifications",
    tag = "social",
    security(("bearer_auth" = [])),
    params(NotificationsQuery),
    responses(
        (status = 200, description = "User notifications", body = inline(ApiResponse<Vec<NotificationResponse>>)),
    )
)]
pub async fn list_notifications(
    State(state): State<SocialState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Query(q): Query<NotificationsQuery>,
) -> Result<Json<ApiResponse<Vec<NotificationResponse>>>, HttpError> {
    let user_id = *user.id().as_uuid();
    let notifs = state
        .repo
        .list_notifications(user_id, q.unread_only.unwrap_or(false))
        .await
        .map_err(AppError::internal)
        .map_err(HttpError::from)?;
    Ok(ApiResponse::ok(notifs.into_iter().map(NotificationResponse::from).collect()))
}

#[utoipa::path(
    post,
    summary = "Mark notification as read",
    path = "/v1/social/notifications/{id}/read",
    tag = "social",
    security(("bearer_auth" = [])),
    params(("id" = Uuid, Path, description = "Notification ID")),
    responses(
        (status = 204, description = "Marked as read"),
    )
)]
pub async fn mark_read(
    State(state): State<SocialState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path(notification_id): Path<Uuid>,
) -> Result<StatusCode, HttpError> {
    let user_id = *user.id().as_uuid();
    state
        .repo
        .mark_notification_read(notification_id, user_id)
        .await
        .map_err(AppError::internal)
        .map_err(HttpError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    summary = "Mark all notifications as read",
    path = "/v1/social/notifications/read-all",
    tag = "social",
    security(("bearer_auth" = [])),
    responses(
        (status = 204, description = "All notifications marked as read"),
    )
)]
pub async fn mark_all_read(
    State(state): State<SocialState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
) -> Result<StatusCode, HttpError> {
    let user_id = *user.id().as_uuid();
    state.repo.mark_all_notifications_read(user_id).await.map_err(AppError::internal).map_err(HttpError::from)?;
    Ok(StatusCode::NO_CONTENT)
}
