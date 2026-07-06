use std::sync::Arc;

use auth_kit::JwtConfig;
use persistence::PgPool;
use rust_decimal::Decimal;

use crate::adapters::repository::PgStreakRepository;

#[derive(Clone)]
pub struct StreaksState {
    pub repo: Arc<PgStreakRepository>,
    pub goal_minutes: Decimal,
    pub jwt: JwtConfig,
}

impl StreaksState {
    pub fn new(db: PgPool, jwt: JwtConfig, goal_minutes: Decimal) -> Self {
        Self {
            repo: Arc::new(PgStreakRepository::new(db)),
            goal_minutes,
            jwt,
        }
    }
}

impl AsRef<JwtConfig> for StreaksState {
    fn as_ref(&self) -> &JwtConfig {
        &self.jwt
    }
}
