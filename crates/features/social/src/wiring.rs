use std::sync::Arc;

use auth_kit::JwtConfig;
use messaging::KafkaProducer;
use persistence::PgPool;

use crate::adapters::push_gateway::NoopPushGateway;
use crate::adapters::repository::PgSocialRepository;

#[derive(Clone)]
pub struct SocialState {
    pub repo: PgSocialRepository,
    pub push: NoopPushGateway,
    pub jwt: JwtConfig,
    pub kafka: Arc<KafkaProducer>,
}

impl SocialState {
    pub fn new(db: PgPool, jwt: JwtConfig, kafka: Arc<KafkaProducer>) -> Self {
        Self {
            repo: PgSocialRepository::new(db),
            push: NoopPushGateway,
            jwt,
            kafka,
        }
    }
}

impl AsRef<JwtConfig> for SocialState {
    fn as_ref(&self) -> &JwtConfig {
        &self.jwt
    }
}
