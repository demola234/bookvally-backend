use std::sync::Arc;

use auth_kit::JwtConfig;
use cache::ConnectionManager;
use messaging::KafkaProducer;
use persistence::PgPool;

use crate::adapters::repository::PgGamificationRepository;

#[derive(Clone)]
pub struct GamificationState {
    pub repo: PgGamificationRepository,
    pub pool: PgPool,
    pub jwt: JwtConfig,
    pub kafka: Arc<KafkaProducer>,
    pub redis: ConnectionManager,
}

impl GamificationState {
    pub fn new(
        db: PgPool,
        jwt: JwtConfig,
        kafka: Arc<KafkaProducer>,
        redis: ConnectionManager,
    ) -> Self {
        Self {
            repo: PgGamificationRepository::new(db.clone()),
            pool: db,
            jwt,
            kafka,
            redis,
        }
    }
}

impl AsRef<JwtConfig> for GamificationState {
    fn as_ref(&self) -> &JwtConfig {
        &self.jwt
    }
}
