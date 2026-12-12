use std::sync::Arc;

use auth_kit::JwtConfig;
use messaging::KafkaProducer;
use persistence::PgPool;
use rust_decimal::Decimal;

use crate::adapters::repository::PgStreakRepository;

#[derive(Clone)]
pub struct StreaksState {
    pub repo: Arc<PgStreakRepository>,
    /// For cross-feature reads such as the visibility check.
    pub db: persistence::Db,
    pub goal_minutes: Decimal,
    pub jwt: JwtConfig,
    pub kafka: Arc<KafkaProducer>,
}

impl StreaksState {
    pub fn new(
        db: PgPool,
        jwt: JwtConfig,
        goal_minutes: Decimal,
        kafka: Arc<KafkaProducer>,
    ) -> Self {
        Self {
            repo: Arc::new(PgStreakRepository::new(db.clone())),
            db: db.into(),
            goal_minutes,
            jwt,
            kafka,
        }
    }
}

impl AsRef<JwtConfig> for StreaksState {
    fn as_ref(&self) -> &JwtConfig {
        &self.jwt
    }
}
