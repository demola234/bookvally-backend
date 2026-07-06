use auth_kit::JwtConfig;
use persistence::PgPool;

use crate::adapters::repository::PgGamificationRepository;

#[derive(Clone)]
pub struct GamificationState {
    pub repo: PgGamificationRepository,
    pub jwt: JwtConfig,
}

impl GamificationState {
    pub fn new(db: PgPool, jwt: JwtConfig) -> Self {
        Self {
            repo: PgGamificationRepository::new(db),
            jwt,
        }
    }
}

impl AsRef<JwtConfig> for GamificationState {
    fn as_ref(&self) -> &JwtConfig {
        &self.jwt
    }
}
