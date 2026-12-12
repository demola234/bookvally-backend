pub mod dto;
pub mod routes;

use dto::*;
use http_kit::{ErrorDetail, ErrorResponse};
use routes::*;
use utoipa::OpenApi;

#[derive(OpenApi)]
#[openapi(
    paths(
        import_book,
        list_books,
        get_book,
        delete_book,
        get_book_cover,
        parse_book,
        list_files,
        get_file,
        start_upload,
        complete_upload
    ),
    components(schemas(
        ImportBookRequest,
        UpdateBookRequest,
        BookResponse,
        BookCoverResponse,
        BookFileResponse,
        ImportBookResponse,
        StartUploadRequest,
        StartUploadResponse,
        ErrorResponse,
        ErrorDetail
    ))
)]
pub struct CatalogApiDoc;
