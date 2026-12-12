use axum::extract::{Path, Query, State};
use axum::{routing::get, Json, Router};
use uuid::Uuid;

use auth_kit::JwtAuthExtractor;
use http_kit::{v1, ApiResponse, ErrorResponse, HttpError};
use kernel::AppError;

use crate::application::get_playback::GetTextChunks;
use crate::application::list_voices::ListVoices;
use crate::application::synthesize::GetVoice;
use crate::domain::VoiceTier;
use crate::http::dto::{GetChunksQuery, ListVoicesQuery, TextChunkResponse, VoiceResponse};
use crate::wiring::TtsState;

pub fn routes() -> Router<TtsState> {
    v1(Router::new()
        .route("/tts/voices", get(list_voices))
        .route("/tts/voices/{id}", get(get_voice))
        .route("/tts/books/{file_id}/chunks", get(get_chunks)))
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
