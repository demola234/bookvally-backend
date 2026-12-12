pub mod dto;
pub mod routes;

use http_kit::{ErrorDetail, ErrorResponse};
use utoipa::OpenApi;

use crate::http::dto::{
    AudioChunkResponse, AudioWindowRequest, AudioWindowResponse, TextChunkResponse, VoiceResponse,
};

#[derive(OpenApi)]
#[openapi(
    paths(
        routes::list_voices,
        routes::get_voice,
        routes::get_chunks,
        routes::audio_window
    ),
    components(schemas(
        VoiceResponse,
        TextChunkResponse,
        AudioWindowRequest,
        AudioChunkResponse,
        AudioWindowResponse,
        ErrorResponse,
        ErrorDetail
    ))
)]
pub struct TtsApiDoc;
