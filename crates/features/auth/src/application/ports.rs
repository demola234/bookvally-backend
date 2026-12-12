use crate::domain::{Device, Session};
use async_trait::async_trait;
use kernel::UserId;
use uuid::Uuid;

/// What a deleted account left outside the database.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DeletedAccount {
    pub file_keys: Vec<String>,
    pub avatar_url: Option<String>,
}

#[async_trait]
pub trait AuthRepository: Send + Sync {
    // returns (user_id, handle) for existing oauth user
    async fn find_user_by_oauth(
        &self,
        provider: &str,
        provider_account_id: &str,
    ) -> anyhow::Result<Option<(UserId, String)>>;
    /// Creates the user and links the provider account. `None` when the
    /// handle is taken, so the caller retries with another one.
    async fn upsert_oauth_user(
        &self,
        provider: &str,
        provider_account_id: &str,
        email: Option<&str>,
        handle: &str,
    ) -> anyhow::Result<Option<UserId>>;

    async fn create_session(&self, session: &Session) -> anyhow::Result<()>;
    async fn find_session_by_token_hash(&self, hash: &str) -> anyhow::Result<Option<Session>>;
    /// Revokes the session if it is still active. Returns `false` when it was
    /// already revoked, so callers can detect a concurrent use of the same token.
    async fn revoke_session(&self, session_id: Uuid) -> anyhow::Result<bool>;
    /// Any session with this hash, revoked or not.
    async fn find_any_session_by_token_hash(&self, hash: &str) -> anyhow::Result<Option<Session>>;
    async fn find_session(&self, id: Uuid) -> anyhow::Result<Option<Session>>;
    /// Revokes an active session as replaced by `new_id`. `false` if it was
    /// already revoked, e.g. by a concurrent refresh.
    async fn rotate_session(&self, session_id: Uuid, new_id: Uuid) -> anyhow::Result<bool>;
    async fn revoke_all_user_sessions(&self, user_id: UserId) -> anyhow::Result<()>;

    /// Registers the device for the user. A push token belongs to one phone,
    /// so it is first taken away from any other account that registered it.
    async fn upsert_device(&self, device: &Device) -> anyhow::Result<Uuid>;

    /// Deletes the user (every user table cascades) and the books only their
    /// imports created. `None` when no such user exists.
    async fn delete_account(&self, user_id: UserId) -> anyhow::Result<Option<DeletedAccount>>;
    /// Removes the user's device with this push token. Returns whether one existed.
    async fn delete_device_by_token(
        &self,
        user_id: UserId,
        push_token: &str,
    ) -> anyhow::Result<bool>;
}

/// Identity extracted from a provider ID token whose signature, issuer,
/// audience and expiry have all been verified.
#[derive(Debug, Clone)]
pub struct VerifiedIdentity {
    /// Stable provider-side user id (the token's `sub` claim).
    pub subject: String,
    /// Only set when the provider asserts the address is verified.
    pub email: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum IdTokenError {
    #[error("unsupported or unconfigured provider: {0}")]
    UnsupportedProvider(String),
    #[error("invalid id token: {0}")]
    Invalid(String),
    #[error("provider signing keys unavailable: {0}")]
    KeysUnavailable(String),
}

/// Verifies a provider-issued OIDC ID token (Google, Apple).
#[async_trait]
pub trait IdTokenVerifier: Send + Sync {
    async fn verify(
        &self,
        provider: &str,
        id_token: &str,
    ) -> Result<VerifiedIdentity, IdTokenError>;
}
