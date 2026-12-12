use auth_kit::{encode_access, encode_refresh, JwtConfig};
use chrono::Utc;
use kernel::{AppError, EventEnvelope};
use messaging::{Outbox, AUTH_EVENTS};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::application::ports::{AuthRepository, IdTokenError, IdTokenVerifier, VerifiedIdentity};
use crate::domain::{Session, TokenPair};
use crate::events::{UserLoggedIn, UserRegistered, USER_LOGGED_IN, USER_REGISTERED};

/// Step 1 of login: verify the provider's ID token. Separate from
/// [`LoginOAuth`] so the key fetch happens outside the transaction.
pub async fn verify_identity(
    verifier: &dyn IdTokenVerifier,
    provider: &str,
    id_token: &str,
) -> Result<VerifiedIdentity, AppError> {
    verifier
        .verify(provider, id_token)
        .await
        .map_err(|e| match e {
            IdTokenError::UnsupportedProvider(p) => {
                AppError::UnprocessableEntity(format!("unsupported provider: {p}"))
            }
            IdTokenError::Invalid(reason) => {
                tracing::info!(%provider, %reason, "rejected id token");
                AppError::Unauthorized
            }
            IdTokenError::KeysUnavailable(e) => AppError::internal(e),
        })
}

/// Step 2 of login: find or create the user, open a session, and record the
/// auth event. `repository` and `outbox` must share one transaction.
pub struct LoginOAuth<R> {
    pub repository: R,
    pub jwt: JwtConfig,
    pub refresh_ttl_secs: i64,
    pub outbox: Outbox,
}

impl<R: AuthRepository> LoginOAuth<R> {
    pub async fn execute(
        &self,
        provider: String,
        identity: VerifiedIdentity,
        display_name: String,
        ip: Option<String>,
        user_agent: Option<String>,
    ) -> Result<TokenPair, AppError> {
        let provider_account_id = identity.subject;
        let email = identity.email;

        let (user_id, handle, is_new) = match self
            .repository
            .find_user_by_oauth(&provider, &provider_account_id)
            .await
            .map_err(AppError::internal)?
        {
            Some((id, handle)) => (id, handle, false),
            None => {
                let mut created = None;
                for _ in 0..HANDLE_ATTEMPTS {
                    let handle = slugify_handle(&display_name);
                    if let Some(id) = self
                        .repository
                        .upsert_oauth_user(
                            &provider,
                            &provider_account_id,
                            email.as_deref(),
                            &handle,
                        )
                        .await
                        .map_err(AppError::internal)?
                    {
                        created = Some((id, handle));
                        break;
                    }
                }
                let (id, handle) = created.ok_or_else(|| {
                    AppError::internal(anyhow::anyhow!(
                        "no free handle after {HANDLE_ATTEMPTS} tries"
                    ))
                })?;
                (id, handle, true)
            }
        };

        let access_token =
            encode_access(&self.jwt, user_id, handle.clone()).map_err(AppError::internal)?;
        let refresh_token =
            encode_refresh(&self.jwt, user_id, handle.clone()).map_err(AppError::internal)?;

        let hash = hex::encode(Sha256::digest(refresh_token.as_bytes()));
        let expires_at = Utc::now() + chrono::Duration::seconds(self.refresh_ttl_secs);

        let session = Session {
            id: Uuid::new_v4(),
            user_id,
            device_id: None,
            refresh_token_hash: hash,
            ip_address: ip,
            user_agent,
            expires_at,
            handle: Some(handle.clone()),
            revoked_at: None,
            replaced_by: None,
        };

        self.repository
            .create_session(&session)
            .await
            .map_err(AppError::internal)?;

        let user_uuid = *user_id.as_uuid();
        if is_new {
            let envelope = EventEnvelope::new(
                USER_REGISTERED,
                UserRegistered {
                    user_id: user_uuid,
                    handle,
                },
            );
            self.outbox
                .enqueue(AUTH_EVENTS, &user_uuid.to_string(), &envelope)
                .await
                .map_err(AppError::internal)?;
        } else {
            let envelope = EventEnvelope::new(USER_LOGGED_IN, UserLoggedIn { user_id: user_uuid });
            self.outbox
                .enqueue(AUTH_EVENTS, &user_uuid.to_string(), &envelope)
                .await
                .map_err(AppError::internal)?;
        }

        Ok(TokenPair {
            access_token,
            refresh_token,
            expires_in: self.jwt.access_ttl_secs,
        })
    }
}

/// A taken handle is retried with a fresh suffix.
const HANDLE_ATTEMPTS: usize = 5;
const MAX_HANDLE_LEN: usize = 20;

/// `<name>_<6 hex>`, ASCII only, at most 20 characters.
pub(crate) fn slugify_handle(display_name: &str) -> String {
    let mut base = String::new();
    for c in display_name.chars() {
        if c.is_ascii_alphanumeric() {
            base.push(c.to_ascii_lowercase());
        } else if !base.ends_with('_') {
            base.push('_');
        }
    }
    let suffix = &Uuid::new_v4().simple().to_string()[..6];
    let base = base.trim_matches('_');
    let base = if base.is_empty() { "reader" } else { base };
    let max_base = MAX_HANDLE_LEN - 1 - suffix.len();
    // ASCII only, so byte and char lengths agree.
    let base = base[..base.len().min(max_base)].trim_end_matches('_');
    format!("{base}_{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_are_short_ascii_and_never_panic() {
        for name in [
            "Ada Lovelace",
            "Zoë Ångström-Øverli the Third of Many Names",
            "李小龍",
            "🙂🙂",
            "",
            "a__b",
        ] {
            let h = slugify_handle(name);
            assert!(h.len() <= MAX_HANDLE_LEN, "{h}");
            assert!(
                h.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
                "{h}"
            );
            assert!(!h.starts_with('_') && !h.contains("__"), "{h}");
        }
        assert!(slugify_handle("Ada Lovelace").starts_with("ada_lovelace_"));
        assert!(slugify_handle("李小龍").starts_with("reader_"));
    }
}
