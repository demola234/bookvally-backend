use auth_kit::JwtConfig;
use cache::ConnectionManager;
use persistence::PgPool;

use crate::adapters::repository::PgStatsRepository;

#[derive(Clone)]
pub struct StatsState {
    pub repo: PgStatsRepository,
    pub redis: ConnectionManager,
    pub jwt: JwtConfig,
}

impl StatsState {
    pub fn new(db: PgPool, jwt: JwtConfig, redis: ConnectionManager) -> Self {
        Self {
            repo: PgStatsRepository::new(db),
            redis,
            jwt,
        }
    }
}

impl AsRef<JwtConfig> for StatsState {
    fn as_ref(&self) -> &JwtConfig {
        &self.jwt
    }
}
