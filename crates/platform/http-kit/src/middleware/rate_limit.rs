use std::sync::Arc;

use governor::clock::QuantaInstant;
use governor::middleware::NoOpMiddleware;
use tower_governor::governor::{GovernorConfig, GovernorConfigBuilder};
use tower_governor::key_extractor::SmartIpKeyExtractor;

pub type RateLimitConfig = GovernorConfig<SmartIpKeyExtractor, NoOpMiddleware<QuantaInstant>>;

/// General-purpose rate limit config for the whole router: generous burst,
/// steady replenishment. Uses `SmartIpKeyExtractor`, which reads
/// x-forwarded-for / x-real-ip / forwarded before falling back to the peer
/// IP — required behind a reverse proxy (Cloudflare/Koyeb) where the peer IP
/// is the proxy, not the client.
pub fn global_rate_limit_config() -> Arc<RateLimitConfig> {
    Arc::new(
        GovernorConfigBuilder::default()
            .key_extractor(SmartIpKeyExtractor)
            .per_second(2)
            .burst_size(30)
            .finish()
            .expect("valid governor config"),
    )
}

/// Tighter rate limit config for auth endpoints (login, refresh, device
/// registration) — the highest-abuse surface (credential stuffing, token
/// grinding).
pub fn auth_rate_limit_config() -> Arc<RateLimitConfig> {
    Arc::new(
        GovernorConfigBuilder::default()
            .key_extractor(SmartIpKeyExtractor)
            .per_second(1)
            .burst_size(5)
            .finish()
            .expect("valid governor config"),
    )
}
