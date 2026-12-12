use axum::extract::{Path, Query, State};
use axum::{
    routing::{get, post},
    Json, Router,
};
use uuid::Uuid;

use auth_kit::JwtAuthExtractor;
use http_kit::{v1, ApiResponse, ErrorResponse, HttpError};
use kernel::AppError;

use crate::application::get_playback::GetTextChunks;
use crate::application::list_voices::ListVoices;
use crate::application::playlist::{build_playlist, PlaylistRequest};
use crate::application::synthesize::GetVoice;
use crate::domain::{ChunkAudioStatus, VoiceTier};
use crate::http::dto::{
    AudioChunkResponse, AudioWindowRequest, AudioWindowResponse, GetChunksQuery, ListVoicesQuery,
    TextChunkResponse, VoiceResponse,
};
use crate::wiring::TtsState;

pub fn routes() -> Router<TtsState> {
    v1(Router::new()
        .route("/tts/voices", get(list_voices))
        .route("/tts/voices/{id}", get(get_voice))
        .route("/tts/books/{file_id}/chunks", get(get_chunks))
        .route("/tts/books/{file_id}/audio", post(audio_window)))
}

#[utoipa::path(
    get,
    summary = "List TTS voices",
    path = "/v1/tts/voices",
    tag = "tts",
    params(ListVoicesQuery),
    responses(
        (status = 200, description = "Active voices", body = inline(ApiResponse<Vec<VoiceResponse>>)),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
    ),
    security(("bearer_auth" = []))
)]
async fn list_voices(
    State(state): State<TtsState>,
    _auth: JwtAuthExtractor,
    Query(q): Query<ListVoicesQuery>,
) -> Result<Json<ApiResponse<Vec<VoiceResponse>>>, HttpError> {
    let tier = q
        .tier
        .map(VoiceTier::try_from)
        .transpose()
        .map_err(|e| HttpError::from(AppError::UnprocessableEntity(e.to_string())))?;

    let voices = ListVoices {
        repository: state.repo.clone(),
    }
    .execute(q.locale, tier)
    .await
    .map_err(HttpError::from)?;

    let resp = voices
        .into_iter()
        .map(|v| VoiceResponse {
            id: v.id,
            name: v.name,
            locale: v.locale,
            tier: v.tier.as_str().to_owned(),
            descriptor: v.descriptor,
            avatar_hue: v.avatar_hue,
            preview_url: v.preview_url,
            created_at: v.created_at,
        })
        .collect();

    Ok(ApiResponse::ok(resp))
}

#[utoipa::path(
    get,
    summary = "Get TTS voice details",
    path = "/v1/tts/voices/{id}",
    tag = "tts",
    params(("id" = Uuid, Path, description = "Voice ID")),
    responses(
        (status = 200, description = "Voice detail", body = inline(ApiResponse<VoiceResponse>)),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
        (status = 404, description = "Voice not found", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "the requested resource was not found" }, "status": 404, "message": "Not found" })),
    ),
    security(("bearer_auth" = []))
)]
async fn get_voice(
    State(state): State<TtsState>,
    _auth: JwtAuthExtractor,
    Path(id): Path<Uuid>,
) -> Result<Json<ApiResponse<VoiceResponse>>, HttpError> {
    let v = GetVoice {
        repository: state.repo.clone(),
    }
    .execute(id)
    .await
    .map_err(HttpError::from)?;

    Ok(ApiResponse::ok(VoiceResponse {
        id: v.id,
        name: v.name,
        locale: v.locale,
        tier: v.tier.as_str().to_owned(),
        descriptor: v.descriptor,
        avatar_hue: v.avatar_hue,
        preview_url: v.preview_url,
        created_at: v.created_at,
    }))
}

#[utoipa::path(
    get,
    summary = "Get text chunks for TTS",
    path = "/v1/tts/books/{file_id}/chunks",
    tag = "tts",
    params(
        ("file_id" = Uuid, Path, description = "Book file ID"),
        GetChunksQuery,
    ),
    responses(
        (status = 200, description = "TTS-ready text chunks", body = inline(ApiResponse<Vec<TextChunkResponse>>)),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
        (status = 404, description = "No such book file, or it belongs to another user", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "the requested resource was not found" }, "status": 404, "message": "Not found" })),
    ),
    security(("bearer_auth" = []))
)]
async fn get_chunks(
    State(state): State<TtsState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path(file_id): Path<Uuid>,
    Query(q): Query<GetChunksQuery>,
) -> Result<Json<ApiResponse<Vec<TextChunkResponse>>>, HttpError> {
    let chunks = GetTextChunks {
        repository: state.repo.clone(),
    }
    .execute(file_id, *user.id().as_uuid(), q.chapter)
    .await
    .map_err(HttpError::from)?;

    let resp = chunks
        .into_iter()
        .map(|c| TextChunkResponse {
            chapter: c.chapter,
            sequence: c.sequence,
            text: c.text,
            char_count: c.char_count,
        })
        .collect();

    Ok(ApiResponse::ok(resp))
}

/// How soon to poll while chunks are being synthesized.
const PENDING_RETRY_MS: u32 = 1500;

#[utoipa::path(
    post,
    summary = "Get narration for the chunks ahead of the listener",
    description = "Returns audio for the chunks from the given position and queues synthesis for \
                   any that don't have it yet. Call it as playback advances (e.g. when a chunk \
                   starts) to keep a few chunks ready ahead. Audio is shared between listeners of \
                   the same text, and only new synthesis counts against the monthly quota.",
    path = "/v1/tts/books/{file_id}/audio",
    tag = "tts",
    params(("file_id" = Uuid, Path, description = "Book file ID")),
    request_body = AudioWindowRequest,
    responses(
        (status = 200, description = "Chunk audio status", body = inline(ApiResponse<AudioWindowResponse>)),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
        (status = 404, description = "No such voice, or no such book file of the user's", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "the requested resource was not found" }, "status": 404, "message": "Not found" })),
        (status = 422, description = "A standard (on-device) voice", body = ErrorResponse),
        (status = 503, description = "Storage or the voice's engine isn't configured", body = ErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
async fn audio_window(
    State(state): State<TtsState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path(file_id): Path<Uuid>,
    Json(body): Json<AudioWindowRequest>,
) -> Result<Json<ApiResponse<AudioWindowResponse>>, HttpError> {
    let storage = state.storage.as_deref().ok_or_else(|| {
        HttpError::from(AppError::ServiceUnavailable(
            "file storage isn't configured".into(),
        ))
    })?;
    let playlist = build_playlist(
        &state.pool,
        storage,
        &state.synthesizers,
        state.quotas,
        PlaylistRequest {
            user_id: *user.id().as_uuid(),
            file_id,
            voice_id: body.voice_id,
            chapter: body.chapter,
            sequence: body.sequence,
            count: body.count,
        },
    )
    .await
    .map_err(HttpError::from)?;

    let pending = playlist
        .items
        .iter()
        .any(|i| i.status == ChunkAudioStatus::Pending);
    Ok(ApiResponse::ok(AudioWindowResponse {
        items: playlist
            .items
            .into_iter()
            .map(|i| AudioChunkResponse {
                chapter: i.chapter,
                sequence: i.sequence,
                char_count: i.char_count,
                status: i.status.as_str().to_owned(),
                url: i.url,
            })
            .collect(),
        retry_after_ms: pending.then_some(PENDING_RETRY_MS),
        quota_used: playlist.quota_used,
        quota_limit: playlist.quota_limit,
    }))
}
