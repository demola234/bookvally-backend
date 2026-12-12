use async_trait::async_trait;
use uuid::Uuid;

use crate::domain::{TextChunk, Voice, VoiceTier};

#[async_trait]
pub trait TtsRepository: Send + Sync + Clone {
    async fn find_voice(&self, id: Uuid) -> anyhow::Result<Option<Voice>>;
    async fn list_voices(
        &self,
        locale: Option<String>,
        tier: Option<VoiceTier>,
    ) -> anyhow::Result<Vec<Voice>>;

    /// Parsed text of a book file, only if `user_id` owns the file.
    /// Returns `None` when the file doesn't exist or belongs to someone else.
    async fn get_text_chunks(
        &self,
        book_file_id: Uuid,
        user_id: Uuid,
        chapter: Option<i32>,
    ) -> anyhow::Result<Option<Vec<TextChunk>>>;
}
