use auth_kit::JwtAuthExtractor;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{delete, get, post, put},
    Json, Router,
};
use http_kit::{v1, ApiResponse, ErrorResponse, HttpError};
use kernel::AppError;
use messaging::{Outbox, SOCIAL_EVENT};
use uuid::Uuid;

use crate::adapters::repository::PgSocialRepository;
use crate::application::accept_invite::AcceptInvite;
use crate::application::manage_friendship::{RemoveFriend, RespondToFriendRequest};
use crate::application::{add_friend::AddFriend, ports::SocialRepository, send_invite::SendInvite};
use crate::domain::{FriendshipStatus, InviteChannel};
use crate::events::{FriendRequested, FRIEND_REQUESTED};
use crate::http::dto::*;
use crate::wiring::SocialState;

pub fn routes() -> Router<SocialState> {
    v1(Router::new()
        // Friends
        .route("/social/friends", get(list_friends).post(add_friend))
        .route("/social/friends/pending", get(list_pending))
        .route("/social/users/{handle}", get(find_user))
        .route("/social/friends/{friendship_id}", delete(remove_friend))
        .route(
            "/social/friends/{friendship_id}/respond",
            put(respond_friend),
        )
        // Invites
        .route("/social/invites", get(list_invites).post(create_invite))
        .route("/social/invites/{code}/accept", post(accept_invite))
        // Notifications
        .route("/social/notifications", get(list_notifications))
        .route("/social/notifications/read-all", post(mark_all_read))
        .route("/social/notifications/{id}/read", post(mark_read)))
}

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
    let friends = state
        .repo
        .list_friends(user_id)
        .await
        .map_err(AppError::internal)
        .map_err(HttpError::from)?;
    Ok(ApiResponse::ok(
        friends.into_iter().map(FriendResponse::from).collect(),
    ))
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
        (status = 404, description = "No such active user, or one of you has blocked the other", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "user" }, "status": 404, "message": "Not found" })),
        (status = 422, description = "Yourself, or a request or friendship already exists (a declined request can be sent again)", body = ErrorResponse, example = json!({ "error": { "code": "UNPROCESSABLE_ENTITY", "detail": "friend request already exists or already friends" }, "status": 422, "message": "Unprocessable entity" })),
    )
)]
pub async fn add_friend(
    State(state): State<SocialState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Json(body): Json<AddFriendRequest>,
) -> Result<StatusCode, HttpError> {
    let requester_id = *user.id().as_uuid();
    // The request and its friend.requested event commit together.
    persistence::transaction(&state.pool, |db| async move {
        let friendship = AddFriend {
            repository: PgSocialRepository::with_db(db.clone()),
        }
        .execute(requester_id, body.addressee_id, body.context)
        .await?;
        let event = kernel::EventEnvelope::new(
            FRIEND_REQUESTED,
            FriendRequested {
                friendship_id: friendship.id,
                requester_id: friendship.requester_id,
                addressee_id: friendship.addressee_id,
            },
        );
        Outbox::new(db)
            .enqueue(SOCIAL_EVENT, &friendship.addressee_id.to_string(), &event)
            .await
            .map_err(AppError::internal)
    })
    .await
    .map_err(|e| HttpError::from(AppError::internal(e)))?
    .map_err(HttpError::from)?;
    Ok(StatusCode::CREATED)
}

#[utoipa::path(
    get,
    summary = "Find a user by handle",
    path = "/v1/social/users/{handle}",
    tag = "social",
    description = "Exact handle match, case-insensitive, whatever the user's profile visibility, so people can be found to befriend. Returns only a minimal card; the profile and streak keep their own visibility rules. No partial or prefix search.",
    security(("bearer_auth" = [])),
    params(("handle" = String, Path, description = "The user's handle, e.g. ada_3f9a1c")),
    responses(
        (status = 200, description = "The user's card and relationship to the caller", body = inline(ApiResponse<UserCardResponse>)),
        (status = 404, description = "No such active user, or one of you has blocked the other", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "user" }, "status": 404, "message": "Not found" })),
    )
)]
pub async fn find_user(
    State(state): State<SocialState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path(handle): Path<String>,
) -> Result<Json<ApiResponse<UserCardResponse>>, HttpError> {
    let handle = handle.trim().trim_start_matches('@');
    let not_found = || HttpError::from(AppError::not_found("user"));
    if handle.is_empty() || handle.chars().count() > 40 {
        return Err(not_found());
    }
    let card = state
        .repo
        .find_user_card(*user.id().as_uuid(), handle)
        .await
        .map_err(AppError::internal)
        .map_err(HttpError::from)?
        .ok_or_else(not_found)?;
    Ok(ApiResponse::ok(UserCardResponse::from(card)))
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
    let pending = state
        .repo
        .list_pending_requests(user_id)
        .await
        .map_err(AppError::internal)
        .map_err(HttpError::from)?;
    Ok(ApiResponse::ok(
        pending.into_iter().map(FriendResponse::from).collect(),
    ))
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
        (status = 404, description = "No such request involving you", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "friend request" }, "status": 404, "message": "Not found" })),
        (status = 422, description = "Invalid status, you sent this request, or it was already answered", body = ErrorResponse, example = json!({ "error": { "code": "UNPROCESSABLE_ENTITY", "detail": "validation failed: check request body" }, "status": 422, "message": "Unprocessable entity" })),
    )
)]
pub async fn respond_friend(
    State(state): State<SocialState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path(friendship_id): Path<Uuid>,
    Json(body): Json<RespondFriendRequest>,
) -> Result<Json<ApiResponse<FriendResponse>>, HttpError> {
    let status = FriendshipStatus::try_from(body.status.clone()).map_err(|_| {
        HttpError::from(AppError::UnprocessableEntity(format!(
            "invalid status: {}",
            body.status
        )))
    })?;
    let caller = *user.id().as_uuid();
    // Status change and its friend.accepted event commit together.
    let friendship = persistence::transaction(&state.pool, |db| async move {
        RespondToFriendRequest {
            repository: PgSocialRepository::with_db(db.clone()),
            outbox: Outbox::new(db),
        }
        .execute(caller, friendship_id, status)
        .await
    })
    .await
    .map_err(|e| HttpError::from(AppError::internal(e)))?
    .map_err(HttpError::from)?;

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
        (status = 404, description = "No such friendship involving you", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "friendship" }, "status": 404, "message": "Not found" })),
    )
)]
pub async fn remove_friend(
    State(state): State<SocialState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path(friendship_id): Path<Uuid>,
) -> Result<StatusCode, HttpError> {
    RemoveFriend {
        repository: state.repo.clone(),
    }
    .execute(*user.id().as_uuid(), friendship_id)
    .await
    .map_err(HttpError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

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
) -> Result<(StatusCode, Json<ApiResponse<InviteResponse>>), HttpError> {
    let inviter_id = *user.id().as_uuid();
    let channel = InviteChannel::try_from(body.channel.clone()).map_err(|_| {
        HttpError::from(AppError::UnprocessableEntity(format!(
            "invalid channel: {}",
            body.channel
        )))
    })?;
    let uc = SendInvite {
        repository: state.repo.clone(),
    };
    let invite = uc
        .execute(inviter_id, channel, body.invited_email)
        .await
        .map_err(HttpError::from)?;
    Ok(ApiResponse::created(InviteResponse::from(invite)))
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
    let invites = state
        .repo
        .list_invites(user_id)
        .await
        .map_err(AppError::internal)
        .map_err(HttpError::from)?;
    Ok(ApiResponse::ok(
        invites.into_iter().map(InviteResponse::from).collect(),
    ))
}

#[utoipa::path(
    post,
    summary = "Accept invite",
    path = "/v1/social/invites/{code}/accept",
    tag = "social",
    security(("bearer_auth" = [])),
    params(("code" = String, Path, description = "Invite code")),
    responses(
        (status = 200, description = "Invite accepted; the inviter and the caller are now friends", body = inline(ApiResponse<AcceptInviteResponse>)),
        (status = 422, description = "Accepting your own invite", body = ErrorResponse, example = json!({ "error": { "code": "UNPROCESSABLE_ENTITY", "detail": "you can't accept your own invite" }, "status": 422, "message": "Unprocessable entity" })),
        (status = 404, description = "Invite not found or already used", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "the requested resource was not found" }, "status": 404, "message": "Not found" })),
    )
)]
pub async fn accept_invite(
    State(state): State<SocialState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path(code): Path<String>,
) -> Result<Json<ApiResponse<AcceptInviteResponse>>, HttpError> {
    let user_id = *user.id().as_uuid();
    // Invite, friendship and the friend.accepted event commit together.
    let (invite, friendship) = persistence::transaction(&state.pool, |db| async move {
        AcceptInvite {
            repository: PgSocialRepository::with_db(db.clone()),
            outbox: Outbox::new(db),
        }
        .execute(user_id, &code)
        .await
    })
    .await
    .map_err(|e| HttpError::from(AppError::internal(e)))?
    .map_err(HttpError::from)?;
    Ok(ApiResponse::ok(AcceptInviteResponse {
        invite: InviteResponse::from(invite),
        friendship_id: friendship.map(|f| f.id),
    }))
}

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
    Ok(ApiResponse::ok(
        notifs.into_iter().map(NotificationResponse::from).collect(),
    ))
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
    state
        .repo
        .mark_all_notifications_read(user_id)
        .await
        .map_err(AppError::internal)
        .map_err(HttpError::from)?;
    Ok(StatusCode::NO_CONTENT)
}
