use chrono::Utc;
use kernel::AppError;
use uuid::Uuid;

use crate::adapters::cloud_import::{validate_source_url, ImportError};
use crate::adapters::repository::PgCatalogRepository;
use crate::application::ports::CatalogRepository;
use crate::domain::book_file::{BookFile, BookFormat, ImportStatus};

pub struct ImportFromCloudInput {
    pub source_url: String,
    pub file_name: String,
    pub cloud_provider: String,
}

/// Validates an import request and queues it as `pending` for the workers
/// in `crate::jobs`.
pub struct ImportFromCloud {
    pub repository: PgCatalogRepository,
}

impl ImportFromCloud {
    pub async fn execute(
        &self,
        user_id: Uuid,
        input: ImportFromCloudInput,
    ) -> Result<Uuid, AppError> {
        let format = detect_format(&input.file_name).ok_or_else(|| {
            AppError::UnprocessableEntity(
                "unsupported file format — only .pdf and .epub are accepted".into(),
            )
        })?;
        if !CLOUD_PROVIDERS.contains(&input.cloud_provider.as_str()) {
            return Err(AppError::UnprocessableEntity(format!(
                "cloudProvider must be one of: {}",
                CLOUD_PROVIDERS.join(", ")
            )));
        }
        validate_source_url(&input.source_url).map_err(|e| match e {
            ImportError::Rejected(why) => AppError::UnprocessableEntity(why),
            ImportError::Failed(e) => AppError::internal(format!("{e:#}")),
        })?;

        let file = BookFile {
            id: Uuid::new_v4(),
            user_id,
            book_id: None,
            cloud_connection_id: None,
            source: input.cloud_provider,
            file_name: input.file_name,
            format,
            size_bytes: None,
            storage_key: None,
            import_status: ImportStatus::Pending,
            import_progress: Some(0),
            imported_at: None,
            import_error: None,
            library_item_id: None,
            created_at: Utc::now(),
        };

        let id = self
            .repository
            .create_book_file(&file)
            .await
            .map_err(AppError::internal)?;
        self.repository
            .set_import_source(id, &input.source_url)
            .await
            .map_err(AppError::internal)?;
        Ok(id)
    }
}

/// Values of the `cloud_provider` Postgres enum.
const CLOUD_PROVIDERS: &[&str] = &["google_drive", "dropbox", "icloud", "onedrive", "device"];

pub fn detect_format(file_name: &str) -> Option<BookFormat> {
    let lower = file_name.to_lowercase();
    if lower.ends_with(".epub") {
        return Some(BookFormat::Epub);
    }
    if lower.ends_with(".pdf") {
        return Some(BookFormat::Pdf);
    }
    None
}
