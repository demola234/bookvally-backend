//! Verifies Google and Apple ID tokens against the provider's JWKS (RS256,
//! `iss`, `aud` = one of our client IDs, `exp`) before trusting `sub`.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{decode, decode_header, Algorithm, DecodingKey, Validation};
use serde::Deserialize;
use tokio::sync::RwLock;

use crate::application::ports::{IdTokenError, IdTokenVerifier, VerifiedIdentity};

const GOOGLE_JWKS_URL: &str = "https://www.googleapis.com/oauth2/v3/certs";
const APPLE_JWKS_URL: &str = "https://appleid.apple.com/auth/keys";

/// Cached key sets are refreshed after this long.
const JWKS_TTL: Duration = Duration::from_secs(60 * 60);
/// An unknown `kid` forces a key refetch, but at most this often.
const MIN_REFETCH_INTERVAL: Duration = Duration::from_secs(60);
/// Clock skew tolerated on `exp` / `iat`.
const LEEWAY_SECS: u64 = 60;

/// Accepted client IDs (audiences) per provider; empty disables the provider.
#[derive(Debug, Clone, Default)]
pub struct OidcClientIds {
    pub google: Vec<String>,
    pub apple: Vec<String>,
}

enum KeySource {
    Remote(String),
    #[cfg(test)]
    Static(JwkSet),
}

struct CachedKeys {
    keys: JwkSet,
    fetched_at: Instant,
}

struct Provider {
    issuers: Vec<String>,
    audiences: Vec<String>,
    source: KeySource,
    cache: RwLock<Option<CachedKeys>>,
}

pub struct JwksIdTokenVerifier {
    http: reqwest::Client,
    providers: HashMap<&'static str, Provider>,
}

#[derive(Deserialize)]
struct IdTokenClaims {
    sub: String,
    email: Option<String>,
    /// Google sends a bool, Apple has historically sent the string "true".
    email_verified: Option<serde_json::Value>,
}

impl JwksIdTokenVerifier {
    pub fn new(client_ids: OidcClientIds) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("failed to build http client");

        let mut providers = HashMap::new();
        providers.insert(
            "google",
            Provider::new(
                &["https://accounts.google.com", "accounts.google.com"],
                client_ids.google,
                KeySource::Remote(GOOGLE_JWKS_URL.into()),
            ),
        );
        providers.insert(
            "apple",
            Provider::new(
                &["https://appleid.apple.com"],
                client_ids.apple,
                KeySource::Remote(APPLE_JWKS_URL.into()),
            ),
        );

        Self { http, providers }
    }

    /// Names of providers that have at least one client ID configured.
    pub fn enabled_providers(&self) -> Vec<&'static str> {
        let mut v: Vec<_> = self
            .providers
            .iter()
            .filter(|(_, p)| !p.audiences.is_empty())
            .map(|(name, _)| *name)
            .collect();
        v.sort_unstable();
        v
    }

    async fn decoding_key(
        &self,
        provider: &Provider,
        kid: &str,
    ) -> Result<DecodingKey, IdTokenError> {
        {
            let cache = provider.cache.read().await;
            if let Some(c) = cache.as_ref() {
                let fresh = c.fetched_at.elapsed() < JWKS_TTL;
                if let Some(jwk) = c.keys.find(kid) {
                    if fresh {
                        return key_from_jwk(jwk);
                    }
                } else if c.fetched_at.elapsed() < MIN_REFETCH_INTERVAL {
                    return Err(IdTokenError::Invalid("unknown signing key".into()));
                }
            }
        }

        let keys = self.fetch_keys(&provider.source).await?;
        let result = match keys.find(kid) {
            Some(jwk) => key_from_jwk(jwk),
            None => Err(IdTokenError::Invalid("unknown signing key".into())),
        };
        *provider.cache.write().await = Some(CachedKeys {
            keys,
            fetched_at: Instant::now(),
        });
        result
    }

    async fn fetch_keys(&self, source: &KeySource) -> Result<JwkSet, IdTokenError> {
        match source {
            KeySource::Remote(url) => self
                .http
                .get(url)
                .send()
                .await
                .and_then(|r| r.error_for_status())
                .map_err(|e| IdTokenError::KeysUnavailable(e.to_string()))?
                .json::<JwkSet>()
                .await
                .map_err(|e| IdTokenError::KeysUnavailable(e.to_string())),
            #[cfg(test)]
            KeySource::Static(set) => Ok(set.clone()),
        }
    }
}

impl Provider {
    fn new(issuers: &[&str], audiences: Vec<String>, source: KeySource) -> Self {
        Self {
            issuers: issuers.iter().map(|s| s.to_string()).collect(),
            audiences: audiences
                .into_iter()
                .map(|a| a.trim().to_string())
                .filter(|a| !a.is_empty())
                .collect(),
            source,
            cache: RwLock::new(None),
        }
    }
}

fn key_from_jwk(jwk: &jsonwebtoken::jwk::Jwk) -> Result<DecodingKey, IdTokenError> {
    DecodingKey::from_jwk(jwk).map_err(|e| IdTokenError::KeysUnavailable(e.to_string()))
}

fn is_verified(v: &Option<serde_json::Value>) -> bool {
    match v {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::String(s)) => s == "true",
        _ => false,
    }
}

#[async_trait]
impl IdTokenVerifier for JwksIdTokenVerifier {
    async fn verify(
        &self,
        provider_name: &str,
        id_token: &str,
    ) -> Result<VerifiedIdentity, IdTokenError> {
        let provider = self
            .providers
            .get(provider_name)
            .filter(|p| !p.audiences.is_empty())
            .ok_or_else(|| IdTokenError::UnsupportedProvider(provider_name.to_string()))?;

        let header = decode_header(id_token).map_err(|e| IdTokenError::Invalid(e.to_string()))?;
        if header.alg != Algorithm::RS256 {
            return Err(IdTokenError::Invalid(format!(
                "unexpected alg {:?}",
                header.alg
            )));
        }
        let kid = header
            .kid
            .ok_or_else(|| IdTokenError::Invalid("missing kid".into()))?;

        let key = self.decoding_key(provider, &kid).await?;

        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_audience(&provider.audiences);
        validation.set_issuer(&provider.issuers);
        validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
        validation.leeway = LEEWAY_SECS;

        let claims = decode::<IdTokenClaims>(id_token, &key, &validation)
            .map_err(|e| IdTokenError::Invalid(e.to_string()))?
            .claims;

        if claims.sub.is_empty() {
            return Err(IdTokenError::Invalid("empty sub".into()));
        }

        let email = if is_verified(&claims.email_verified) {
            claims.email
        } else {
            None
        };

        Ok(VerifiedIdentity {
            subject: claims.sub,
            email,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jsonwebtoken::{encode, EncodingKey, Header};
    use serde_json::json;

    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use rsa::{pkcs1::EncodeRsaPrivateKey, traits::PublicKeyParts, RsaPrivateKey};
    use std::sync::OnceLock;

    /// Throwaway RSA key generated once per test run, so no private key is
    /// committed. Returns (PKCS#1 DER private key, base64url modulus).
    fn test_key() -> &'static (Vec<u8>, String) {
        static KEY: OnceLock<(Vec<u8>, String)> = OnceLock::new();
        KEY.get_or_init(|| {
            let key = RsaPrivateKey::new(&mut rand::thread_rng(), 2048).unwrap();
            let der = key.to_pkcs1_der().unwrap().as_bytes().to_vec();
            let n = URL_SAFE_NO_PAD.encode(key.n().to_bytes_be());
            (der, n)
        })
    }
    const KID: &str = "test-kid";
    const CLIENT_ID: &str = "my-app.apps.googleusercontent.com";

    fn verifier() -> JwksIdTokenVerifier {
        let jwks: JwkSet = serde_json::from_value(json!({
            "keys": [{ "kty": "RSA", "alg": "RS256", "use": "sig", "kid": KID,
                       "n": test_key().1, "e": "AQAB" }]
        }))
        .unwrap();
        let mut providers = HashMap::new();
        providers.insert(
            "google",
            Provider::new(
                &["https://accounts.google.com", "accounts.google.com"],
                vec![CLIENT_ID.into()],
                KeySource::Static(jwks),
            ),
        );
        providers.insert(
            "apple",
            Provider::new(
                &["https://appleid.apple.com"],
                vec![],
                KeySource::Static(JwkSet { keys: vec![] }),
            ),
        );
        JwksIdTokenVerifier {
            http: reqwest::Client::new(),
            providers,
        }
    }

    fn now() -> i64 {
        chrono::Utc::now().timestamp()
    }

    fn sign(claims: serde_json::Value, kid: Option<&str>) -> String {
        let mut header = Header::new(Algorithm::RS256);
        header.kid = kid.map(str::to_string);
        encode(&header, &claims, &EncodingKey::from_rsa_der(&test_key().0)).unwrap()
    }

    fn good_claims() -> serde_json::Value {
        json!({
            "iss": "https://accounts.google.com",
            "aud": CLIENT_ID,
            "sub": "1234567890",
            "email": "reader@example.com",
            "email_verified": true,
            "iat": now(),
            "exp": now() + 600,
        })
    }

    #[tokio::test]
    async fn accepts_valid_token() {
        let id = verifier()
            .verify("google", &sign(good_claims(), Some(KID)))
            .await
            .unwrap();
        assert_eq!(id.subject, "1234567890");
        assert_eq!(id.email.as_deref(), Some("reader@example.com"));
    }

    #[tokio::test]
    async fn drops_unverified_email() {
        let mut c = good_claims();
        c["email_verified"] = json!(false);
        let id = verifier()
            .verify("google", &sign(c, Some(KID)))
            .await
            .unwrap();
        assert!(id.email.is_none());
    }

    #[tokio::test]
    async fn rejects_wrong_audience() {
        let mut c = good_claims();
        c["aud"] = json!("someone-elses-app");
        let err = verifier()
            .verify("google", &sign(c, Some(KID)))
            .await
            .unwrap_err();
        assert!(matches!(err, IdTokenError::Invalid(_)));
    }

    #[tokio::test]
    async fn rejects_wrong_issuer() {
        let mut c = good_claims();
        c["iss"] = json!("https://evil.example.com");
        let err = verifier()
            .verify("google", &sign(c, Some(KID)))
            .await
            .unwrap_err();
        assert!(matches!(err, IdTokenError::Invalid(_)));
    }

    #[tokio::test]
    async fn rejects_expired_token() {
        let mut c = good_claims();
        c["exp"] = json!(now() - 3600);
        let err = verifier()
            .verify("google", &sign(c, Some(KID)))
            .await
            .unwrap_err();
        assert!(matches!(err, IdTokenError::Invalid(_)));
    }

    #[tokio::test]
    async fn rejects_tampered_payload() {
        let token = sign(good_claims(), Some(KID));
        let mut parts: Vec<String> = token.split('.').map(str::to_string).collect();
        let mut forged = good_claims();
        forged["sub"] = json!("victim");
        parts[1] = base64_url(&serde_json::to_vec(&forged).unwrap());
        let err = verifier()
            .verify("google", &parts.join("."))
            .await
            .unwrap_err();
        assert!(matches!(err, IdTokenError::Invalid(_)));
    }

    #[tokio::test]
    async fn rejects_unknown_kid_and_missing_kid() {
        let v = verifier();
        assert!(matches!(
            v.verify("google", &sign(good_claims(), Some("other")))
                .await
                .unwrap_err(),
            IdTokenError::Invalid(_)
        ));
        assert!(matches!(
            v.verify("google", &sign(good_claims(), None))
                .await
                .unwrap_err(),
            IdTokenError::Invalid(_)
        ));
    }

    #[tokio::test]
    async fn rejects_hs256_token() {
        let mut header = Header::new(Algorithm::HS256);
        header.kid = Some(KID.into());
        let token = encode(&header, &good_claims(), &EncodingKey::from_secret(b"guess")).unwrap();
        let err = verifier().verify("google", &token).await.unwrap_err();
        assert!(matches!(err, IdTokenError::Invalid(_)));
    }

    #[tokio::test]
    async fn rejects_unconfigured_and_unknown_providers() {
        let v = verifier();
        let token = sign(good_claims(), Some(KID));
        assert!(matches!(
            v.verify("apple", &token).await.unwrap_err(),
            IdTokenError::UnsupportedProvider(_)
        ));
        assert!(matches!(
            v.verify("github", &token).await.unwrap_err(),
            IdTokenError::UnsupportedProvider(_)
        ));
    }

    #[test]
    fn apple_string_email_verified_is_accepted() {
        assert!(is_verified(&Some(json!("true"))));
        assert!(!is_verified(&Some(json!("false"))));
        assert!(!is_verified(&None));
    }

    fn base64_url(bytes: &[u8]) -> String {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let b = [
                chunk[0],
                *chunk.get(1).unwrap_or(&0),
                *chunk.get(2).unwrap_or(&0),
            ];
            let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
            for i in 0..=chunk.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            }
        }
        out
    }
}
