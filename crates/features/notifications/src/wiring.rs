use auth_kit::JwtConfig;
use persistence::PgPool;

use crate::adapters::repository::PgNotificationRepository;

#[derive(Clone)]
pub struct NotificationsState {
    pub repo: PgNotificationRepository,
    pub jwt: JwtConfig,
    /// For handlers that write several rows in one transaction.
    pub pool: PgPool,
}

impl NotificationsState {
    pub fn new(db: PgPool, jwt: JwtConfig) -> Self {
        Self {
            repo: PgNotificationRepository::new(db.clone()),
            jwt,
            pool: db,
        }
    }
}

impl AsRef<JwtConfig> for NotificationsState {
    fn as_ref(&self) -> &JwtConfig {
        &self.jwt
    }
}
