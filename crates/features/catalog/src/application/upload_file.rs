//! Direct uploads from the device: the client PUTs the file to a presigned
//! storage URL, then confirms, which queues it for the import workers.

use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use kernel::AppError;
use storage::StorageService;
use uuid::Uuid;

use crate::adapters::cloud_import::MAX_DOWNLOAD_BYTES;
use crate::adapters::repository::PgCatalogRepository;
use crate::application::import_from_cloud::detect_format;
use crate::application::ports::CatalogRepository;
use crate::domain::book_file::{BookFile, BookFormat, ImportStatus};

/// Largest file accepted, the same as for cloud imports.
pub const MAX_UPLOAD_BYTES: i64 = MAX_DOWNLOAD_BYTES as i64;
/// How long the upload URL works.
pub const UPLOAD_URL_TTL_SECS: u32 = 15 * 60;
const MAX_FILE_NAME_CHARS: usize = 255;

pub struct StartedUpload {
    pub file_id: Uuid,
    pub upload_url: String,
    pub content_type: &'static str,
    pub expires_at: DateTime<Utc>,
}

pub fn content_type(format: &BookFormat) -> &'static str {
    match format {
        BookFormat::Pdf => "application/pdf",
        BookFormat::Epub => "application/epub+zip",
    }
}

pub struct StartUpload {
    pub repository: PgCatalogRepository,
    pub storage: Arc<dyn StorageService>,
}

impl StartUpload {
    pub async fn execute(
        &self,
        user_id: Uuid,
        file_name: &str,
        size_bytes: i64,
    ) -> Result<StartedUpload, AppError> {
        let invalid = |m: String| AppError::UnprocessableEntity(m);
        // Keep only the last path segment of whatever the device sends.
        let file_name = file_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .trim()
            .to_string();
        if file_name.is_empty() || file_name.chars().count() > MAX_FILE_NAME_CHARS {
            return Err(invalid("fileName must be 1 to 255 characters".into()));
        }
        let format = detect_format(&file_name).ok_or_else(|| {
            invalid("unsupported file format — only .pdf and .epub are accepted".into())
        })?;
        if !(1..=MAX_UPLOAD_BYTES).contains(&size_bytes) {
            return Err(invalid(format!(
                "sizeBytes must be between 1 and {MAX_UPLOAD_BYTES} (100 MB)"
            )));
        }

        let id = Uuid::new_v4();
        let ext = match format {
            BookFormat::Pdf => "pdf",
            BookFormat::Epub => "epub",
        };
        let key = format!("books/{user_id}/{id}.{ext}");
        let ct = content_type(&format);

        let presigned = self
            .storage
            .presign_upload_sized(&key, ct, size_bytes, UPLOAD_URL_TTL_SECS)
            .await
            .map_err(|e| AppError::internal(anyhow::anyhow!("{e}")))?;

        self.repository
            .create_book_file(&BookFile {
                id,
                user_id,
                book_id: None,
                cloud_connection_id: None,
                source: "device".into(),
                file_name,
                format,
                size_bytes: Some(size_bytes),
                storage_key: Some(key),
                import_status: ImportStatus::AwaitingUpload,
                import_progress: Some(0),
                imported_at: None,
                import_error: None,
                library_item_id: None,
                created_at: Utc::now(),
            })
            .await
            .map_err(AppError::internal)?;

        Ok(StartedUpload {
            file_id: id,
            upload_url: presigned.upload_url,
            content_type: ct,
            expires_at: Utc::now() + Duration::seconds(UPLOAD_URL_TTL_SECS as i64),
        })
    }
}

pub struct CompleteUpload {
    pub repository: PgCatalogRepository,
    pub storage: Arc<dyn StorageService>,
}

impl CompleteUpload {
    /// Checks the bytes arrived and queues the import. Repeating the call
    /// after it succeeded returns the file as it is.
    pub async fn execute(&self, user_id: Uuid, file_id: Uuid) -> Result<BookFile, AppError> {
        let not_found = || AppError::not_found("upload");
        let file = self
            .repository
            .find_book_file(file_id, user_id)
            .await
            .map_err(AppError::internal)?
            .ok_or_else(not_found)?;
        if !matches!(file.import_status, ImportStatus::AwaitingUpload) {
            return Ok(file);
        }
        let key = file.storage_key.clone().ok_or_else(not_found)?;

        let size = self
            .storage
            .object_size(&key)
            .await
            .map_err(|e| AppError::internal(anyhow::anyhow!("{e}")))?
            .ok_or_else(|| {
                AppError::UnprocessableEntity(
                    "the file hasn't been uploaded yet — PUT it to uploadUrl first".into(),
                )
            })?;
        if size > MAX_UPLOAD_BYTES {
            // Only reachable if the storage ignored the signed length.
            let _ = self.storage.delete(&key).await;
            return Err(AppError::UnprocessableEntity(
                "file is larger than 100 MB".into(),
            ));
        }

        self.repository
            .mark_uploaded(file_id, user_id, size)
            .await
            .map_err(AppError::internal)?;
        self.repository
            .find_book_file(file_id, user_id)
            .await
            .map_err(AppError::internal)?
            .ok_or_else(not_found)
    }
}
