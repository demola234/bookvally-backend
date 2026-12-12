use auth_kit::{token_hash, Claims};
use cache::{ConnectionManager, TokenBlacklist};
use chrono::Utc;
use kernel::{AppError, UserId};
use sha2::{Digest, Sha256};

use crate::application::ports::AuthRepository;

pub struct RevokeSession<R> {
    pub repository: R,
    pub redis: ConnectionManager,
}

impl<R: AuthRepository> RevokeSession<R> {
    /// Logs out one device: revokes the bearer access token until it expires
    /// and the refresh token's session, and unregisters the device's push
    /// token when given. Idempotent.
    pub async fn execute(
        &self,
        user_id: UserId,
        access_token: &str,
        access_claims: &Claims,
        refresh_token: &str,
        push_token: Option<&str>,
    ) -> Result<(), AppError> {
        let refresh_hash = hex::encode(Sha256::digest(refresh_token.as_bytes()));

        if let Some(session) = self
            .repository
            .find_session_by_token_hash(&refresh_hash)
            .await
            .map_err(AppError::internal)?
        {
            if session.user_id.as_uuid() != user_id.as_uuid() {
                return Err(AppError::Forbidden);
            }
            self.repository
                .revoke_session(session.id)
                .await
                .map_err(AppError::internal)?;
        }

        // This phone should stop receiving the user's notifications.
        if let Some(token) = push_token {
            self.repository
                .delete_device_by_token(user_id, token)
                .await
                .map_err(AppError::internal)?;
        }

        // Keep the entry only as long as the token could still be used.
        let remaining = (access_claims.exp - Utc::now().timestamp()).max(1) as u64;
        TokenBlacklist::new(self.redis.clone())
            .revoke(&token_hash(access_token), remaining)
            .await
            .map_err(AppError::internal)?;

        Ok(())
    }
}
