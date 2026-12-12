//! The listening window: the chunks from the listener's position onwards,
//! with audio for those already synthesized and jobs queued for the rest.
//! Clients call this as playback advances, so only what's listened to (plus a
//! short lookahead) is ever paid for.

use std::collections::{HashMap, HashSet};

use storage::StorageService;
use uuid::Uuid;

use kernel::AppError;
use persistence::PgPool;

use crate::adapters::audio_store::{AudioStore, NewAudio};
use crate::adapters::PgTtsRepository;
use crate::application::ports::TtsRepository;
use crate::application::synthesizer::Synthesizers;
use crate::domain::{text, ChunkAudioStatus, Playlist, PlaylistItem, VoiceTier};

pub const MAX_WINDOW: i64 = 20;
/// How long a returned audio URL works.
pub const URL_TTL_SECS: u32 = 60 * 60;

/// Monthly characters of new synthesis each user may trigger, per tier.
#[derive(Debug, Clone, Copy)]
pub struct Quotas {
    pub neural: i64,
    pub pro: i64,
}

impl Quotas {
    fn for_tier(&self, tier: VoiceTier) -> i64 {
        match tier {
            VoiceTier::Standard => 0,
            VoiceTier::Neural => self.neural,
            VoiceTier::Pro => self.pro,
        }
    }
}

pub struct PlaylistRequest {
    pub user_id: Uuid,
    pub file_id: Uuid,
    pub voice_id: Uuid,
    pub chapter: i32,
    pub sequence: i32,
    pub count: i64,
}

struct Entry {
    chapter: i32,
    sequence: i32,
    char_count: i32,
    hash: Option<Vec<u8>>, // None when there's nothing to say
}

pub async fn build_playlist(
    pool: &PgPool,
    storage: &dyn StorageService,
    synthesizers: &Synthesizers,
    quotas: Quotas,
    req: PlaylistRequest,
) -> Result<Playlist, AppError> {
    let voice = PgTtsRepository::new(pool.clone())
        .find_voice(req.voice_id)
        .await
        .map_err(AppError::internal)?
        .filter(|v| v.is_active)
        .ok_or_else(|| AppError::not_found("voice"))?;
    if voice.tier == VoiceTier::Standard {
        return Err(AppError::UnprocessableEntity(
            "standard voices are spoken on the device; read the text from /chunks".into(),
        ));
    }
    let configured = voice
        .provider
        .as_deref()
        .is_some_and(|p| synthesizers.get(p).is_some());
    if !configured {
        return Err(AppError::ServiceUnavailable(format!(
            "the engine for voice {} isn't configured",
            voice.name
        )));
    }
    let tier = voice.tier;
    let limit = quotas.for_tier(tier);

    let result = persistence::transaction(pool, |db| async move {
        let store = AudioStore::new(db);
        if !store.owns_file(req.file_id, req.user_id).await? {
            return Ok(None);
        }

        let chunks = store
            .chunk_window(
                req.file_id,
                req.chapter,
                req.sequence,
                req.count.clamp(1, MAX_WINDOW),
            )
            .await?;

        // Normalize and hash; identical text within the window is one job.
        let mut entries = Vec::with_capacity(chunks.len());
        let mut texts: Vec<(Vec<u8>, String)> = Vec::new();
        let mut seen = HashSet::new();
        for c in chunks {
            let normalized = text::normalize(&c.text);
            let char_count = normalized.chars().count() as i32;
            let hash = text::is_speakable(&normalized).then(|| text::hash(&normalized).to_vec());
            if let Some(h) = &hash {
                if seen.insert(h.clone()) {
                    texts.push((h.clone(), normalized));
                }
            }
            entries.push(Entry {
                chapter: c.chapter,
                sequence: c.sequence,
                char_count,
                hash,
            });
        }
        let hashes: Vec<Vec<u8>> = texts.iter().map(|(h, _)| h.clone()).collect();

        store.requeue_failed(req.voice_id, &hashes).await?;
        let existing: HashSet<Vec<u8>> = store
            .audio_for(req.voice_id, &hashes)
            .await?
            .into_iter()
            .map(|a| a.text_hash)
            .collect();

        // Queue the misses in reading order while the quota lasts; stop at
        // the first that doesn't fit so playback never skips ahead.
        let mut used = store.lock_usage(req.user_id, tier).await?;
        let mut budget = limit - used;
        let mut jobs = Vec::new();
        for (h, t) in texts.into_iter().filter(|(h, _)| !existing.contains(h)) {
            let chars = t.chars().count() as i32;
            if i64::from(chars) > budget {
                break;
            }
            budget -= i64::from(chars);
            jobs.push(NewAudio {
                text_hash: h,
                text: t,
                char_count: chars,
            });
        }
        // Only charge for what this request created; a concurrent listener
        // may have queued the same text first.
        let charged: i64 = store
            .insert_jobs(req.voice_id, jobs)
            .await?
            .into_iter()
            .map(i64::from)
            .sum();
        if charged > 0 {
            store.add_usage(req.user_id, tier, charged).await?;
            used += charged;
        }

        let audio: HashMap<Vec<u8>, _> = store
            .audio_for(req.voice_id, &hashes)
            .await?
            .into_iter()
            .map(|a| (a.text_hash.clone(), a))
            .collect();
        Ok::<_, anyhow::Error>(Some((entries, audio, used)))
    })
    .await
    .map_err(AppError::internal)?
    .map_err(AppError::internal)?;

    let Some((entries, audio, used)) = result else {
        return Err(AppError::not_found("book file"));
    };

    let mut items = Vec::with_capacity(entries.len());
    for e in entries {
        let row = e.hash.as_ref().and_then(|h| audio.get(h));
        let (status, url) = match (&e.hash, row) {
            (None, _) => (ChunkAudioStatus::Skipped, None),
            (Some(_), None) => (ChunkAudioStatus::QuotaExceeded, None),
            (Some(_), Some(a)) => match (a.status.as_str(), &a.storage_key) {
                ("ready", Some(key)) => {
                    let url = storage
                        .presign_download(key, URL_TTL_SECS)
                        .await
                        .map_err(AppError::internal)?;
                    (ChunkAudioStatus::Ready, Some(url))
                }
                ("failed", _) => (ChunkAudioStatus::Failed, None),
                _ => (ChunkAudioStatus::Pending, None),
            },
        };
        items.push(PlaylistItem {
            chapter: e.chapter,
            sequence: e.sequence,
            char_count: e.char_count,
            status,
            audio_id: row.map(|a| a.id),
            url,
        });
    }

    Ok(Playlist {
        items,
        quota_used: used,
        quota_limit: limit,
    })
}
