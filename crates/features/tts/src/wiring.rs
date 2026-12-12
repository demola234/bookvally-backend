use std::sync::Arc;

use auth_kit::JwtConfig;
use persistence::PgPool;
use storage::StorageService;

use crate::adapters::PgTtsRepository;
use crate::application::playlist::Quotas;
use crate::application::synthesizer::Synthesizers;

#[derive(Clone)]
pub struct TtsState {
    pub repo: PgTtsRepository,
    pub jwt: JwtConfig,
    pub pool: PgPool,
    /// Server-side narration is unavailable (503) without storage.
    pub storage: Option<Arc<dyn StorageService>>,
    pub synthesizers: Synthesizers,
    pub quotas: Quotas,
}

impl TtsState {
    pub fn new(
        pool: PgPool,
        jwt: JwtConfig,
        storage: Option<Arc<dyn StorageService>>,
        synthesizers: Synthesizers,
        quotas: Quotas,
    ) -> Self {
        Self {
            repo: PgTtsRepository::new(pool.clone()),
            jwt,
            pool,
            storage,
            synthesizers,
            quotas,
        }
    }
}

impl AsRef<JwtConfig> for TtsState {
    fn as_ref(&self) -> &JwtConfig {
        &self.jwt
    }
}
