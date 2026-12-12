use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::domain::book::Book;
use crate::domain::book_file::BookFile;

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportBookRequest {
    pub source_url: String,
    pub file_name: String,
    pub cloud_provider: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StartUploadRequest {
    /// The file's name on the device; must end in .pdf or .epub.
    pub file_name: String,
    /// Exact size in bytes (at most 100 MB). The upload URL only accepts a
    /// body of this length.
    pub size_bytes: i64,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StartUploadResponse {
    pub file_id: Uuid,
    /// PUT the file's bytes here, with the `Content-Type` below.
    pub upload_url: String,
    pub method: &'static str,
    pub content_type: &'static str,
    pub expires_at: DateTime<Utc>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateBookRequest {
    pub title: Option<String>,
    pub author: Option<String>,
    pub published_year: Option<i16>,
    pub isbn: Option<String>,
    pub genre: Option<String>,
    pub synopsis: Option<String>,
    pub cover_url: Option<String>,
    pub is_public_domain: Option<bool>,
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BookResponse {
    pub id: Uuid,
    pub title: String,
    pub author: Option<String>,
    pub published_year: Option<i16>,
    pub isbn: Option<String>,
    pub genre: Option<String>,
    pub synopsis: Option<String>,
    pub total_pages: Option<i32>,
    pub cover_url: Option<String>,
    pub is_public_domain: bool,
    pub metadata_source: Option<String>,
    pub created_at: DateTime<Utc>,
}

impl From<Book> for BookResponse {
    fn from(b: Book) -> Self {
        Self {
            id: b.id,
            title: b.title,
            author: b.author,
            published_year: b.published_year,
            isbn: b.isbn,
            genre: b.genre,
            synopsis: b.synopsis,
            total_pages: b.total_pages,
            cover_url: b.cover_url,
            is_public_domain: b.is_public_domain,
            metadata_source: b.metadata_source,
            created_at: b.created_at,
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BookFileResponse {
    pub id: Uuid,
    pub user_id: Uuid,
    pub book_id: Option<Uuid>,
    pub file_name: String,
    pub format: String,
    pub size_bytes: Option<i64>,
    pub import_status: String,
    pub import_progress: Option<i16>,
    pub imported_at: Option<DateTime<Utc>>,
    /// Why the import failed (status `failed`) or why the last attempt did.
    pub import_error: Option<String>,
    /// The book's entry on the user's shelf, once the import completed.
    pub library_item_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

impl From<BookFile> for BookFileResponse {
    fn from(f: BookFile) -> Self {
        let import_status = f.import_status.as_str().to_string();

        Self {
            id: f.id,
            user_id: f.user_id,
            book_id: f.book_id,
            file_name: f.file_name,
            format: format!("{:?}", f.format).to_lowercase(),
            size_bytes: f.size_bytes,
            import_status,
            import_progress: f.import_progress,
            imported_at: f.imported_at,
            import_error: f.import_error,
            library_item_id: f.library_item_id,
            created_at: f.created_at,
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportBookResponse {
    pub file_id: Uuid,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BookCoverResponse {
    pub cover_url: Option<String>,
}
