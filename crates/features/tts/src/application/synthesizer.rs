use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;

/// The provider-side identity of a voice.
#[derive(Debug, Clone)]
pub struct SynthesisVoice {
    pub provider_voice_id: String,
    /// Overrides the provider's default model.
    pub model: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Audio {
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
    pub extension: &'static str,
}

#[derive(Debug, thiserror::Error)]
pub enum SynthesisError {
    /// Retrying won't help (the provider rejected the input).
    #[error("{0}")]
    Permanent(String),
    /// Might succeed later (rate limit, outage, network).
    #[error("{0}")]
    Transient(String),
}

#[async_trait]
pub trait Synthesizer: Send + Sync {
    async fn synthesize(&self, voice: &SynthesisVoice, text: &str)
        -> Result<Audio, SynthesisError>;
}

/// Configured engines by the name stored in `voices.provider`.
#[derive(Clone, Default)]
pub struct Synthesizers(HashMap<String, Arc<dyn Synthesizer>>);

impl Synthesizers {
    pub fn with(mut self, provider: impl Into<String>, s: Arc<dyn Synthesizer>) -> Self {
        self.0.insert(provider.into(), s);
        self
    }

    pub fn get(&self, provider: &str) -> Option<&Arc<dyn Synthesizer>> {
        self.0.get(provider)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn providers(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }
}
