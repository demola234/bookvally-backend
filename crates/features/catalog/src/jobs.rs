//! Background import workers. Pending `book_files` rows are the job queue:
//! claimed with `SKIP LOCKED`, downloaded, parsed, and completed in one
//! transaction with a `book_file.imported` event.

use std::sync::Arc;
use std::time::Duration;

use kernel::EventEnvelope;
use messaging::{Outbox, CATALOG_EVENT};
use persistence::PgPool;
use storage::StorageService;
use tracing::{error, info, warn};

use crate::adapters::cloud_import::{CloudImporter, ImportError};
use crate::adapters::parser::BookFileParser;
use crate::adapters::repository::{ImportJob, PgCatalogRepository};
use crate::application::parse_file::complete_import;
use crate::application::ports::{CatalogRepository, FileParser};
use crate::events::{BookFileImported, BOOK_FILE_IMPORTED};

/// Attempts before an import that keeps failing is marked failed.
const MAX_ATTEMPTS: i32 = 3;
const IDLE_POLL: Duration = Duration::from_secs(2);

/// Starts `workers` import workers.
pub fn spawn_import_workers(pool: PgPool, storage: Arc<dyn StorageService>, workers: usize) {
    let importer = Arc::new(CloudImporter::new(storage.clone()));
    let parser = Arc::new(BookFileParser { storage });
    for n in 0..workers.max(1) {
        let (pool, importer, parser) = (pool.clone(), importer.clone(), parser.clone());
        tokio::spawn(async move {
            info!(worker = n, "book import worker started");
            loop {
                match PgCatalogRepository::new(pool.clone())
                    .claim_import_job()
                    .await
                {
                    Ok(Some(job)) => process(&pool, &importer, &parser, job).await,
                    Ok(None) => tokio::time::sleep(IDLE_POLL).await,
                    Err(e) => {
                        error!("import queue error: {e:#}");
                        tokio::time::sleep(IDLE_POLL).await;
                    }
                }
            }
        });
    }
}

enum Failure {
    /// Retrying won't help (bad link, corrupt or unsupported file).
    Permanent(String),
    /// Might succeed later (network, storage).
    Transient(String),
}

async fn process(pool: &PgPool, importer: &CloudImporter, parser: &BookFileParser, job: ImportJob) {
    let file_id = job.file.id;
    let repo = PgCatalogRepository::new(pool.clone());

    let outcome = run(pool, importer, parser, job.file, job.source_url).await;
    let result = match outcome {
        Ok(title) => {
            info!(%file_id, %title, "book import completed");
            Ok(())
        }
        Err(Failure::Permanent(why)) => {
            warn!(%file_id, "book import failed: {why}");
            repo.fail_import(file_id, &why).await
        }
        Err(Failure::Transient(why)) if job.attempts >= MAX_ATTEMPTS => {
            warn!(%file_id, attempts = job.attempts, "book import failed, giving up: {why}");
            repo.fail_import(
                file_id,
                &format!("gave up after {} attempts: {why}", job.attempts),
            )
            .await
        }
        Err(Failure::Transient(why)) => {
            let wait = 30 * 2i64.pow(job.attempts.clamp(1, 6) as u32 - 1);
            warn!(%file_id, attempts = job.attempts, retry_in_secs = wait, "book import failed, will retry: {why}");
            repo.retry_import_later(file_id, &why, wait).await
        }
    };
    if let Err(e) = result {
        // The lease will expire and the job be reclaimed.
        error!(%file_id, "failed to record import outcome: {e:#}");
    }
}

async fn run(
    pool: &PgPool,
    importer: &CloudImporter,
    parser: &BookFileParser,
    mut file: crate::domain::book_file::BookFile,
    source_url: Option<String>,
) -> Result<String, Failure> {
    let repo = PgCatalogRepository::new(pool.clone());

    // 1. Download into our storage (skipped if a previous attempt did it).
    if file.storage_key.is_none() {
        let url =
            source_url.ok_or_else(|| Failure::Permanent("no source link to import from".into()))?;
        let imported = importer
            .import(&url, file.user_id, &file.file_name)
            .await
            .map_err(|e| match e {
                ImportError::Rejected(why) => Failure::Permanent(why),
                ImportError::Failed(e) => Failure::Transient(format!("download failed: {e:#}")),
            })?;
        file.storage_key = Some(imported.storage_key);
        file.size_bytes = Some(imported.size_bytes);
        file.import_progress = Some(50);
        repo.update_book_file(&file)
            .await
            .map_err(|e| Failure::Transient(format!("{e:#}")))?;
    }

    // 2. Parse. Parse errors are permanent: retrying the same bytes won't help.
    let key = file.storage_key.clone().unwrap_or_default();
    let parsed = parser.parse(&key, file.format.clone()).await.map_err(|e| {
        let msg = format!("{e:#}");
        if msg.contains("download failed") {
            Failure::Transient(msg)
        } else {
            Failure::Permanent(format!("could not read this file: {msg}"))
        }
    })?;

    // 3. Complete: book, text, status and the event commit together.
    let title = persistence::transaction(pool, |db| async move {
        let repo = PgCatalogRepository::with_db(db.clone());
        let book = complete_import(&repo, &mut file, parsed).await?;
        let event = EventEnvelope::new(
            BOOK_FILE_IMPORTED,
            BookFileImported {
                user_id: file.user_id,
                book_file_id: file.id,
                book_id: book.id,
                title: book.title.clone(),
                library_item_id: file.library_item_id,
            },
        );
        Outbox::new(db)
            .enqueue(CATALOG_EVENT, &file.user_id.to_string(), &event)
            .await?;
        anyhow::Ok(book.title)
    })
    .await
    .and_then(|r| r)
    .map_err(|e| Failure::Transient(format!("{e:#}")))?;

    Ok(title)
}
