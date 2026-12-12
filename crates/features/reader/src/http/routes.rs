use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{routing::delete, routing::post, Json, Router};
use uuid::Uuid;

use auth_kit::JwtAuthExtractor;
use http_kit::{v1, ApiResponse, ErrorResponse, HttpError};
use kernel::AppError;
use messaging::Outbox;

use crate::adapters::repository::PgReaderRepository;
use crate::application::add_bookmark::{AddBookmark, AddBookmarkInput};
use crate::application::create_highlight::{CreateHighlight, CreateHighlightInput};
use crate::application::end_session::{EndSession, EndSessionInput};
use crate::application::list_highlights::ListHighlights;
use crate::application::ports::ReaderRepository;
use crate::application::save_progress::{SaveProgress, SaveProgressInput};
use crate::domain::SessionMode;
use crate::http::dto::{
    AddBookmarkRequest, CreateHighlightRequest, CreatedResponse, EndSessionRequest,
    HighlightResponse, SaveProgressRequest,
};
use crate::wiring::ReaderState;

pub fn routes() -> Router<ReaderState> {
    v1(Router::new()
        .route("/reader/items/{id}/progress", post(save_progress))
        .route("/reader/items/{id}/sessions", post(end_session))
        .route(
            "/reader/items/{id}/highlights",
            post(reader_create_highlight).get(reader_list_highlights),
        )
        .route(
            "/reader/items/{id}/highlights/{hid}",
            delete(delete_highlight),
        )
        .route("/reader/items/{id}/bookmarks", post(add_bookmark)))
}

#[utoipa::path(
    post,
    summary = "Save reading progress",
    path = "/v1/reader/items/{id}/progress",
    tag = "reader",
    params(("id" = Uuid, Path, description = "Library item ID")),
    request_body = SaveProgressRequest,
    responses(
        (status = 204, description = "Progress saved"),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
        (status = 404, description = "Library item not found", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "the requested resource was not found" }, "status": 404, "message": "Not found" })),
    ),
    security(("bearer_auth" = []))
)]
async fn save_progress(
    State(state): State<ReaderState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path(id): Path<Uuid>,
    Json(body): Json<SaveProgressRequest>,
) -> Result<StatusCode, HttpError> {
    SaveProgress {
        repository: state.repo.clone(),
    }
    .execute(
        id,
        *user.id().as_uuid(),
        SaveProgressInput {
            current_page: body.current_page,
            current_locator: body.current_locator,
            progress_pct: body.progress_pct,
        },
    )
    .await
    .map_err(HttpError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    summary = "End reading session",
    path = "/v1/reader/items/{id}/sessions",
    tag = "reader",
    params(("id" = Uuid, Path, description = "Library item ID")),
    request_body = EndSessionRequest,
    responses(
        (status = 201, description = "Session logged", body = inline(ApiResponse<CreatedResponse>)),
        (status = 200, description = "A retry with a clientSessionId already recorded: the original session id", body = inline(ApiResponse<CreatedResponse>)),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
        (status = 404, description = "Library item not found", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "the requested resource was not found" }, "status": 404, "message": "Not found" })),
        (status = 422, description = "Invalid session data", body = ErrorResponse, example = json!({ "error": { "code": "UNPROCESSABLE_ENTITY", "detail": "validation failed: check request body" }, "status": 422, "message": "Unprocessable entity" })),
    ),
    security(("bearer_auth" = []))
)]
async fn end_session(
    State(state): State<ReaderState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path(id): Path<Uuid>,
    Json(body): Json<EndSessionRequest>,
) -> Result<(StatusCode, Json<ApiResponse<CreatedResponse>>), HttpError> {
    let mode = SessionMode::try_from(body.mode.as_str())
        .map_err(|e| HttpError::from(AppError::UnprocessableEntity(e.to_string())))?;

    let input = EndSessionInput {
        client_session_id: body.client_session_id,
        mode,
        voice_id: body.voice_id,
        started_at: body.started_at,
        ended_at: body.ended_at,
        pages_read: body.pages_read,
        minutes: body.minutes,
    };
    // Session row and its reading_session.logged event commit together.
    let (session_id, created) = persistence::transaction(&state.pool, |db| async move {
        EndSession {
            repository: PgReaderRepository::with_db(db.clone()),
            outbox: Outbox::new(db),
        }
        .execute(id, *user.id().as_uuid(), input)
        .await
    })
    .await
    .map_err(|e| HttpError::from(AppError::internal(e)))?
    .map_err(HttpError::from)?;

    // 200 for a retry of a session already recorded.
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok(ApiResponse::with_status(
        status,
        CreatedResponse::new(session_id),
    ))
}

#[utoipa::path(
    post,
    summary = "Create highlight",
    path = "/v1/reader/items/{id}/highlights",
    tag = "reader",
    params(("id" = Uuid, Path, description = "Library item ID")),
    request_body = CreateHighlightRequest,
    responses(
        (status = 201, description = "Highlight created", body = inline(ApiResponse<CreatedResponse>)),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
        (status = 404, description = "Library item not found", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "the requested resource was not found" }, "status": 404, "message": "Not found" })),
    ),
    security(("bearer_auth" = []))
)]
async fn reader_create_highlight(
    State(state): State<ReaderState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path(id): Path<Uuid>,
    Json(body): Json<CreateHighlightRequest>,
) -> Result<(StatusCode, Json<ApiResponse<CreatedResponse>>), HttpError> {
    let highlight_id = CreateHighlight {
        repository: state.repo.clone(),
    }
    .execute(
        id,
        *user.id().as_uuid(),
        CreateHighlightInput {
            color: body.color,
            locator_start: body.locator_start,
            locator_end: body.locator_end,
            selected_text: body.selected_text,
        },
    )
    .await
    .map_err(HttpError::from)?;

    Ok(ApiResponse::with_status(
        StatusCode::CREATED,
        CreatedResponse::new(highlight_id),
    ))
}

#[utoipa::path(
    get,
    summary = "List highlights",
    path = "/v1/reader/items/{id}/highlights",
    tag = "reader",
    params(("id" = Uuid, Path, description = "Library item ID")),
    responses(
        (status = 200, description = "Highlights list", body = inline(ApiResponse<Vec<HighlightResponse>>)),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
        (status = 404, description = "Library item not found", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "the requested resource was not found" }, "status": 404, "message": "Not found" })),
    ),
    security(("bearer_auth" = []))
)]
async fn reader_list_highlights(
    State(state): State<ReaderState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path(id): Path<Uuid>,
) -> Result<Json<ApiResponse<Vec<HighlightResponse>>>, HttpError> {
    let highlights = ListHighlights {
        repository: state.repo.clone(),
    }
    .execute(id, *user.id().as_uuid())
    .await
    .map_err(HttpError::from)?;

    let resp = highlights
        .into_iter()
        .map(|h| HighlightResponse {
            id: h.id,
            library_item_id: h.library_item_id,
            color: h.color,
            locator_start: h.locator_start,
            locator_end: h.locator_end,
            selected_text: h.selected_text,
            note: h.note,
            created_at: h.created_at,
        })
        .collect();

    Ok(ApiResponse::ok(resp))
}

#[utoipa::path(
    delete,
    summary = "Delete highlight",
    path = "/v1/reader/items/{id}/highlights/{hid}",
    tag = "reader",
    params(
        ("id" = Uuid, Path, description = "Library item ID"),
        ("hid" = Uuid, Path, description = "Highlight ID"),
    ),
    responses(
        (status = 204, description = "Highlight deleted"),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
    ),
    security(("bearer_auth" = []))
)]
async fn delete_highlight(
    State(state): State<ReaderState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path((_id, hid)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, HttpError> {
    state
        .repo
        .delete_highlight(hid, *user.id().as_uuid())
        .await
        .map_err(|e| HttpError::from(AppError::internal(e)))?;

    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    summary = "Add bookmark",
    path = "/v1/reader/items/{id}/bookmarks",
    tag = "reader",
    params(("id" = Uuid, Path, description = "Library item ID")),
    request_body = AddBookmarkRequest,
    responses(
        (status = 201, description = "Bookmark added", body = inline(ApiResponse<CreatedResponse>)),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
        (status = 404, description = "Library item not found", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "the requested resource was not found" }, "status": 404, "message": "Not found" })),
        (status = 422, description = "Validation error", body = ErrorResponse, example = json!({ "error": { "code": "UNPROCESSABLE_ENTITY", "detail": "validation failed: check request body" }, "status": 422, "message": "Unprocessable entity" })),
    ),
    security(("bearer_auth" = []))
)]
async fn add_bookmark(
    State(state): State<ReaderState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path(id): Path<Uuid>,
    Json(body): Json<AddBookmarkRequest>,
) -> Result<(StatusCode, Json<ApiResponse<CreatedResponse>>), HttpError> {
    let bookmark_id = AddBookmark {
        repository: state.repo.clone(),
    }
    .execute(
        id,
        *user.id().as_uuid(),
        AddBookmarkInput {
            locator: body.locator,
            page: body.page,
            label: body.label,
        },
    )
    .await
    .map_err(HttpError::from)?;

    Ok(ApiResponse::with_status(
        StatusCode::CREATED,
        CreatedResponse::new(bookmark_id),
    ))
}
