//! `tts_audio` (shared narration cache and synthesis queue) and `tts_usage`.

use persistence::Db;
use uuid::Uuid;

use crate::domain::VoiceTier;

/// A worker that died mid-synthesis loses its claim after this long.
const SYNTHESIS_LEASE: &str = "5 minutes";

pub struct AudioStore {
    db: Db,
}

#[derive(Debug, sqlx::FromRow)]
pub struct WindowChunk {
    pub chapter: i32,
    pub sequence: i32,
    pub text: String,
}

#[derive(Debug, sqlx::FromRow)]
pub struct AudioRow {
    pub id: Uuid,
    pub text_hash: Vec<u8>,
    pub status: String,
    pub storage_key: Option<String>,
}

/// A new synthesis job to queue.
pub struct NewAudio {
    pub text_hash: Vec<u8>,
    pub text: String,
    pub char_count: i32,
}

#[derive(Debug, sqlx::FromRow)]
pub struct SynthesisJob {
    pub id: Uuid,
    pub voice_id: Uuid,
    pub text_hash: Vec<u8>,
    pub text: String,
    pub attempts: i32,
    pub provider: Option<String>,
    pub provider_voice_id: Option<String>,
    pub provider_model: Option<String>,
}

impl AudioStore {
    pub fn new(db: impl Into<Db>) -> Self {
        Self { db: db.into() }
    }

    pub async fn owns_file(&self, file_id: Uuid, user_id: Uuid) -> anyhow::Result<bool> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM book_files WHERE id = $1 AND user_id = $2)",
        )
        .bind(file_id)
        .bind(user_id)
        .fetch_one(&mut *self.db.conn().await?)
        .await?)
    }

    /// Up to `limit` chunks in reading order, starting at (chapter, sequence).
    pub async fn chunk_window(
        &self,
        file_id: Uuid,
        chapter: i32,
        sequence: i32,
        limit: i64,
    ) -> anyhow::Result<Vec<WindowChunk>> {
        Ok(sqlx::query_as(
            "SELECT chapter, sequence, text FROM book_text_chunks
             WHERE book_file_id = $1 AND (chapter, sequence) >= ($2, $3)
             ORDER BY chapter, sequence
             LIMIT $4",
        )
        .bind(file_id)
        .bind(chapter)
        .bind(sequence)
        .bind(limit)
        .fetch_all(&mut *self.db.conn().await?)
        .await?)
    }

    pub async fn audio_for(
        &self,
        voice_id: Uuid,
        hashes: &[Vec<u8>],
    ) -> anyhow::Result<Vec<AudioRow>> {
        Ok(sqlx::query_as(
            "SELECT id, text_hash, status, storage_key FROM tts_audio
             WHERE voice_id = $1 AND text_hash = ANY($2)",
        )
        .bind(voice_id)
        .bind(hashes)
        .fetch_all(&mut *self.db.conn().await?)
        .await?)
    }

    /// Gives chunks that failed over an hour ago another chance (the provider
    /// may have been down). Not charged again.
    pub async fn requeue_failed(&self, voice_id: Uuid, hashes: &[Vec<u8>]) -> anyhow::Result<()> {
        sqlx::query(
            "UPDATE tts_audio SET status = 'pending', attempts = 0, next_attempt_at = now()
             WHERE voice_id = $1 AND text_hash = ANY($2)
               AND status = 'failed' AND started_at < now() - interval '1 hour'",
        )
        .bind(voice_id)
        .bind(hashes)
        .execute(&mut *self.db.conn().await?)
        .await?;
        Ok(())
    }

    /// This month's usage for the tier, locked until the transaction ends so
    /// concurrent requests from one user can't both spend the same quota.
    pub async fn lock_usage(&self, user_id: Uuid, tier: VoiceTier) -> anyhow::Result<i64> {
        let mut conn = self.db.conn().await?;
        sqlx::query(
            "INSERT INTO tts_usage (user_id, month, tier)
             VALUES ($1, date_trunc('month', now() AT TIME ZONE 'UTC')::date, $2::voice_tier)
             ON CONFLICT DO NOTHING",
        )
        .bind(user_id)
        .bind(tier.as_str())
        .execute(&mut *conn)
        .await?;
        Ok(sqlx::query_scalar(
            "SELECT chars FROM tts_usage
             WHERE user_id = $1 AND tier = $2::voice_tier
               AND month = date_trunc('month', now() AT TIME ZONE 'UTC')::date
             FOR UPDATE",
        )
        .bind(user_id)
        .bind(tier.as_str())
        .fetch_one(&mut *conn)
        .await?)
    }

    pub async fn add_usage(
        &self,
        user_id: Uuid,
        tier: VoiceTier,
        chars: i64,
    ) -> anyhow::Result<()> {
        sqlx::query(
            "UPDATE tts_usage SET chars = chars + $3
             WHERE user_id = $1 AND tier = $2::voice_tier
               AND month = date_trunc('month', now() AT TIME ZONE 'UTC')::date",
        )
        .bind(user_id)
        .bind(tier.as_str())
        .bind(chars)
        .execute(&mut *self.db.conn().await?)
        .await?;
        Ok(())
    }

    /// Queues synthesis jobs; returns the character counts of those actually
    /// created (another request may have queued the same text meanwhile).
    pub async fn insert_jobs(
        &self,
        voice_id: Uuid,
        jobs: Vec<NewAudio>,
    ) -> anyhow::Result<Vec<i32>> {
        if jobs.is_empty() {
            return Ok(Vec::new());
        }
        let (mut hashes, mut texts, mut counts) = (Vec::new(), Vec::new(), Vec::new());
        for j in jobs {
            hashes.push(j.text_hash);
            texts.push(j.text);
            counts.push(j.char_count);
        }
        Ok(sqlx::query_scalar(
            "INSERT INTO tts_audio (voice_id, text_hash, text, char_count)
             SELECT $1, h, t, c FROM UNNEST($2::bytea[], $3::text[], $4::int[]) AS x(h, t, c)
             ON CONFLICT (voice_id, text_hash) DO NOTHING
             RETURNING char_count",
        )
        .bind(voice_id)
        .bind(hashes)
        .bind(texts)
        .bind(counts)
        .fetch_all(&mut *self.db.conn().await?)
        .await?)
    }

    /// Claims the oldest due job (`SKIP LOCKED`); a 'synthesizing' row whose
    /// lease expired is reclaimed.
    pub async fn claim(&self) -> anyhow::Result<Option<SynthesisJob>> {
        Ok(sqlx::query_as(&format!(
            "UPDATE tts_audio a SET
                status = 'synthesizing', attempts = a.attempts + 1, started_at = now()
             FROM voices v
             WHERE v.id = a.voice_id AND a.id = (
                SELECT id FROM tts_audio
                WHERE next_attempt_at <= now()
                  AND (status = 'pending'
                       OR (status = 'synthesizing'
                           AND started_at < now() - interval '{SYNTHESIS_LEASE}'))
                ORDER BY next_attempt_at
                FOR UPDATE SKIP LOCKED
                LIMIT 1
             )
             RETURNING a.id, a.voice_id, a.text_hash, a.text, a.attempts,
                       v.provider, v.provider_voice_id, v.provider_model"
        ))
        .fetch_optional(&mut *self.db.conn().await?)
        .await?)
    }

    pub async fn complete(
        &self,
        id: Uuid,
        storage_key: &str,
        content_type: &str,
        size_bytes: i32,
    ) -> anyhow::Result<()> {
        sqlx::query(
            "UPDATE tts_audio SET status = 'ready', storage_key = $2, content_type = $3,
                    size_bytes = $4, ready_at = now(), last_error = NULL
             WHERE id = $1",
        )
        .bind(id)
        .bind(storage_key)
        .bind(content_type)
        .bind(size_bytes)
        .execute(&mut *self.db.conn().await?)
        .await?;
        Ok(())
    }

    pub async fn retry_later(&self, id: Uuid, error: &str, secs: i64) -> anyhow::Result<()> {
        sqlx::query(
            "UPDATE tts_audio SET status = 'pending', last_error = $2,
                    next_attempt_at = now() + make_interval(secs => $3)
             WHERE id = $1 AND status = 'synthesizing'",
        )
        .bind(id)
        .bind(error)
        .bind(secs as f64)
        .execute(&mut *self.db.conn().await?)
        .await?;
        Ok(())
    }

    pub async fn fail(&self, id: Uuid, error: &str) -> anyhow::Result<()> {
        sqlx::query(
            "UPDATE tts_audio SET status = 'failed', last_error = $2
             WHERE id = $1 AND status = 'synthesizing'",
        )
        .bind(id)
        .bind(error)
        .execute(&mut *self.db.conn().await?)
        .await?;
        Ok(())
    }
}
