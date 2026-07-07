use auth_kit::{encode_access, encode_refresh, JwtConfig};
use cache::cache::{del, get_json, set_json};
use cache::ConnectionManager;
use chrono::Utc;
use kernel::AppError;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::application::ports::AuthRepository;
use crate::domain::{Session, TokenPair};

pub struct RefreshToken<R> {
    pub repository: R,
    pub jwt: JwtConfig,
    pub refresh_ttl_secs: i64,
    pub redis: ConnectionManager,
}

impl<R: AuthRepository> RefreshToken<R> {
    pub async fn execute(&self, token: String) -> Result<TokenPair, AppError> {
        let hash = hex::encode(Sha256::digest(token.as_bytes()));
        let cache_key = format!("session:{hash}");
        let mut redis = self.redis.clone();

        // Check Redis before hitting PG.
        let session: Session = match get_json::<Session>(&mut redis, &cache_key)
            .await
            .ok()
            .flatten()
        {
            Some(s) => s,
            None => match self
                .repository
                .find_session_by_token_hash(&hash)
                .await
                .map_err(AppError::internal)?
            {
                Some(s) => s,
                None => return Err(AppError::Unauthorized),
            },
        };

        if !session.is_valid() {
            // Evict invalid entry if it was cached.
            let _ = del(&mut redis, &cache_key).await;
            return Err(AppError::Unauthorized);
        }

        self.repository
            .revoke_session(session.id)
            .await
            .map_err(AppError::internal)?;
        // Remove the old session from cache immediately after revoke.
        let _ = del(&mut redis, &cache_key).await;

        let handle = session.handle.clone().ok_or(AppError::Unauthorized)?;
        let access_token = encode_access(&self.jwt, session.user_id, handle.clone())
            .map_err(AppError::internal)?;
        let refresh_token =
            encode_refresh(&self.jwt, session.user_id, handle).map_err(AppError::internal)?;

        let new_hash = hex::encode(Sha256::digest(refresh_token.as_bytes()));
        let expires_at = Utc::now() + chrono::Duration::seconds(self.refresh_ttl_secs);

        let new_session = Session {
            id: Uuid::new_v4(),
            user_id: session.user_id,
            device_id: session.device_id,
            refresh_token_hash: new_hash.clone(),
            ip_address: session.ip_address,
            user_agent: session.user_agent,
            expires_at,
            handle: session.handle,
            revoked_at: None,
        };

        self.repository
            .create_session(&new_session)
            .await
            .map_err(AppError::internal)?;

        // Cache the new session so the next refresh skips PG.
        let _ = set_json(
            &mut redis,
            &format!("session:{new_hash}"),
            &new_session,
            self.refresh_ttl_secs as usize,
        )
        .await;

        Ok(TokenPair {
            access_token,
            refresh_token,
            expires_in: self.refresh_ttl_secs,
        })
    }
}
