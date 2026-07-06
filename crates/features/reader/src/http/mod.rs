pub mod dto;
pub mod routes;

use http_kit::{ErrorDetail, ErrorResponse};
use utoipa::OpenApi;

use crate::http::dto::{
    AddBookmarkRequest, BookmarkResponse, CreateHighlightRequest, CreatedResponse,
    EndSessionRequest, HighlightResponse, SaveProgressRequest,
};

#[derive(OpenApi)]
#[openapi(
    paths(
        routes::save_progress,
        routes::end_session,
        routes::reader_create_highlight,
        routes::reader_list_highlights,
        routes::delete_highlight,
        routes::add_bookmark,
    ),
    components(schemas(
        SaveProgressRequest,
        EndSessionRequest,
        CreateHighlightRequest,
        AddBookmarkRequest,
        CreatedResponse,
        HighlightResponse,
        BookmarkResponse,
        ErrorResponse,
        ErrorDetail,
    ))
)]
pub struct ReaderApiDoc;
