use auth_kit::JwtAuthExtractor;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use cache::cache::{del, get_json, set_json};
use http_kit::{v1, ApiResponse, ErrorResponse, HttpError};
use kernel::AppError;
use uuid::Uuid;

use crate::application::{
    get_book::GetBook,
    import_from_cloud::{ImportFromCloud, ImportFromCloudInput},
    ports::CatalogRepository,
    upload_file::{CompleteUpload, StartUpload},
};
use crate::http::dto::*;
use crate::wiring::CatalogState;

const BOOKS_LIST_TTL: usize = 300;
const BOOK_TTL: usize = 600;

fn books_list_key(user_id: Uuid) -> String {
    format!("catalog:books:{user_id}")
}
fn book_key(id: Uuid) -> String {
    format!("catalog:book:{id}")
}

pub fn routes() -> Router<CatalogState> {
    v1(Router::new()
        .route("/catalog/books/import", post(import_book))
        .route("/catalog/uploads", post(start_upload))
        .route("/catalog/uploads/{id}/complete", post(complete_upload))
        .route("/catalog/books", get(list_books))
        .route("/catalog/books/{id}", get(get_book).delete(delete_book))
        .route("/catalog/books/{id}/cover", get(get_book_cover))
        .route("/catalog/books/{id}/parse", post(parse_book))
        .route("/catalog/files", get(list_files))
        .route("/catalog/files/{id}", get(get_file)))
}

#[utoipa::path(post, summary = "Import book from cloud storage", path = "/v1/catalog/books/import", tag = "catalog",
    request_body = ImportBookRequest,
    security(("bearer_auth" = [])),
    responses(
        (status = 202, description = "Import queued", body = inline(ApiResponse<ImportBookResponse>)),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
        (status = 422, description = "Unsupported file format, link not on Google Drive/Dropbox/OneDrive/iCloud, or file over 100 MB", body = ErrorResponse, example = json!({ "error": { "code": "UNPROCESSABLE_ENTITY", "detail": "validation failed: check request body" }, "status": 422, "message": "Unprocessable entity" })),
    )
)]
pub async fn import_book(
    State(mut state): State<CatalogState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Json(body): Json<ImportBookRequest>,
) -> Result<(StatusCode, axum::Json<ApiResponse<ImportBookResponse>>), HttpError> {
    let user_id = *user.id().as_uuid();

    let file_id = ImportFromCloud {
        repository: state.repo,
    }
    .execute(
        user_id,
        ImportFromCloudInput {
            source_url: body.source_url,
            file_name: body.file_name,
            cloud_provider: body.cloud_provider,
        },
    )
    .await
    .map_err(HttpError::from)?;

    del(&mut state.redis, &books_list_key(user_id)).await.ok();

    Ok((
        StatusCode::ACCEPTED,
        ApiResponse::ok_with_message(
            ImportBookResponse { file_id },
            "import queued — follow progress at GET /v1/catalog/files/{fileId}",
        ),
    ))
}

#[utoipa::path(get, summary = "List all books", path = "/v1/catalog/books", tag = "catalog",
    security(("bearer_auth" = [])),
    responses((status = 200, body = inline(ApiResponse<Vec<BookResponse>>)), (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })))
)]
pub async fn list_books(
    State(mut state): State<CatalogState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
) -> Result<Json<ApiResponse<Vec<BookResponse>>>, HttpError> {
    let user_id = *user.id().as_uuid();
    let key = books_list_key(user_id);

    if let Ok(Some(cached)) = get_json::<Vec<BookResponse>>(&mut state.redis, &key).await {
        return Ok(ApiResponse::ok(cached));
    }

    let books = state
        .repo
        .list_books(user_id)
        .await
        .map_err(AppError::internal)
        .map_err(HttpError::from)?;

    let response: Vec<BookResponse> = books.into_iter().map(BookResponse::from).collect();
    set_json(&mut state.redis, &key, &response, BOOKS_LIST_TTL)
        .await
        .ok();

    Ok(ApiResponse::ok(response))
}

#[utoipa::path(get, summary = "Get book details", path = "/v1/catalog/books/{id}", tag = "catalog",
    params(("id" = Uuid, Path, description = "Book ID")),
    security(("bearer_auth" = [])),
    responses((status = 200, body = inline(ApiResponse<BookResponse>)), (status = 404, description = "Not found", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "the requested resource was not found" }, "status": 404, "message": "Not found" })))
)]
pub async fn get_book(
    State(mut state): State<CatalogState>,
    JwtAuthExtractor(_user): JwtAuthExtractor,
    Path(id): Path<Uuid>,
) -> Result<Json<ApiResponse<BookResponse>>, HttpError> {
    let key = book_key(id);

    if let Ok(Some(cached)) = get_json::<BookResponse>(&mut state.redis, &key).await {
        return Ok(ApiResponse::ok(cached));
    }

    let book = GetBook {
        repository: state.repo,
    }
    .execute(&id)
    .await
    .map_err(HttpError::from)?;

    let response = BookResponse::from(book);
    set_json(&mut state.redis, &key, &response, BOOK_TTL)
        .await
        .ok();

    Ok(ApiResponse::ok(response))
}

#[utoipa::path(delete, summary = "Remove my copy of a book",
    description = "Deletes the caller's imported file(s) for this book and their parsed text. The shared book record is removed only when no other user, shelf, or reading plan still references it.",
    path = "/v1/catalog/books/{id}", tag = "catalog",
    params(("id" = Uuid, Path, description = "Book ID")),
    security(("bearer_auth" = [])),
    responses((status = 204, description = "Deleted"), (status = 404, description = "You have no copy of this book", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "the requested resource was not found" }, "status": 404, "message": "Not found" })))
)]
pub async fn delete_book(
    State(mut state): State<CatalogState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, HttpError> {
    let user_id = *user.id().as_uuid();

    let storage_keys = state
        .repo
        .remove_user_copy(id, user_id)
        .await
        .map_err(AppError::internal)
        .map_err(HttpError::from)?
        .ok_or_else(|| HttpError::from(AppError::not_found("book")))?;

    // Best effort: the database is the source of truth; an orphaned object
    // in storage is harmless.
    for key in storage_keys {
        if let Err(e) = state.importer.storage.delete(&key).await {
            tracing::warn!(%key, "failed to delete book file from storage: {e}");
        }
    }

    del(&mut state.redis, &book_key(id)).await.ok();
    del(&mut state.redis, &books_list_key(user_id)).await.ok();

    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, summary = "Get book cover image URL", path = "/v1/catalog/books/{id}/cover", tag = "catalog",
    params(("id" = Uuid, Path, description = "Book ID")),
    security(("bearer_auth" = [])),
    responses((status = 200, body = inline(ApiResponse<BookCoverResponse>), description = "Cover URL, null when the book has none"), (status = 404, description = "Not found", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "the requested resource was not found" }, "status": 404, "message": "Not found" })))
)]
pub async fn get_book_cover(
    State(mut state): State<CatalogState>,
    JwtAuthExtractor(_user): JwtAuthExtractor,
    Path(id): Path<Uuid>,
) -> Result<Json<ApiResponse<BookCoverResponse>>, HttpError> {
    let key = book_key(id);

    if let Ok(Some(cached)) = get_json::<BookResponse>(&mut state.redis, &key).await {
        return Ok(ApiResponse::ok(BookCoverResponse {
            cover_url: cached.cover_url,
        }));
    }

    let book = GetBook {
        repository: state.repo,
    }
    .execute(&id)
    .await
    .map_err(HttpError::from)?;

    let response = BookResponse::from(book);
    set_json(&mut state.redis, &key, &response, BOOK_TTL)
        .await
        .ok();

    Ok(ApiResponse::ok(BookCoverResponse {
        cover_url: response.cover_url,
    }))
}

#[utoipa::path(post, summary = "Re-run an import", path = "/v1/catalog/books/{id}/parse", tag = "catalog",
    description = "Queues a failed or completed book file to be imported and parsed again (e.g. to retry after a failure). Imports normally run automatically after POST /v1/catalog/books/import; follow progress at GET /v1/catalog/files/{id}.",
    params(("id" = Uuid, Path, description = "BookFile ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 202, description = "Queued"),
        (status = 404, description = "Not found", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "the requested resource was not found" }, "status": 404, "message": "Not found" })),
        (status = 422, description = "Already queued or importing", body = ErrorResponse, example = json!({ "error": { "code": "UNPROCESSABLE_ENTITY", "detail": "this file is already queued or importing" }, "status": 422, "message": "Unprocessable entity" })),
    )
)]
pub async fn parse_book(
    State(mut state): State<CatalogState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, HttpError> {
    let user_id = *user.id().as_uuid();

    let file = state
        .repo
        .find_book_file(id, user_id)
        .await
        .map_err(AppError::internal)
        .map_err(HttpError::from)?
        .ok_or_else(|| HttpError::from(AppError::not_found("book file")))?;
    let queued = state
        .repo
        .requeue_import(file.id, user_id)
        .await
        .map_err(AppError::internal)
        .map_err(HttpError::from)?;
    if !queued {
        return Err(HttpError::from(AppError::UnprocessableEntity(
            "this file is already queued or importing".into(),
        )));
    }

    del(&mut state.redis, &books_list_key(user_id)).await.ok();
    Ok(StatusCode::ACCEPTED)
}

#[utoipa::path(get, summary = "List my imported files", path = "/v1/catalog/files", tag = "catalog",
    description = "Your book files with their import status (pending, importing, completed, failed), progress and any error.",
    security(("bearer_auth" = [])),
    responses((status = 200, body = inline(ApiResponse<Vec<BookFileResponse>>)))
)]
pub async fn list_files(
    State(state): State<CatalogState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
) -> Result<Json<ApiResponse<Vec<BookFileResponse>>>, HttpError> {
    let files = state
        .repo
        .list_book_files(*user.id().as_uuid())
        .await
        .map_err(AppError::internal)
        .map_err(HttpError::from)?;
    Ok(ApiResponse::ok(
        files.into_iter().map(BookFileResponse::from).collect(),
    ))
}

#[utoipa::path(get, summary = "Get an imported file's status", path = "/v1/catalog/files/{id}", tag = "catalog",
    params(("id" = Uuid, Path, description = "BookFile ID (the fileId returned by import)")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, body = inline(ApiResponse<BookFileResponse>)),
        (status = 404, description = "Not found", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "the requested resource was not found" }, "status": 404, "message": "Not found" })),
    )
)]
pub async fn get_file(
    State(state): State<CatalogState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path(id): Path<Uuid>,
) -> Result<Json<ApiResponse<BookFileResponse>>, HttpError> {
    let file = state
        .repo
        .find_book_file(id, *user.id().as_uuid())
        .await
        .map_err(AppError::internal)
        .map_err(HttpError::from)?
        .ok_or_else(|| HttpError::from(AppError::not_found("book file")))?;
    Ok(ApiResponse::ok(BookFileResponse::from(file)))
}

#[utoipa::path(
    post,
    summary = "Start a book upload from the device",
    description = "Returns a URL to PUT the file to (valid 15 minutes, only for exactly `sizeBytes` bytes with the given Content-Type), then call `POST /v1/catalog/uploads/{fileId}/complete`. The file is imported like a cloud import and the book added to your shelf.",
    path = "/v1/catalog/uploads",
    tag = "catalog",
    request_body = StartUploadRequest,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Upload URL", body = inline(ApiResponse<StartUploadResponse>)),
        (status = 422, description = "Not a .pdf/.epub, or size out of range", body = ErrorResponse, example = json!({ "error": { "code": "UNPROCESSABLE_ENTITY", "detail": "validation failed: check request body" }, "status": 422, "message": "Unprocessable entity" })),
        (status = 503, description = "File storage isn't configured", body = ErrorResponse, example = json!({ "error": { "code": "SERVICE_UNAVAILABLE", "detail": "service unavailable" }, "status": 503, "message": "Service unavailable" })),
    )
)]
pub async fn start_upload(
    State(state): State<CatalogState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Json(body): Json<StartUploadRequest>,
) -> Result<(StatusCode, Json<ApiResponse<StartUploadResponse>>), HttpError> {
    let started = StartUpload {
        repository: state.repo,
        storage: state.storage,
    }
    .execute(*user.id().as_uuid(), &body.file_name, body.size_bytes)
    .await
    .map_err(HttpError::from)?;
    Ok(ApiResponse::created(StartUploadResponse {
        file_id: started.file_id,
        upload_url: started.upload_url,
        method: "PUT",
        content_type: started.content_type,
        expires_at: started.expires_at,
    }))
}

#[utoipa::path(
    post,
    summary = "Finish a book upload",
    description = "Call after the PUT succeeds. Queues the import; follow it at `GET /v1/catalog/files/{fileId}` (`libraryItemId` is set when it completes). Safe to repeat.",
    path = "/v1/catalog/uploads/{id}/complete",
    tag = "catalog",
    params(("id" = Uuid, Path, description = "fileId from the start call")),
    security(("bearer_auth" = [])),
    responses(
        (status = 202, description = "Import queued (or already under way)", body = inline(ApiResponse<BookFileResponse>)),
        (status = 404, description = "No such upload", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "the requested resource was not found" }, "status": 404, "message": "Not found" })),
        (status = 422, description = "The file hasn't been uploaded", body = ErrorResponse, example = json!({ "error": { "code": "UNPROCESSABLE_ENTITY", "detail": "validation failed: check request body" }, "status": 422, "message": "Unprocessable entity" })),
    )
)]
pub async fn complete_upload(
    State(mut state): State<CatalogState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path(id): Path<Uuid>,
) -> Result<(StatusCode, Json<ApiResponse<BookFileResponse>>), HttpError> {
    let user_id = *user.id().as_uuid();
    let file = CompleteUpload {
        repository: state.repo,
        storage: state.storage,
    }
    .execute(user_id, id)
    .await
    .map_err(HttpError::from)?;
    del(&mut state.redis, &books_list_key(user_id)).await.ok();
    Ok((
        StatusCode::ACCEPTED,
        ApiResponse::ok(BookFileResponse::from(file)),
    ))
}
