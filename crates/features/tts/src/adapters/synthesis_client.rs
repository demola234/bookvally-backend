//! HTTP clients for speech engines.

use std::time::Duration;

use async_trait::async_trait;
use reqwest::StatusCode;
use serde_json::json;

use crate::application::synthesizer::{Audio, SynthesisError, SynthesisVoice, Synthesizer};

const TIMEOUT: Duration = Duration::from_secs(60);
const MP3: (&str, &str) = ("audio/mpeg", "mp3");

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(TIMEOUT)
        .build()
        .expect("reqwest client")
}

/// Rate limits, server errors and auth/config problems are worth retrying;
/// other 4xx mean the request itself is bad.
fn classify(status: StatusCode, body: &str) -> SynthesisError {
    let msg = format!("{status}: {}", body.chars().take(300).collect::<String>());
    if status == StatusCode::TOO_MANY_REQUESTS
        || status.is_server_error()
        || status == StatusCode::UNAUTHORIZED
        || status == StatusCode::FORBIDDEN
    {
        SynthesisError::Transient(msg)
    } else {
        SynthesisError::Permanent(msg)
    }
}

async fn send(req: reqwest::RequestBuilder) -> Result<Audio, SynthesisError> {
    let resp = req
        .send()
        .await
        .map_err(|e| SynthesisError::Transient(e.to_string()))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(classify(status, &body));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| SynthesisError::Transient(e.to_string()))?;
    if bytes.is_empty() {
        return Err(SynthesisError::Transient("empty audio response".into()));
    }
    Ok(Audio {
        bytes: bytes.to_vec(),
        content_type: MP3.0,
        extension: MP3.1,
    })
}

/// ElevenLabs text-to-speech (premium voices).
pub struct ElevenLabsSynthesizer {
    http: reqwest::Client,
    base_url: String,
    api_key: String,
    default_model: String,
    output_format: String,
}

impl ElevenLabsSynthesizer {
    pub fn new(base_url: &str, api_key: &str, default_model: &str, output_format: &str) -> Self {
        Self {
            http: client(),
            base_url: base_url.trim_end_matches('/').to_owned(),
            api_key: api_key.to_owned(),
            default_model: default_model.to_owned(),
            output_format: output_format.to_owned(),
        }
    }
}

#[async_trait]
impl Synthesizer for ElevenLabsSynthesizer {
    async fn synthesize(
        &self,
        voice: &SynthesisVoice,
        text: &str,
    ) -> Result<Audio, SynthesisError> {
        let url = format!(
            "{}/v1/text-to-speech/{}",
            self.base_url, voice.provider_voice_id
        );
        let model = voice.model.as_deref().unwrap_or(&self.default_model);
        send(
            self.http
                .post(url)
                .query(&[("output_format", self.output_format.as_str())])
                .header("xi-api-key", &self.api_key)
                .json(&json!({ "text": text, "model_id": model })),
        )
        .await
    }
}

/// Any server speaking the OpenAI `/v1/audio/speech` API: self-hosted engines
/// (e.g. Kokoro-FastAPI) or hosted ones. The cheap "neural" tier.
pub struct OpenAiSpeechSynthesizer {
    http: reqwest::Client,
    base_url: String,
    api_key: Option<String>,
    default_model: String,
}

impl OpenAiSpeechSynthesizer {
    pub fn new(base_url: &str, api_key: Option<&str>, default_model: &str) -> Self {
        Self {
            http: client(),
            base_url: base_url.trim_end_matches('/').to_owned(),
            api_key: api_key.filter(|k| !k.is_empty()).map(str::to_owned),
            default_model: default_model.to_owned(),
        }
    }
}

#[async_trait]
impl Synthesizer for OpenAiSpeechSynthesizer {
    async fn synthesize(
        &self,
        voice: &SynthesisVoice,
        text: &str,
    ) -> Result<Audio, SynthesisError> {
        let model = voice.model.as_deref().unwrap_or(&self.default_model);
        let mut req = self
            .http
            .post(format!("{}/v1/audio/speech", self.base_url))
            .json(&json!({
                "model": model,
                "input": text,
                "voice": voice.provider_voice_id,
                "response_format": "mp3",
            }));
        if let Some(key) = &self.api_key {
            req = req.bearer_auth(key);
        }
        send(req).await
    }
}
