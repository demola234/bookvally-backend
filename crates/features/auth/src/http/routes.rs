use auth_kit::{decode_access, JwtAuthExtractor};
use axum::http::{header, HeaderMap};
use axum::{
    extract::State,
    http::StatusCode,
    routing::{delete, post},
    Json, Router,
};
use cache::TokenBlacklist;
use http_kit::{v1, ApiResponse, ErrorResponse, HttpError};
use kernel::AppError;
use messaging::Outbox;

use crate::adapters::PgAuthRepository;
use crate::application::ports::AuthRepository;
use crate::application::{
    delete_account::DeleteAccount,
    login_oauth::{verify_identity, LoginOAuth},
    refresh_token::RefreshToken,
    register_device::RegisterDevice,
    revoke_session::RevokeSession,
};
use crate::http::dto::{
    OAuthLoginRequest, RefreshRequest, RegisterDeviceRequest, RevokeRequest, TokenResponse,
    UnregisterDeviceRequest,
};
use crate::wiring::AuthState;

pub fn routes() -> Router<AuthState> {
    v1(Router::new()
        .route("/auth/oauth", post(login_oauth))
        .route("/auth/refresh", post(refresh_token))
        .route("/auth/logout", post(revoke_session))
        .route("/auth/devices", post(register_device))
        .route("/auth/devices/unregister", post(unregister_device))
        .route("/auth/account", delete(delete_account)))
}

#[utoipa::path(
    post,
    summary = "OAuth login",
    path = "/v1/auth/oauth",
    tag = "auth",
    request_body = OAuthLoginRequest,
    responses(
        (status = 200, description = "Login successful", body = inline(ApiResponse<TokenResponse>)),
        (status = 401, description = "ID token invalid, expired, or issued for another app", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
        (status = 422, description = "Unprocessable entity", body = ErrorResponse, example = json!({ "error": { "code": "UNPROCESSABLE_ENTITY", "detail": "validation failed: check request body" }, "status": 422, "message": "Unprocessable entity" })),
        (status = 500, description = "Internal server error", body = ErrorResponse, example = json!({ "error": { "code": "INTERNAL_SERVER_ERROR", "detail": "an unexpected error occurred" }, "status": 500, "message": "Something went wrong" })),
    )
)]
pub async fn login_oauth(
    State(state): State<AuthState>,
    Json(body): Json<OAuthLoginRequest>,
) -> Result<Json<ApiResponse<TokenResponse>>, HttpError> {
    let display_name = body.display_name.unwrap_or_else(|| "user".to_string());

    let identity = verify_identity(state.verifier.as_ref(), &body.provider, &body.id_token)
        .await
        .map_err(HttpError::from)?;

    let (jwt, refresh_ttl_secs, provider) =
        (state.jwt.clone(), state.refresh_ttl_secs, body.provider);
    let pair = persistence::transaction(&state.pool, |db| async move {
        LoginOAuth {
            repository: PgAuthRepository::with_db(db.clone()),
            jwt,
            refresh_ttl_secs,
            outbox: Outbox::new(db),
        }
        .execute(provider, identity, display_name, None, None)
        .await
    })
    .await
    .map_err(|e| HttpError::from(AppError::internal(e)))?
    .map_err(HttpError::from)?;

    Ok(ApiResponse::ok(TokenResponse {
        access_token: pair.access_token,
        refresh_token: pair.refresh_token,
        expires_in: pair.expires_in,
    }))
}

#[utoipa::path(
    post,
    summary = "Refresh access token",
    description = "Returns a new access and refresh token; store both. A refresh token works \
        once, except that retrying it within 30 seconds of its first use (a lost response, or \
        two requests refreshing at once) returns another valid pair instead of 401.",
    path = "/v1/auth/refresh",
    tag = "auth",
    request_body = RefreshRequest,
    responses(
        (status = 200, description = "Token refreshed", body = inline(ApiResponse<TokenResponse>)),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
        (status = 500, description = "Internal server error", body = ErrorResponse, example = json!({ "error": { "code": "INTERNAL_SERVER_ERROR", "detail": "an unexpected error occurred" }, "status": 500, "message": "Something went wrong" })),
    )
)]
pub async fn refresh_token(
    State(state): State<AuthState>,
    Json(body): Json<RefreshRequest>,
) -> Result<Json<ApiResponse<TokenResponse>>, HttpError> {
    let (jwt, refresh_ttl_secs) = (state.jwt.clone(), state.refresh_ttl_secs);
    // Rotation and the new session commit together.
    let pair = persistence::transaction(&state.pool, |db| async move {
        RefreshToken {
            repository: PgAuthRepository::with_db(db),
            jwt,
            refresh_ttl_secs,
        }
        .execute(body.refresh_token)
        .await
    })
    .await
    .map_err(|e| HttpError::from(AppError::internal(e)))?
    .map_err(HttpError::from)?;

    Ok(ApiResponse::ok(TokenResponse {
        access_token: pair.access_token,
        refresh_token: pair.refresh_token,
        expires_in: pair.expires_in,
    }))
}

#[utoipa::path(
    post,
    summary = "Revoke session",
    path = "/v1/auth/logout",
    tag = "auth",
    request_body = RevokeRequest,
    security(("bearer_auth" = [])),
    responses(
        (status = 204, description = "Session revoked"),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
        (status = 403, description = "Forbidden", body = ErrorResponse, example = json!({ "error": { "code": "FORBIDDEN", "detail": "you do not have permission to perform this action" }, "status": 403, "message": "Forbidden" })),
    )
)]
pub async fn revoke_session(
    State(state): State<AuthState>,
    JwtAuthExtractor(auth_user): JwtAuthExtractor,
    headers: HeaderMap,
    Json(body): Json<RevokeRequest>,
) -> Result<StatusCode, HttpError> {
    let access_token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(|| HttpError::from(AppError::Unauthorized))?;
    let claims = decode_access(&state.jwt, access_token)
        .map_err(|_| HttpError::from(AppError::Unauthorized))?;

    let uc = RevokeSession {
        repository: state.repo.clone(),
        redis: state.redis.clone(),
    };

    uc.execute(
        auth_user.id(),
        access_token,
        &claims,
        &body.refresh_token,
        body.push_token.as_deref(),
    )
    .await
    .map_err(HttpError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    summary = "Register device for push notifications",
    path = "/v1/auth/devices",
    tag = "auth",
    request_body = RegisterDeviceRequest,
    security(("bearer_auth" = [])),
    responses(
        (status = 204, description = "Device registered"),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
        (status = 500, description = "Internal server error", body = ErrorResponse, example = json!({ "error": { "code": "INTERNAL_SERVER_ERROR", "detail": "an unexpected error occurred" }, "status": 500, "message": "Something went wrong" })),
    )
)]
pub async fn register_device(
    State(state): State<AuthState>,
    JwtAuthExtractor(auth_user): JwtAuthExtractor,
    Json(body): Json<RegisterDeviceRequest>,
) -> Result<StatusCode, HttpError> {
    let uc = RegisterDevice {
        repository: state.repo.clone(),
    };

    uc.execute(
        auth_user.id(),
        body.platform,
        body.device_name,
        body.push_token,
        body.app_version,
    )
    .await
    .map_err(HttpError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    summary = "Unregister a device from push notifications",
    description = "Stops pushes to this push token for the signed-in user, e.g. when \
        the user turns notifications off. Logging out with `pushToken` does the same. Idempotent.",
    path = "/v1/auth/devices/unregister",
    tag = "auth",
    request_body = UnregisterDeviceRequest,
    security(("bearer_auth" = [])),
    responses(
        (status = 204, description = "Device unregistered, or was not registered"),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
    )
)]
pub async fn unregister_device(
    State(state): State<AuthState>,
    JwtAuthExtractor(auth_user): JwtAuthExtractor,
    Json(body): Json<UnregisterDeviceRequest>,
) -> Result<StatusCode, HttpError> {
    state
        .repo
        .delete_device_by_token(auth_user.id(), &body.push_token)
        .await
        .map_err(|e| HttpError::from(AppError::internal(e)))?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete,
    summary = "Delete account",
    description = "Permanently deletes the signed-in user: profile, library, progress, \
        highlights, friendships, notifications, devices and sessions, plus their imported \
        book files. Every access and refresh token stops working immediately. Signing in \
        again with the same provider account creates a new, empty account. Cannot be undone.",
    path = "/v1/auth/account",
    tag = "auth",
    security(("bearer_auth" = [])),
    responses(
        (status = 204, description = "Account deleted"),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
        (status = 404, description = "Already deleted", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "the requested resource was not found" }, "status": 404, "message": "Not found" })),
    )
)]
pub async fn delete_account(
    State(state): State<AuthState>,
    JwtAuthExtractor(auth_user): JwtAuthExtractor,
) -> Result<StatusCode, HttpError> {
    let user_id = auth_user.id();
    persistence::transaction(&state.pool, |db| async move {
        DeleteAccount {
            repository: PgAuthRepository::with_db(db.clone()),
            outbox: Outbox::new(db),
        }
        .execute(user_id)
        .await
    })
    .await
    .map_err(|e| HttpError::from(AppError::internal(e)))?
    .map_err(HttpError::from)?;

    // Sessions are gone with the user; this also stops the access tokens
    // still in flight on other devices.
    if let Err(e) = TokenBlacklist::new(state.redis.clone())
        .revoke_user(&user_id.as_uuid().to_string(), state.access_ttl_secs)
        .await
    {
        tracing::error!(user_id = %user_id.as_uuid(), "account deleted but token revocation failed: {e:#}");
    }
    Ok(StatusCode::NO_CONTENT)
}
