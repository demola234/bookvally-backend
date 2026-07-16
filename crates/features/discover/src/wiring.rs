use auth_kit::JwtConfig;
use cache::ConnectionManager;
use persistence::PgPool;

use crate::adapters::repository::PgDiscoverRepository;

#[derive(Clone)]
pub struct DiscoverState {
    pub repo: PgDiscoverRepository,
    pub redis: ConnectionManager,
    pub jwt: JwtConfig,
}

impl DiscoverState {
    pub fn new(db: PgPool, jwt: JwtConfig, redis: ConnectionManager) -> Self {
        Self {
            repo: PgDiscoverRepository::new(db),
            redis,
            jwt,
        }
    }
}

impl AsRef<JwtConfig> for DiscoverState {
    fn as_ref(&self) -> &JwtConfig {
        &self.jwt
    }
}
