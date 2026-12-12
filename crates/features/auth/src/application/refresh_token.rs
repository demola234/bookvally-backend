use auth_kit::{encode_access, encode_refresh, JwtConfig};
use chrono::Utc;
use kernel::AppError;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::application::ports::AuthRepository;
use crate::domain::{Session, TokenPair};

/// How long a rotated refresh token can still be retried.
pub const REFRESH_GRACE_SECS: i64 = 30;

pub struct RefreshToken<R> {
    pub repository: R,
    pub jwt: JwtConfig,
    pub refresh_ttl_secs: i64,
}

impl<R: AuthRepository> RefreshToken<R> {
    /// Rotates a refresh token; each one works once, except that a retry
    /// within [`REFRESH_GRACE_SECS`] of its rotation gets a fresh pair too, so
    /// a lost response or two concurrent refreshes don't sign the user out.
    /// Run in a transaction. Sessions are read from Postgres, not a cache, so
    /// logout revocations are always seen.
    pub async fn execute(&self, token: String) -> Result<TokenPair, AppError> {
        let hash = hex::encode(Sha256::digest(token.as_bytes()));
        let new_id = Uuid::new_v4();

        let session = self
            .repository
            .find_any_session_by_token_hash(&hash)
            .await
            .map_err(AppError::internal)?
            .ok_or(AppError::Unauthorized)?;

        // Atomic, so of concurrent refreshes only one rotates; the others
        // re-read the session and go through the grace check.
        let rotated = session.is_valid()
            && self
                .repository
                .rotate_session(session.id, new_id)
                .await
                .map_err(AppError::internal)?;
        let session = if rotated {
            session
        } else {
            let session = self
                .repository
                .find_session(session.id)
                .await
                .map_err(AppError::internal)?
                .ok_or(AppError::Unauthorized)?;
            let replacement = match session.replaced_by {
                Some(id) => self
                    .repository
                    .find_session(id)
                    .await
                    .map_err(AppError::internal)?,
                None => None,
            };
            if !session.retry_within_grace(replacement.as_ref(), REFRESH_GRACE_SECS, Utc::now()) {
                return Err(AppError::Unauthorized);
            }
            session
        };

        let handle = session.handle.clone().ok_or(AppError::Unauthorized)?;
        let access_token = encode_access(&self.jwt, session.user_id, handle.clone())
            .map_err(AppError::internal)?;
        let refresh_token =
            encode_refresh(&self.jwt, session.user_id, handle).map_err(AppError::internal)?;

        let new_session = Session {
            id: new_id,
            user_id: session.user_id,
            device_id: session.device_id,
            refresh_token_hash: hex::encode(Sha256::digest(refresh_token.as_bytes())),
            ip_address: session.ip_address,
            user_agent: session.user_agent,
            expires_at: Utc::now() + chrono::Duration::seconds(self.refresh_ttl_secs),
            handle: session.handle,
            revoked_at: None,
            replaced_by: None,
        };

        self.repository
            .create_session(&new_session)
            .await
            .map_err(AppError::internal)?;

        Ok(TokenPair {
            access_token,
            refresh_token,
            expires_in: self.jwt.access_ttl_secs,
        })
    }
}
