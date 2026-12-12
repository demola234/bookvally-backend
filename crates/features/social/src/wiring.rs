use std::sync::Arc;

use auth_kit::JwtConfig;
use persistence::PgPool;

use crate::adapters::repository::PgSocialRepository;
use crate::application::ports::PushGateway;

#[derive(Clone)]
pub struct SocialState {
    pub repo: PgSocialRepository,
    pub push: Arc<dyn PushGateway>,
    pub jwt: JwtConfig,
    /// For request handlers that write and enqueue events in one transaction.
    pub pool: PgPool,
}

impl SocialState {
    pub fn new(db: PgPool, jwt: JwtConfig, push: Arc<dyn PushGateway>) -> Self {
        Self {
            repo: PgSocialRepository::new(db.clone()),
            push,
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
