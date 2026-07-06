use auth_kit::JwtConfig;
use persistence::PgPool;

use crate::adapters::push_gateway::NoopPushGateway;
use crate::adapters::repository::PgSocialRepository;

#[derive(Clone)]
pub struct SocialState {
    pub repo: PgSocialRepository,
    pub push: NoopPushGateway,
    pub jwt: JwtConfig,
}

impl SocialState {
    pub fn new(db: PgPool, jwt: JwtConfig) -> Self {
        Self {
            repo: PgSocialRepository::new(db),
            push: NoopPushGateway,
            jwt,
        }
    }
}

impl AsRef<JwtConfig> for SocialState {
    fn as_ref(&self) -> &JwtConfig {
        &self.jwt
    }
}
