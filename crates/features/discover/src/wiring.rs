use auth_kit::JwtConfig;
use persistence::PgPool;

use crate::adapters::repository::PgDiscoverRepository;

#[derive(Clone)]
pub struct DiscoverState {
    pub repo: PgDiscoverRepository,
    pub jwt: JwtConfig,
}

impl DiscoverState {
    pub fn new(db: PgPool, jwt: JwtConfig) -> Self {
        Self {
            repo: PgDiscoverRepository::new(db),
            jwt,
        }
    }
}

impl AsRef<JwtConfig> for DiscoverState {
    fn as_ref(&self) -> &JwtConfig {
        &self.jwt
    }
}
