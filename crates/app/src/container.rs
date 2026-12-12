use anyhow::Result;
use auth_kit::JwtConfig;
use cache::ConnectionManager;
use feat_auth::adapters::{JwksIdTokenVerifier, OidcClientIds};
use feat_auth::application::ports::IdTokenVerifier;
use feat_notifications::adapters::push_gateway::{FcmPushGateway, NoopPushGateway};
use feat_notifications::application::ports::PushGateway;
use feat_tts::adapters::{ElevenLabsSynthesizer, OpenAiSpeechSynthesizer};
use feat_tts::application::synthesizer::Synthesizers;
use messaging::KafkaProducer;
use persistence::PgPool;
use std::sync::Arc;
use storage::{CloudR2Storage, CloudR2StorageConfig, StorageService};

use crate::config::AppConfig;

#[derive(Clone)]
pub struct Container {
    pub config: AppConfig,
    pub db: PgPool,
    pub redis: ConnectionManager,
    pub kafka: Arc<KafkaProducer>,
    pub jwt: JwtConfig,
    pub storage: Option<Arc<dyn StorageService>>,
    pub push: Arc<dyn PushGateway>,
    pub synthesizers: Synthesizers,
    pub id_token_verifier: Arc<dyn IdTokenVerifier>,
    pub client_ip_source: http_kit::ClientIpSource,
}

impl Container {
    pub async fn build(config: AppConfig) -> Result<Arc<Self>> {
        let db = persistence::build_pg_pool(&config.database.url, config.database.max_connections)
            .await?;

        let redis = cache::build_redis_client(&config.redis.url).await?;

        let brokers = config.kafka.brokers.join(",");
        let kafka = Arc::new(KafkaProducer::new(&brokers)?);

        let jwt = JwtConfig::new(
            config.auth.jwt_secret.clone(),
            config.auth.access_ttl_secs as i64,
            config.auth.refresh_ttl_secs as i64,
        )
        .with_revocation_store(redis.clone());

        let storage: Option<Arc<dyn StorageService>> = match &config.storage {
            Some(s) => {
                let r2 = CloudR2Storage::new(&CloudR2StorageConfig {
                    endpoint: s.endpoint.clone(),
                    bucket: s.bucket.clone(),
                    region: s.region.clone(),
                    access_key_id: s.access_key_id.clone(),
                    secret_access_key: s.secret_access_key.clone(),
                    public_url: s.public_url.clone(),
                    force_path_style: s.force_path_style,
                })
                .await?;
                Some(Arc::new(r2))
            }
            None => {
                tracing::warn!(
                    "no storage config found: catalog import and image upload will return 503"
                );
                None
            }
        };

        let push: Arc<dyn PushGateway> = match &config.push {
            Some(p) => Arc::new(FcmPushGateway::new(&p.fcm_service_account_path, db.clone())),
            None => {
                tracing::warn!("no push config found, push notifications disabled");
                Arc::new(NoopPushGateway)
            }
        };

        let synthesizers = build_synthesizers(&config.tts);

        let verifier = JwksIdTokenVerifier::new(OidcClientIds {
            google: config.auth.google_client_ids.clone(),
            apple: config.auth.apple_client_ids.clone(),
        });
        let enabled = verifier.enabled_providers();
        if enabled.is_empty() {
            tracing::warn!(
                "no OAuth client IDs configured (auth.google_client_ids / auth.apple_client_ids): all logins will be rejected"
            );
        } else {
            tracing::info!(providers = ?enabled, "OAuth sign-in enabled");
        }
        let id_token_verifier: Arc<dyn IdTokenVerifier> = Arc::new(verifier);

        let client_ip_source = http_kit::ClientIpSource::parse(
            &config.server.client_ip_source,
            config.server.trusted_proxy_hops,
        )
        .map_err(|e| anyhow::anyhow!(e))?;
        tracing::info!(source = ?client_ip_source, "rate limiting keyed on client IP from");

        Ok(Arc::new(Self {
            config,
            db,
            redis,
            kafka,
            jwt,
            storage,
            push,
            synthesizers,
            id_token_verifier,
            client_ip_source,
        }))
    }
}

fn build_synthesizers(cfg: &crate::config::TtsConfig) -> Synthesizers {
    let mut s = Synthesizers::default();
    if let Some(e) = &cfg.elevenlabs {
        s = s.with(
            "elevenlabs",
            Arc::new(ElevenLabsSynthesizer::new(
                &e.base_url,
                &e.api_key,
                &e.model,
                &e.output_format,
            )),
        );
    }
    if let Some(o) = &cfg.openai_speech {
        s = s.with(
            "openai_speech",
            Arc::new(OpenAiSpeechSynthesizer::new(
                &o.base_url,
                o.api_key.as_deref(),
                &o.model,
            )),
        );
    }
    let providers: Vec<_> = s.providers().collect();
    if providers.is_empty() {
        tracing::warn!("no TTS engines configured: only on-device voices will work");
    } else {
        tracing::info!(?providers, "TTS engines enabled");
    }
    s
}

impl AsRef<JwtConfig> for Container {
    fn as_ref(&self) -> &JwtConfig {
        &self.jwt
    }
}
