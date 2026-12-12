use chrono::Utc;
use jsonwebtoken::{self};
use kernel::UserId;
use serde::{Deserialize, Serialize};

#[derive(Clone)]
pub struct JwtConfig {
    pub secret: String,
    pub access_ttl_secs: i64,
    pub refresh_ttl_secs: i64,
    /// Revocation list for logged-out access tokens, checked by the extractor.
    pub revocations: Option<cache::ConnectionManager>,
}

/// Hash of a raw token, for the revocation list (never store raw tokens).
pub fn token_hash(token: &str) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(token.as_bytes()))
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub exp: i64,
    pub handle: String,
    pub iat: i64,
    pub token_type: String,
}

impl JwtConfig {
    pub fn new(secret: String, access_ttl_secs: i64, refresh_ttl_secs: i64) -> Self {
        Self {
            secret,
            access_ttl_secs,
            refresh_ttl_secs,
            revocations: None,
        }
    }

    /// Enables the logout revocation check in [`crate::JwtAuthExtractor`].
    pub fn with_revocation_store(mut self, redis: cache::ConnectionManager) -> Self {
        self.revocations = Some(redis);
        self
    }

    pub fn get_secret(&self) -> &str {
        &self.secret
    }

    pub fn get_access_ttl_secs(&self) -> i64 {
        self.access_ttl_secs
    }

    pub fn get_refresh_ttl_secs(&self) -> i64 {
        self.refresh_ttl_secs
    }
}

pub fn encode_access(
    config: &JwtConfig,
    user_id: UserId,
    handle: String,
) -> anyhow::Result<String> {
    let now = Utc::now();
    let exp = now + chrono::Duration::seconds(config.get_access_ttl_secs());
    let claims = Claims {
        sub: user_id.to_string(),
        exp: exp.timestamp(),
        handle,
        iat: now.timestamp(),
        token_type: "access".to_string(),
    };

    let token = jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &claims,
        &jsonwebtoken::EncodingKey::from_secret(config.get_secret().as_bytes()),
    )?;

    Ok(token)
}

pub fn encode_refresh(
    config: &JwtConfig,
    user_id: UserId,
    handle: String,
) -> anyhow::Result<String> {
    let now = Utc::now();
    let exp = now + chrono::Duration::seconds(config.get_refresh_ttl_secs());
    let claims = Claims {
        sub: user_id.to_string(),
        exp: exp.timestamp(),
        handle,
        iat: now.timestamp(),
        token_type: "refresh".to_string(),
    };

    let token = jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &claims,
        &jsonwebtoken::EncodingKey::from_secret(config.get_secret().as_bytes()),
    )?;
    Ok(token)
}

const ACCESS: &str = "access";

/// Decodes and validates an access token. Refresh tokens share the key and
/// shape, so `token_type` must be checked.
pub fn decode_access(config: &JwtConfig, token: &str) -> anyhow::Result<Claims> {
    let token_data = jsonwebtoken::decode::<Claims>(
        token,
        &jsonwebtoken::DecodingKey::from_secret(config.get_secret().as_bytes()),
        &jsonwebtoken::Validation::new(jsonwebtoken::Algorithm::HS256),
    )?;
    if token_data.claims.token_type != ACCESS {
        anyhow::bail!(
            "expected an access token, got {:?}",
            token_data.claims.token_type
        );
    }
    Ok(token_data.claims)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> JwtConfig {
        JwtConfig::new("test-secret".into(), 900, 2_592_000)
    }

    fn user() -> UserId {
        UserId::new()
    }

    #[test]
    fn access_token_is_accepted() {
        let c = cfg();
        let token = encode_access(&c, user(), "reader".into()).unwrap();
        let claims = decode_access(&c, &token).unwrap();
        assert_eq!(claims.token_type, "access");
        assert_eq!(claims.handle, "reader");
    }

    #[test]
    fn refresh_token_is_rejected_as_access_token() {
        let c = cfg();
        let token = encode_refresh(&c, user(), "reader".into()).unwrap();
        assert!(decode_access(&c, &token).is_err());
    }

    #[test]
    fn token_signed_with_other_secret_is_rejected() {
        let other = JwtConfig::new("other-secret".into(), 900, 900);
        let token = encode_access(&other, user(), "reader".into()).unwrap();
        assert!(decode_access(&cfg(), &token).is_err());
    }
}
