use config::{Config, ConfigError, Environment, File};
use serde::Deserialize;
use std::env;

#[derive(Debug, Deserialize, Clone)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub shutdown_timeout_secs: u64,
    /// Where rate limiting reads the client IP: `peer` (default),
    /// `x-forwarded-for` (with `trusted_proxy_hops`), or a header the edge
    /// proxy always overwrites (e.g. `cf-connecting-ip`). Header modes are only
    /// safe if the server can't be reached except through that proxy.
    #[serde(default = "default_client_ip_source")]
    pub client_ip_source: String,
    #[serde(default = "default_trusted_proxy_hops")]
    pub trusted_proxy_hops: usize,
}

fn default_client_ip_source() -> String {
    "peer".into()
}

fn default_true() -> bool {
    true
}

fn default_rollover_interval_secs() -> u64 {
    15 * 60
}

fn default_trusted_proxy_hops() -> usize {
    1
}

#[derive(Debug, Deserialize, Clone)]
pub struct DatabaseConfig {
    pub url: String,
    /// Apply pending migrations at startup. Disable if a deploy step runs them.
    #[serde(default = "default_true")]
    pub run_migrations: bool,
    pub max_connections: u32,
    pub min_connections: u32,
    pub acquire_timeout_secs: u64,
    pub idle_timeout_secs: u64,
}

#[derive(Debug, Deserialize, Clone)]
pub struct RedisConfig {
    pub url: String,
    pub pool_size: usize,
}

#[derive(Debug, Deserialize, Clone)]
pub struct KafkaConfig {
    pub brokers: Vec<String>,
    pub consumer_group: String,
    pub session_timeout_ms: u32,
    pub auto_offset_reset: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct AuthConfig {
    pub jwt_secret: String,
    pub access_ttl_secs: u64,
    pub refresh_ttl_secs: u64,
    /// Accepted `aud` values for Google ID tokens; empty disables Google sign-in.
    #[serde(default, deserialize_with = "string_or_list")]
    pub google_client_ids: Vec<String>,
    /// Accepted `aud` values for Apple ID tokens; empty disables Apple sign-in.
    #[serde(default, deserialize_with = "string_or_list")]
    pub apple_client_ids: Vec<String>,
}

/// Accepts a list or a comma-separated string (for env vars).
fn string_or_list<'de, D>(d: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Raw {
        List(Vec<String>),
        One(String),
    }
    Ok(match Raw::deserialize(d)? {
        Raw::List(v) => v,
        Raw::One(s) => s
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect(),
    })
}

#[derive(Debug, Deserialize, Clone)]
pub struct StreaksConfig {
    pub daily_goal_minutes: u32,
    pub max_equipped_freezes: u8,
    /// How often the rollover sweep runs; days are per user timezone, so
    /// there's no single midnight.
    #[serde(default = "default_rollover_interval_secs")]
    pub rollover_interval_secs: u64,
    /// Ignored; accepted so existing config files still load.
    #[serde(default)]
    pub rollover_cron: Option<String>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct TelemetryConfig {
    pub service_name: String,
    pub service_version: String,
    pub otlp_endpoint: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct StorageConfig {
    pub endpoint: String,
    pub bucket: String,
    pub region: String,
    pub access_key_id: String,
    pub secret_access_key: String,
    pub public_url: Option<String>,
    /// Needed for local S3 servers such as the docker-compose `storage` service.
    #[serde(default)]
    pub force_path_style: bool,
}

#[derive(Debug, Deserialize, Clone)]
pub struct PushConfig {
    pub fcm_service_account_path: String,
}

/// Server-side narration. Engines without a section are off; voices that use
/// them answer 503.
#[derive(Debug, Deserialize, Clone)]
pub struct TtsConfig {
    #[serde(default = "default_tts_workers")]
    pub workers: usize,
    /// Characters of new synthesis each user may trigger per month, per tier.
    #[serde(default = "default_neural_monthly_chars")]
    pub neural_monthly_chars: i64,
    #[serde(default = "default_pro_monthly_chars")]
    pub pro_monthly_chars: i64,
    pub elevenlabs: Option<ElevenLabsConfig>,
    pub openai_speech: Option<OpenAiSpeechConfig>,
}

impl Default for TtsConfig {
    fn default() -> Self {
        Self {
            workers: default_tts_workers(),
            neural_monthly_chars: default_neural_monthly_chars(),
            pro_monthly_chars: default_pro_monthly_chars(),
            elevenlabs: None,
            openai_speech: None,
        }
    }
}

fn default_tts_workers() -> usize {
    2
}

/// About 35 hours of listening (~900 characters a minute).
fn default_neural_monthly_chars() -> i64 {
    2_000_000
}

/// About 3 hours of listening.
fn default_pro_monthly_chars() -> i64 {
    150_000
}

/// Voices with `provider = 'elevenlabs'`.
#[derive(Debug, Deserialize, Clone)]
pub struct ElevenLabsConfig {
    pub api_key: String,
    #[serde(default = "default_elevenlabs_url")]
    pub base_url: String,
    /// Used unless the voice sets `provider_model`.
    #[serde(default = "default_elevenlabs_model")]
    pub model: String,
    #[serde(default = "default_elevenlabs_format")]
    pub output_format: String,
}

fn default_elevenlabs_url() -> String {
    "https://api.elevenlabs.io".into()
}

fn default_elevenlabs_model() -> String {
    "eleven_flash_v2_5".into()
}

fn default_elevenlabs_format() -> String {
    "mp3_44100_64".into()
}

/// Voices with `provider = 'openai_speech'`: any server with the OpenAI
/// `/v1/audio/speech` API, e.g. a self-hosted Kokoro.
#[derive(Debug, Deserialize, Clone)]
pub struct OpenAiSpeechConfig {
    pub base_url: String,
    #[serde(default)]
    pub api_key: Option<String>,
    /// Used unless the voice sets `provider_model`.
    pub model: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct AppConfig {
    /// APP_ENV ("development" when unset).
    #[serde(skip)]
    pub env: String,
    pub server: ServerConfig,
    pub database: DatabaseConfig,
    pub redis: RedisConfig,
    pub kafka: KafkaConfig,
    pub auth: AuthConfig,
    pub streaks: StreaksConfig,
    pub telemetry: TelemetryConfig,
    pub storage: Option<StorageConfig>,
    pub push: Option<PushConfig>,
    #[serde(default)]
    pub tts: TtsConfig,
}

impl AppConfig {
    /// Debug-only routes are mounted only in development.
    pub fn is_development(&self) -> bool {
        self.env == "development"
    }

    pub fn load() -> Result<Self, ConfigError> {
        let env = env::var("APP_ENV").unwrap_or_else(|_| "development".into());

        let cfg = Config::builder()
            .add_source(File::with_name("config/default").required(true))
            .add_source(File::with_name(&format!("config/{env}")).required(false))
            .add_source(
                Environment::with_prefix("APP")
                    .prefix_separator("__")
                    .separator("__"),
            )
            .add_source(
                Environment::default()
                    .try_parsing(true)
                    .with_list_parse_key("kafka.brokers")
                    .list_separator(","),
            )
            .build()?;

        let mut config: Self = cfg.try_deserialize()?;
        config.env = env;
        Ok(config)
    }
}

impl ServerConfig {
    pub fn bind_addr(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}
