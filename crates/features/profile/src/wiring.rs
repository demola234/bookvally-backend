use crate::adapters::PgProfileRepository;
use auth_kit::JwtConfig;
use cache::ConnectionManager;
use persistence::PgPool;

#[derive(Clone)]
pub struct ProfileState {
    pub repo: PgProfileRepository,
    pub redis: ConnectionManager,
    pub jwt: JwtConfig,
}

impl ProfileState {
    pub fn new(pool: PgPool, jwt: JwtConfig, redis: ConnectionManager) -> Self {
        Self {
            repo: PgProfileRepository::new(pool),
            redis,
            jwt,
        }
    }
}

impl AsRef<JwtConfig> for ProfileState {
    fn as_ref(&self) -> &JwtConfig {
        &self.jwt
    }
}
