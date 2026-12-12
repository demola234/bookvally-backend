//! Per-user rate limiting. Signed-in requests are limited per account, so
//! people sharing an IP (an office, a carrier NAT) don't use up each other's
//! quota; anonymous ones per client IP. A looser per-IP ceiling stays on top.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use auth_kit::{decode_access, JwtConfig};
use axum::http::{header, Request};
use governor::clock::QuantaInstant;
use governor::middleware::NoOpMiddleware;
use http_kit::{ClientIpKeyExtractor, ClientIpSource};
use tower_governor::governor::{GovernorConfig, GovernorConfigBuilder};
use tower_governor::key_extractor::KeyExtractor;
use tower_governor::GovernorError;

/// Steady rate per account (or anonymous IP): one request every 250 ms.
const CLIENT_PERIOD_MS: u64 = 250;
const CLIENT_BURST: u32 = 60;
/// Ceiling for everything from one IP, signed in or not.
const IP_PERIOD_MS: u64 = 50;
const IP_BURST: u32 = 300;
/// How often idle rate-limit entries are dropped from memory.
const CLEANUP_INTERVAL: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ClientKey {
    User(String),
    Ip(IpAddr),
}

/// The account of a valid access token, else the client IP. The token's
/// signature is checked, so a forged `sub` can't drain someone else's quota.
#[derive(Clone)]
pub struct UserOrIpKeyExtractor {
    jwt: JwtConfig,
    ip: ClientIpKeyExtractor,
}

impl KeyExtractor for UserOrIpKeyExtractor {
    type Key = ClientKey;

    fn extract<T>(&self, req: &Request<T>) -> Result<Self::Key, GovernorError> {
        let user = req
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .and_then(|token| decode_access(&self.jwt, token).ok())
            .map(|claims| ClientKey::User(claims.sub));
        match user {
            Some(key) => Ok(key),
            None => self.ip.extract(req).map(ClientKey::Ip),
        }
    }
}

type Config<K> = GovernorConfig<K, NoOpMiddleware<QuantaInstant>>;

pub fn per_client_config(
    jwt: JwtConfig,
    source: ClientIpSource,
) -> Arc<Config<UserOrIpKeyExtractor>> {
    let config = Arc::new(
        GovernorConfigBuilder::default()
            .key_extractor(UserOrIpKeyExtractor {
                jwt,
                ip: ClientIpKeyExtractor::new(source),
            })
            .per_millisecond(CLIENT_PERIOD_MS)
            .burst_size(CLIENT_BURST)
            .finish()
            .expect("valid governor config"),
    );
    spawn_cleanup(config.clone());
    config
}

pub fn per_ip_ceiling_config(source: ClientIpSource) -> Arc<Config<ClientIpKeyExtractor>> {
    let config = Arc::new(
        GovernorConfigBuilder::default()
            .key_extractor(ClientIpKeyExtractor::new(source))
            .per_millisecond(IP_PERIOD_MS)
            .burst_size(IP_BURST)
            .finish()
            .expect("valid governor config"),
    );
    spawn_cleanup(config.clone());
    config
}

/// Without this, every IP and user ever seen stays in memory.
pub fn spawn_cleanup<K>(config: Arc<Config<K>>)
where
    K: KeyExtractor + Send + Sync + 'static,
    K::Key: Send + Sync,
{
    if tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(CLEANUP_INTERVAL);
        loop {
            tick.tick().await;
            let limiter = config.limiter();
            limiter.retain_recent();
            limiter.shrink_to_fit();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use auth_kit::encode_access;
    use axum::extract::ConnectInfo;
    use kernel::UserId;
    use std::net::SocketAddr;

    fn extractor() -> UserOrIpKeyExtractor {
        UserOrIpKeyExtractor {
            jwt: JwtConfig::new("secret".into(), 900, 86400),
            ip: ClientIpKeyExtractor::new(ClientIpSource::Peer),
        }
    }

    fn req(bearer: Option<&str>) -> Request<()> {
        let mut b = Request::builder();
        if let Some(t) = bearer {
            b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        let mut r = b.body(()).unwrap();
        r.extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([203, 0, 113, 9], 4242))));
        r
    }

    #[test]
    fn signed_in_requests_are_keyed_by_account() {
        let user = uuid::Uuid::new_v4();
        let token = encode_access(&extractor().jwt, UserId::from(user), "ada".into()).unwrap();
        assert_eq!(
            extractor().extract(&req(Some(&token))).unwrap(),
            ClientKey::User(user.to_string())
        );
    }

    #[test]
    fn missing_or_forged_tokens_fall_back_to_the_ip() {
        let forged = encode_access(
            &JwtConfig::new("other-secret".into(), 900, 86400),
            UserId::from(uuid::Uuid::new_v4()),
            "victim".into(),
        )
        .unwrap();
        let ip = ClientKey::Ip("203.0.113.9".parse().unwrap());
        assert_eq!(extractor().extract(&req(None)).unwrap(), ip);
        assert_eq!(extractor().extract(&req(Some(&forged))).unwrap(), ip);
    }
}
