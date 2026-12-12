use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::extract::ConnectInfo;
use axum::http::{HeaderName, Request};
use governor::clock::QuantaInstant;
use governor::middleware::NoOpMiddleware;
use tower_governor::governor::{GovernorConfig, GovernorConfigBuilder};
use tower_governor::key_extractor::KeyExtractor;
use tower_governor::GovernorError;

pub type RateLimitConfig = GovernorConfig<ClientIpKeyExtractor, NoOpMiddleware<QuantaInstant>>;

/// Where the client IP comes from. Forwarded headers are only trusted when
/// configured, since clients can set them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientIpSource {
    /// The TCP peer address (behind a proxy, everyone shares the proxy's IP).
    Peer,
    /// The `X-Forwarded-For` entry `trusted_hops` from the right; entries
    /// further left are client-written and ignored.
    XForwardedFor { trusted_hops: usize },
    /// A single-IP header the edge proxy always overwrites, e.g. `cf-connecting-ip`.
    Header(HeaderName),
}

impl ClientIpSource {
    /// Parses config: `peer`, `x-forwarded-for`, or a header name.
    pub fn parse(source: &str, trusted_proxy_hops: usize) -> Result<Self, String> {
        match source.trim().to_ascii_lowercase().as_str() {
            "" | "peer" => Ok(Self::Peer),
            "x-forwarded-for" => {
                if trusted_proxy_hops == 0 {
                    return Err("server.trusted_proxy_hops must be at least 1 with x-forwarded-for".into());
                }
                Ok(Self::XForwardedFor { trusted_hops: trusted_proxy_hops })
            }
            "forwarded" | "x-real-ip" => Err(format!(
                "server.client_ip_source = {source:?} is not supported; use \"x-forwarded-for\" or your proxy's single-IP header"
            )),
            name => HeaderName::from_bytes(name.as_bytes())
                .map(Self::Header)
                .map_err(|_| format!("server.client_ip_source: invalid header name {source:?}")),
        }
    }
}

/// Rate-limit key: the client IP per [`ClientIpSource`], falling back to the
/// peer IP if the configured header is missing or malformed.
#[derive(Debug, Clone)]
pub struct ClientIpKeyExtractor(Arc<ClientIpSource>);

impl ClientIpKeyExtractor {
    pub fn new(source: ClientIpSource) -> Self {
        Self(Arc::new(source))
    }

    fn client_ip<T>(&self, req: &Request<T>) -> Option<IpAddr> {
        let peer = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip());

        let from_proxy = match self.0.as_ref() {
            ClientIpSource::Peer => None,
            ClientIpSource::XForwardedFor { trusted_hops } => {
                // Proxies may send one combined header or several; treat them
                // as one list in arrival order.
                let entries: Vec<&str> = req
                    .headers()
                    .get_all("x-forwarded-for")
                    .iter()
                    .filter_map(|v| v.to_str().ok())
                    .flat_map(|v| v.split(','))
                    .map(str::trim)
                    .collect();
                entries
                    .len()
                    .checked_sub(*trusted_hops)
                    .and_then(|i| entries.get(i))
                    .and_then(|s| s.parse().ok())
            }
            ClientIpSource::Header(name) => req
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse().ok()),
        };

        from_proxy.or(peer)
    }
}

impl KeyExtractor for ClientIpKeyExtractor {
    type Key = IpAddr;

    fn extract<T>(&self, req: &Request<T>) -> Result<Self::Key, GovernorError> {
        self.client_ip(req).ok_or(GovernorError::UnableToExtractKey)
    }
}

/// Tighter rate limit config for auth endpoints.
pub fn auth_rate_limit_config(source: ClientIpSource) -> Arc<RateLimitConfig> {
    Arc::new(
        GovernorConfigBuilder::default()
            .key_extractor(ClientIpKeyExtractor::new(source))
            .per_second(1)
            .burst_size(5)
            .finish()
            .expect("valid governor config"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const PEER: &str = "203.0.113.9";

    fn req(headers: &[(&str, &str)]) -> Request<()> {
        let mut b = Request::builder();
        for (k, v) in headers {
            b = b.header(*k, *v);
        }
        let mut r = b.body(()).unwrap();
        r.extensions_mut()
            .insert(ConnectInfo(SocketAddr::new(PEER.parse().unwrap(), 4242)));
        r
    }

    fn ip(source: ClientIpSource, headers: &[(&str, &str)]) -> String {
        ClientIpKeyExtractor::new(source)
            .extract(&req(headers))
            .unwrap()
            .to_string()
    }

    #[test]
    fn peer_mode_ignores_spoofed_headers() {
        let spoof = [
            ("x-forwarded-for", "1.1.1.1"),
            ("x-real-ip", "2.2.2.2"),
            ("forwarded", "for=3.3.3.3"),
        ];
        assert_eq!(ip(ClientIpSource::Peer, &spoof), PEER);
    }

    #[test]
    fn xff_takes_entry_added_by_trusted_proxy() {
        // Client sent a fake "6.6.6.6"; our one proxy appended the real address.
        let h = [("x-forwarded-for", "6.6.6.6, 198.51.100.7")];
        assert_eq!(
            ip(ClientIpSource::XForwardedFor { trusted_hops: 1 }, &h),
            "198.51.100.7"
        );
    }

    #[test]
    fn xff_with_two_proxies_skips_the_inner_one() {
        // CDN appended the client, then the load balancer appended the CDN edge.
        let h = [("x-forwarded-for", "6.6.6.6, 198.51.100.7, 10.0.0.2")];
        assert_eq!(
            ip(ClientIpSource::XForwardedFor { trusted_hops: 2 }, &h),
            "198.51.100.7"
        );
    }

    #[test]
    fn xff_spoofing_cannot_rotate_keys() {
        let s = ClientIpSource::XForwardedFor { trusted_hops: 1 };
        let a = ip(s.clone(), &[("x-forwarded-for", "1.1.1.1, 198.51.100.7")]);
        let b = ip(s, &[("x-forwarded-for", "9.9.9.9, 198.51.100.7")]);
        assert_eq!(a, b);
    }

    #[test]
    fn xff_handles_multiple_header_lines() {
        let h = [
            ("x-forwarded-for", "6.6.6.6"),
            ("x-forwarded-for", "198.51.100.7"),
        ];
        assert_eq!(
            ip(ClientIpSource::XForwardedFor { trusted_hops: 1 }, &h),
            "198.51.100.7"
        );
    }

    #[test]
    fn falls_back_to_peer_when_header_missing_short_or_garbage() {
        let xff2 = ClientIpSource::XForwardedFor { trusted_hops: 2 };
        assert_eq!(ip(xff2.clone(), &[]), PEER);
        assert_eq!(ip(xff2, &[("x-forwarded-for", "198.51.100.7")]), PEER);
        let xff1 = ClientIpSource::XForwardedFor { trusted_hops: 1 };
        assert_eq!(ip(xff1, &[("x-forwarded-for", "not-an-ip")]), PEER);
        let cf = ClientIpSource::Header(HeaderName::from_static("cf-connecting-ip"));
        assert_eq!(ip(cf, &[]), PEER);
    }

    #[test]
    fn single_ip_header_mode() {
        let cf = ClientIpSource::Header(HeaderName::from_static("cf-connecting-ip"));
        assert_eq!(
            ip(
                cf,
                &[
                    ("cf-connecting-ip", "2001:db8::1"),
                    ("x-forwarded-for", "1.1.1.1")
                ]
            ),
            "2001:db8::1"
        );
    }

    #[test]
    fn parse_config() {
        assert_eq!(
            ClientIpSource::parse("peer", 1).unwrap(),
            ClientIpSource::Peer
        );
        assert_eq!(ClientIpSource::parse("", 1).unwrap(), ClientIpSource::Peer);
        assert_eq!(
            ClientIpSource::parse("X-Forwarded-For", 2).unwrap(),
            ClientIpSource::XForwardedFor { trusted_hops: 2 }
        );
        assert!(ClientIpSource::parse("x-forwarded-for", 0).is_err());
        assert!(ClientIpSource::parse("forwarded", 1).is_err());
        assert!(matches!(
            ClientIpSource::parse("CF-Connecting-IP", 1).unwrap(),
            ClientIpSource::Header(_)
        ));
        assert!(ClientIpSource::parse("bad header!", 1).is_err());
    }
}
