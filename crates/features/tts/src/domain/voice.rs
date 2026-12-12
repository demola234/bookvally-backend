use chrono::{DateTime, Utc};
use uuid::Uuid;

/// Matches the `voice_tier` database enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VoiceTier {
    /// Spoken on the device from text chunks; costs the server nothing.
    Standard,
    /// Synthesized server-side by a low-cost engine (e.g. self-hosted).
    Neural,
    /// Synthesized server-side by a premium engine (e.g. ElevenLabs).
    Pro,
}

impl VoiceTier {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Neural => "neural",
            Self::Pro => "pro",
        }
    }
}

impl TryFrom<String> for VoiceTier {
    type Error = anyhow::Error;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        match s.as_str() {
            "standard" => Ok(Self::Standard),
            "neural" => Ok(Self::Neural),
            "pro" => Ok(Self::Pro),
            other => Err(anyhow::anyhow!("unknown voice tier: {other}")),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Voice {
    pub id: Uuid,
    pub name: String,
    pub locale: String,
    pub tier: VoiceTier,
    pub descriptor: Option<String>,
    pub avatar_hue: Option<i16>,
    pub preview_url: Option<String>,
    pub is_active: bool,
    /// Engine that speaks this voice (`None` for on-device voices).
    pub provider: Option<String>,
    pub provider_voice_id: Option<String>,
    pub provider_model: Option<String>,
    pub created_at: DateTime<Utc>,
}
