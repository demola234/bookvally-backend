use axum::{
    extract::{FromRequestParts, OptionalFromRequestParts},
    http::request::Parts,
};
use http_kit::HttpError;
use kernel::{AppError, AuthUser, UserId};
use std::future::Future;

use crate::jwt::{decode_access, token_hash, JwtConfig};

pub struct JwtAuthExtractor(pub AuthUser);

/// Renders as the standard 401 error body, like every other error.
type Rejection = HttpError;

fn reject() -> Rejection {
    HttpError::from(AppError::Unauthorized)
}

fn bearer_token(parts: &Parts) -> Option<String> {
    parts
        .headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|t| t.to_owned())
}

/// Validates an access token: signature, expiry, type, and not revoked.
async fn authenticate(config: JwtConfig, token: String) -> Result<JwtAuthExtractor, Rejection> {
    let claims = decode_access(&config, &token).map_err(|_| reject())?;

    // Fails open on a Redis error: tokens are short-lived, and a Redis outage
    // shouldn't take down every authenticated route.
    if let Some(redis) = config.revocations.clone() {
        match cache::TokenBlacklist::new(redis)
            .is_revoked_for(&token_hash(&token), &claims.sub)
            .await
        {
            Ok(true) => return Err(reject()),
            Ok(false) => {}
            Err(e) => tracing::error!("token revocation check failed, allowing request: {e:#}"),
        }
    }

    let user_id: UserId = claims.sub.parse().map_err(|_| reject())?;
    Ok(JwtAuthExtractor(AuthUser::new(user_id, claims.handle)))
}

impl<S> FromRequestParts<S> for JwtAuthExtractor
where
    S: Send + Sync + AsRef<JwtConfig>,
{
    type Rejection = Rejection;

    fn from_request_parts(
        parts: &mut Parts,
        state: &S,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        // Clone config before async block so no &S reference crosses await
        let config = state.as_ref().clone();
        let token = bearer_token(parts);

        async move { authenticate(config, token.ok_or_else(reject)?).await }
    }
}

/// `Option<JwtAuthExtractor>` for routes that work signed in or out: no
/// `Authorization` header is `None`, but an invalid token is still a 401.
impl<S> OptionalFromRequestParts<S> for JwtAuthExtractor
where
    S: Send + Sync + AsRef<JwtConfig>,
{
    type Rejection = Rejection;

    fn from_request_parts(
        parts: &mut Parts,
        state: &S,
    ) -> impl Future<Output = Result<Option<Self>, Self::Rejection>> + Send {
        let config = state.as_ref().clone();
        let has_header = parts
            .headers
            .contains_key(axum::http::header::AUTHORIZATION);
        let token = bearer_token(parts);

        async move {
            match (has_header, token) {
                (false, _) => Ok(None),
                (true, None) => Err(reject()),
                (true, Some(t)) => authenticate(config, t).await.map(Some),
            }
        }
    }
}
