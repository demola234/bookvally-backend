use auth_kit::JwtConfig;
use persistence::PgPool;

use crate::adapters::repository::PgSocialRepository;

#[derive(Clone)]
pub struct SocialState {
    pub repo: PgSocialRepository,
    pub jwt: JwtConfig,
    /// For request handlers that write and enqueue events in one transaction.
    pub pool: PgPool,
}

impl SocialState {
    pub fn new(db: PgPool, jwt: JwtConfig) -> Self {
        Self {
            repo: PgSocialRepository::new(db.clone()),
            jwt,
            pool: db,
        }
    }
}

impl AsRef<JwtConfig> for SocialState {
    fn as_ref(&self) -> &JwtConfig {
        &self.jwt
    }
}
