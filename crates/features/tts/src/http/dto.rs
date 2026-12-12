use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct ListVoicesQuery {
    pub locale: Option<String>,
    pub tier: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct GetChunksQuery {
    pub chapter: Option<i32>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct VoiceResponse {
    pub id: Uuid,
    pub name: String,
    pub locale: String,
    pub tier: String,
    pub descriptor: Option<String>,
    pub avatar_hue: Option<i16>,
    pub preview_url: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TextChunkResponse {
    pub chapter: i32,
    pub sequence: i32,
    pub text: String,
    pub char_count: i32,
}

fn default_window() -> i64 {
    5
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AudioWindowRequest {
    /// A `neural` or `pro` voice (`standard` voices play on the device).
    pub voice_id: Uuid,
    /// Where playback is: the first chunk to return.
    #[serde(default)]
    pub chapter: i32,
    #[serde(default)]
    pub sequence: i32,
    /// Chunks to return and queue, from that position (1-20, default 5).
    /// Chunks run about a minute each.
    #[serde(default = "default_window")]
    pub count: i64,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AudioChunkResponse {
    pub chapter: i32,
    pub sequence: i32,
    pub char_count: i32,
    /// `ready` (play `url`), `pending` (ask again shortly), `failed` or
    /// `quota_exceeded` (use the on-device voice for this chunk), `skipped`
    /// (nothing to say).
    #[schema(example = "ready")]
    pub status: String,
    /// Expires after an hour; ask again for a fresh one.
    pub url: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AudioWindowResponse {
    pub items: Vec<AudioChunkResponse>,
    /// Set while any chunk is pending: when to ask again.
    pub retry_after_ms: Option<u32>,
    /// Characters of new narration charged this month for the voice's tier.
    pub quota_used: i64,
    pub quota_limit: i64,
}
