use uuid::Uuid;

/// Where a chunk's narration stands, as the client sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChunkAudioStatus {
    /// Audio exists; `url` is set.
    Ready,
    /// Queued or being synthesized; ask again shortly.
    Pending,
    /// Synthesis gave up; read this chunk with the on-device voice.
    Failed,
    /// Not queued: the monthly quota for this tier is used up.
    QuotaExceeded,
    /// Nothing to say (e.g. a "* * *" separator).
    Skipped,
}

impl ChunkAudioStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Pending => "pending",
            Self::Failed => "failed",
            Self::QuotaExceeded => "quota_exceeded",
            Self::Skipped => "skipped",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PlaylistItem {
    pub chapter: i32,
    pub sequence: i32,
    pub char_count: i32,
    pub status: ChunkAudioStatus,
    pub audio_id: Option<Uuid>,
    /// Time-limited download URL, when ready.
    pub url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Playlist {
    pub items: Vec<PlaylistItem>,
    /// Characters of new synthesis charged to the user this month, and the limit.
    pub quota_used: i64,
    pub quota_limit: i64,
}
