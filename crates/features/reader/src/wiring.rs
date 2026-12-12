use auth_kit::JwtConfig;
use persistence::PgPool;

use crate::adapters::repository::PgReaderRepository;

#[derive(Clone)]
pub struct ReaderState {
    pub repo: PgReaderRepository,
    pub jwt: JwtConfig,
    /// For request handlers that write and enqueue events in one transaction.
    pub pool: PgPool,
}

impl ReaderState {
    pub fn new(pool: PgPool, jwt: JwtConfig) -> Self {
        Self {
            repo: PgReaderRepository::new(pool.clone()),
            jwt,
            pool,
        }
    }
}

impl AsRef<JwtConfig> for ReaderState {
    fn as_ref(&self) -> &JwtConfig {
        &self.jwt
    }
}
