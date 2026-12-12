#![allow(dead_code)] // each test binary uses a different subset

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use feat_tts::application::playlist::{build_playlist, PlaylistRequest, Quotas};
use feat_tts::application::synthesizer::{
    Audio, SynthesisError, SynthesisVoice, Synthesizer, Synthesizers,
};
use feat_tts::domain::Playlist;
use kernel::AppError;
use sqlx::PgPool;
use storage::{PresignedUpload, StorageError, StorageService};
use uuid::Uuid;

/// In-memory storage that records uploads.
#[derive(Default)]
pub struct FakeStorage(pub Mutex<HashMap<String, Vec<u8>>>);

#[async_trait]
impl StorageService for FakeStorage {
    async fn upload(&self, key: &str, b: Vec<u8>, _: &str) -> Result<String, StorageError> {
        self.0.lock().unwrap().insert(key.into(), b);
        Ok(self.public_url(key))
    }
    async fn presign_upload(
        &self,
        _: &str,
        _: &str,
        _: u32,
    ) -> Result<PresignedUpload, StorageError> {
        unimplemented!()
    }
    async fn presign_upload_sized(
        &self,
        _: &str,
        _: &str,
        _: i64,
        _: u32,
    ) -> Result<PresignedUpload, StorageError> {
        unimplemented!()
    }
    async fn object_size(&self, key: &str) -> Result<Option<i64>, StorageError> {
        Ok(self.0.lock().unwrap().get(key).map(|b| b.len() as i64))
    }
    async fn download(&self, key: &str) -> Result<Vec<u8>, StorageError> {
        self.0
            .lock()
            .unwrap()
            .get(key)
            .cloned()
            .ok_or(StorageError::NotFound(key.into()))
    }
    async fn presign_download(&self, key: &str, _: u32) -> Result<String, StorageError> {
        Ok(format!("https://s3.test/{key}?signed"))
    }
    async fn delete(&self, key: &str) -> Result<(), StorageError> {
        self.0.lock().unwrap().remove(key);
        Ok(())
    }
    fn public_url(&self, key: &str) -> String {
        format!("https://cdn.test/{key}")
    }
}

pub enum Behaviour {
    Ok,
    Transient,
    Permanent,
}

/// An engine that counts calls and "speaks" by echoing the text.
pub struct FakeSynth {
    pub calls: AtomicUsize,
    pub texts: Mutex<Vec<String>>,
    pub behaviour: Mutex<Behaviour>,
}

impl Default for FakeSynth {
    fn default() -> Self {
        Self {
            calls: AtomicUsize::new(0),
            texts: Mutex::default(),
            behaviour: Mutex::new(Behaviour::Ok),
        }
    }
}

impl FakeSynth {
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
    pub fn set(&self, b: Behaviour) {
        *self.behaviour.lock().unwrap() = b;
    }
}

#[async_trait]
impl Synthesizer for FakeSynth {
    async fn synthesize(&self, _: &SynthesisVoice, text: &str) -> Result<Audio, SynthesisError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.texts.lock().unwrap().push(text.to_owned());
        match *self.behaviour.lock().unwrap() {
            Behaviour::Ok => Ok(Audio {
                bytes: text.as_bytes().to_vec(),
                content_type: "audio/mpeg",
                extension: "mp3",
            }),
            Behaviour::Transient => Err(SynthesisError::Transient("503".into())),
            Behaviour::Permanent => Err(SynthesisError::Permanent("400".into())),
        }
    }
}

pub struct Env {
    pub pool: PgPool,
    pub storage: Arc<FakeStorage>,
    pub synth: Arc<FakeSynth>,
    pub synthesizers: Synthesizers,
    pub quotas: Quotas,
}

impl Env {
    pub fn new(pool: PgPool) -> Self {
        let synth = Arc::new(FakeSynth::default());
        Self {
            pool,
            storage: Arc::default(),
            synthesizers: Synthesizers::default().with("fake", synth.clone()),
            synth,
            quotas: Quotas {
                neural: 1_000_000,
                pro: 1_000_000,
            },
        }
    }

    pub async fn playlist(
        &self,
        user_id: Uuid,
        file_id: Uuid,
        voice_id: Uuid,
        from: (i32, i32),
        count: i64,
    ) -> Result<Playlist, AppError> {
        build_playlist(
            &self.pool,
            self.storage.as_ref(),
            &self.synthesizers,
            self.quotas,
            PlaylistRequest {
                user_id,
                file_id,
                voice_id,
                chapter: from.0,
                sequence: from.1,
                count,
            },
        )
        .await
    }

    /// Runs the synthesis queue until it's empty (only jobs that are due).
    pub async fn drain(&self) -> usize {
        let mut n = 0;
        while feat_tts::jobs::run_once(&self.pool, self.storage.as_ref(), &self.synthesizers)
            .await
            .unwrap()
        {
            n += 1;
        }
        n
    }

    pub fn statuses(p: &Playlist) -> Vec<&'static str> {
        p.items.iter().map(|i| i.status.as_str()).collect()
    }
}

pub async fn user(pool: &PgPool) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO users (id, handle) VALUES (gen_random_uuid(), left(gen_random_uuid()::text, 12)) RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

pub async fn voice(pool: &PgPool, tier: &str, provider: Option<&str>) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO voices (name, locale, tier, provider, provider_voice_id)
         VALUES ('Ada', 'en-GB', $1::voice_tier, $2, CASE WHEN $2 IS NULL THEN NULL ELSE 'v1' END)
         RETURNING id",
    )
    .bind(tier)
    .bind(provider)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A parsed book file owned by `user_id`; `chapters[i]` are its chunks' texts.
pub async fn book(pool: &PgPool, user_id: Uuid, chapters: &[&[&str]]) -> Uuid {
    let file_id: Uuid = sqlx::query_scalar(
        "INSERT INTO book_files (user_id, source, file_name, format, import_status)
         VALUES ($1, 'device', 'book.epub', 'epub', 'completed') RETURNING id",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
    .unwrap();
    for (ch, chunks) in chapters.iter().enumerate() {
        for (seq, text) in chunks.iter().enumerate() {
            sqlx::query(
                "INSERT INTO book_text_chunks (book_file_id, chapter, sequence, text, char_count)
                 VALUES ($1, $2, $3, $4, length($4))",
            )
            .bind(file_id)
            .bind(ch as i32)
            .bind(seq as i32)
            .bind(text)
            .execute(pool)
            .await
            .unwrap();
        }
    }
    file_id
}

pub async fn usage(pool: &PgPool, user_id: Uuid) -> i64 {
    sqlx::query_scalar("SELECT COALESCE(sum(chars), 0)::bigint FROM tts_usage WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Makes every queued job due now (skips retry backoff).
pub async fn make_due(pool: &PgPool) {
    sqlx::query("UPDATE tts_audio SET next_attempt_at = now()")
        .execute(pool)
        .await
        .unwrap();
}
