use std::sync::Arc;

use auth_kit::JwtConfig;
use messaging::KafkaProducer;
use persistence::PgPool;

use crate::adapters::repository::PgLibraryRepository;

#[derive(Clone)]
pub struct LibraryState {
    pub repo: PgLibraryRepository,
    pub jwt: JwtConfig,
    pub kafka: Arc<KafkaProducer>,
}

impl LibraryState {
    pub fn new(pool: PgPool, jwt: JwtConfig, kafka: Arc<KafkaProducer>) -> Self {
        Self {
            repo: PgLibraryRepository::new(pool),
            jwt,
            kafka,
        }
    }
}

impl AsRef<JwtConfig> for LibraryState {
    fn as_ref(&self) -> &JwtConfig {
        &self.jwt
    }
}
