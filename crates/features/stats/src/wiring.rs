use auth_kit::JwtConfig;
use persistence::PgPool;

use crate::adapters::repository::PgStatsRepository;

#[derive(Clone)]
pub struct StatsState {
    pub repo: PgStatsRepository,
    pub jwt: JwtConfig,
}

impl StatsState {
    pub fn new(db: PgPool, jwt: JwtConfig) -> Self {
        Self {
            repo: PgStatsRepository::new(db),
            jwt,
        }
    }
}

impl AsRef<JwtConfig> for StatsState {
    fn as_ref(&self) -> &JwtConfig {
        &self.jwt
    }
}
