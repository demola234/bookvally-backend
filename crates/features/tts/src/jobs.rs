//! Synthesis workers. Pending `tts_audio` rows are the queue: claimed with
//! `SKIP LOCKED`, sent to the voice's engine, uploaded, and marked ready.

use std::sync::Arc;
use std::time::Duration;

use persistence::PgPool;
use storage::StorageService;
use tracing::{error, info, warn};

use crate::adapters::audio_store::{AudioStore, SynthesisJob};
use crate::application::synthesizer::{SynthesisError, SynthesisVoice, Synthesizers};

/// Attempts before a chunk is marked failed (clients fall back to the
/// on-device voice for it).
pub const MAX_ATTEMPTS: i32 = 5;
const IDLE_POLL: Duration = Duration::from_millis(500);

pub fn spawn_synthesis_workers(
    pool: PgPool,
    storage: Arc<dyn StorageService>,
    synthesizers: Synthesizers,
    workers: usize,
) {
    for n in 0..workers.max(1) {
        let (pool, storage, synthesizers) = (pool.clone(), storage.clone(), synthesizers.clone());
        tokio::spawn(async move {
            info!(worker = n, "tts synthesis worker started");
            loop {
                match run_once(&pool, storage.as_ref(), &synthesizers).await {
                    Ok(true) => {}
                    Ok(false) => tokio::time::sleep(IDLE_POLL).await,
                    Err(e) => {
                        error!("tts queue error: {e:#}");
                        tokio::time::sleep(IDLE_POLL).await;
                    }
                }
            }
        });
    }
}

pub fn storage_key(job: &SynthesisJob, extension: &str) -> String {
    format!(
        "tts/{}/{}.{extension}",
        job.voice_id,
        hex::encode(&job.text_hash)
    )
}

/// Processes one due job; false if there was none.
pub async fn run_once(
    pool: &PgPool,
    storage: &dyn StorageService,
    synthesizers: &Synthesizers,
) -> anyhow::Result<bool> {
    let store = AudioStore::new(pool.clone());
    let Some(job) = store.claim().await? else {
        return Ok(false);
    };

    match synthesize(&job, storage, synthesizers).await {
        Ok((key, content_type, size)) => {
            store.complete(job.id, &key, content_type, size).await?;
        }
        Err(SynthesisError::Permanent(why)) => {
            warn!(audio_id = %job.id, "tts synthesis failed: {why}");
            store.fail(job.id, &why).await?;
        }
        Err(SynthesisError::Transient(why)) if job.attempts >= MAX_ATTEMPTS => {
            warn!(audio_id = %job.id, attempts = job.attempts, "tts synthesis failed, giving up: {why}");
            store.fail(job.id, &why).await?;
        }
        Err(SynthesisError::Transient(why)) => {
            let wait = 5 * 2i64.pow(job.attempts.clamp(1, 6) as u32 - 1);
            warn!(audio_id = %job.id, attempts = job.attempts, retry_in_secs = wait, "tts synthesis failed, will retry: {why}");
            store.retry_later(job.id, &why, wait).await?;
        }
    }
    Ok(true)
}

async fn synthesize(
    job: &SynthesisJob,
    storage: &dyn StorageService,
    synthesizers: &Synthesizers,
) -> Result<(String, &'static str, i32), SynthesisError> {
    let (Some(provider), Some(voice_id)) = (&job.provider, &job.provider_voice_id) else {
        return Err(SynthesisError::Permanent("voice has no provider".into()));
    };
    let engine = synthesizers.get(provider).ok_or_else(|| {
        SynthesisError::Transient(format!("provider {provider} isn't configured"))
    })?;
    let voice = SynthesisVoice {
        provider_voice_id: voice_id.clone(),
        model: job.provider_model.clone(),
    };
    let audio = engine.synthesize(&voice, &job.text).await?;

    let key = storage_key(job, audio.extension);
    let size = audio.bytes.len() as i32;
    storage
        .upload(&key, audio.bytes, audio.content_type)
        .await
        .map_err(|e| SynthesisError::Transient(format!("upload: {e}")))?;
    Ok((key, audio.content_type, size))
}
