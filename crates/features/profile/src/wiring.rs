use crate::adapters::PgProfileRepository;
use auth_kit::JwtConfig;
use cache::ConnectionManager;
use persistence::PgPool;

#[derive(Clone)]
pub struct ProfileState {
    pub repo: PgProfileRepository,
    pub redis: ConnectionManager,
    pub jwt: JwtConfig,
    /// Public URL of uploaded images (`.../uploads/`), if storage is set up.
    pub avatar_base: Option<String>,
}

impl ProfileState {
    pub fn new(
        pool: PgPool,
        jwt: JwtConfig,
        redis: ConnectionManager,
        avatar_base: Option<String>,
    ) -> Self {
        Self {
            repo: PgProfileRepository::new(pool),
            redis,
            jwt,
            avatar_base,
        }
    }
}

impl AsRef<JwtConfig> for ProfileState {
    fn as_ref(&self) -> &JwtConfig {
        &self.jwt
    }
}
