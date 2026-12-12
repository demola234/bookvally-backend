//! Device uploads and auto-shelving, against a throwaway database
//! (`sqlx::test`) and an in-memory stand-in for S3.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use feat_catalog::adapters::repository::PgCatalogRepository;
use feat_catalog::application::parse_file::complete_import;
use feat_catalog::application::ports::{CatalogRepository, ParsedBook};
use feat_catalog::application::upload_file::{CompleteUpload, StartUpload};
use feat_catalog::domain::book_file::ImportStatus;
use kernel::AppError;
use sqlx::PgPool;
use storage::{PresignedUpload, StorageError, StorageService};
use uuid::Uuid;

/// Objects by key; presigning records the signed length.
#[derive(Default)]
struct FakeStorage {
    objects: Mutex<HashMap<String, i64>>,
    signed: Mutex<Vec<(String, String, i64)>>,
}

impl FakeStorage {
    fn put(&self, key: &str, size: i64) {
        self.objects.lock().unwrap().insert(key.into(), size);
    }
}

#[async_trait]
impl StorageService for FakeStorage {
    async fn upload(&self, key: &str, b: Vec<u8>, _: &str) -> Result<String, StorageError> {
        self.put(key, b.len() as i64);
        Ok(self.public_url(key))
    }
    async fn presign_upload(
        &self,
        key: &str,
        _: &str,
        _: u32,
    ) -> Result<PresignedUpload, StorageError> {
        Ok(PresignedUpload {
            upload_url: format!("https://s3.test/{key}"),
            cdn_url: self.public_url(key),
        })
    }
    async fn presign_upload_sized(
        &self,
        key: &str,
        ct: &str,
        len: i64,
        _: u32,
    ) -> Result<PresignedUpload, StorageError> {
        self.signed
            .lock()
            .unwrap()
            .push((key.into(), ct.into(), len));
        Ok(PresignedUpload {
            upload_url: format!("https://s3.test/{key}?signed"),
            cdn_url: self.public_url(key),
        })
    }
    async fn object_size(&self, key: &str) -> Result<Option<i64>, StorageError> {
        Ok(self.objects.lock().unwrap().get(key).copied())
    }
    async fn download(&self, _: &str) -> Result<Vec<u8>, StorageError> {
        Err(StorageError::NotFound("fake".into()))
    }
    async fn presign_download(&self, key: &str, _: u32) -> Result<String, StorageError> {
        Ok(format!("https://s3.test/{key}?get"))
    }
    async fn delete(&self, key: &str) -> Result<(), StorageError> {
        self.objects.lock().unwrap().remove(key);
        Ok(())
    }
    fn public_url(&self, key: &str) -> String {
        format!("https://cdn.test/{key}")
    }
}

async fn user(pool: &PgPool) -> Uuid {
    sqlx::query_scalar("INSERT INTO users (id, handle) VALUES (gen_random_uuid(), left(gen_random_uuid()::text, 12)) RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap()
}

fn start(pool: &PgPool, s: &Arc<FakeStorage>) -> StartUpload {
    StartUpload {
        repository: PgCatalogRepository::new(pool.clone()),
        storage: s.clone(),
    }
}

fn complete(pool: &PgPool, s: &Arc<FakeStorage>) -> CompleteUpload {
    CompleteUpload {
        repository: PgCatalogRepository::new(pool.clone()),
        storage: s.clone(),
    }
}

async fn status(pool: &PgPool, id: Uuid) -> String {
    sqlx::query_scalar("SELECT import_status::text FROM book_files WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../../migrations")]
async fn upload_flow_queues_the_import(pool: PgPool) {
    let (u, s) = (user(&pool).await, Arc::new(FakeStorage::default()));

    let started = start(&pool, &s)
        .execute(u, "Downloads/Dune.EPUB", 2048)
        .await
        .unwrap();
    assert_eq!(started.content_type, "application/epub+zip");
    let (key, _, len) = s.signed.lock().unwrap()[0].clone();
    assert_eq!(len, 2048, "URL only accepts the declared size");
    assert!(key.starts_with(&format!("books/{u}/")) && key.ends_with(".epub"));
    assert_eq!(status(&pool, started.file_id).await, "awaiting_upload");

    // Not uploaded yet.
    let r = complete(&pool, &s).execute(u, started.file_id).await;
    assert!(matches!(r, Err(AppError::UnprocessableEntity(_))));

    s.put(&key, 2048);
    let file = complete(&pool, &s)
        .execute(u, started.file_id)
        .await
        .unwrap();
    assert!(matches!(file.import_status, ImportStatus::Pending));
    assert_eq!(file.file_name, "Dune.EPUB", "path stripped");

    // The worker can claim it, and it skips the download (storage_key set).
    let job = PgCatalogRepository::new(pool.clone())
        .claim_import_job()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(job.file.id, started.file_id);
    assert_eq!(job.file.storage_key.as_deref(), Some(key.as_str()));

    // Repeating complete is harmless.
    assert!(complete(&pool, &s)
        .execute(u, started.file_id)
        .await
        .is_ok());
}

#[sqlx::test(migrations = "../../../migrations")]
async fn awaiting_uploads_are_not_claimed(pool: PgPool) {
    let (u, s) = (user(&pool).await, Arc::new(FakeStorage::default()));
    start(&pool, &s).execute(u, "a.pdf", 10).await.unwrap();
    assert!(PgCatalogRepository::new(pool.clone())
        .claim_import_job()
        .await
        .unwrap()
        .is_none());
}

#[sqlx::test(migrations = "../../../migrations")]
async fn bad_requests_are_rejected(pool: PgPool) {
    let (u, s) = (user(&pool).await, Arc::new(FakeStorage::default()));
    for (name, size) in [
        ("notes.txt", 10),
        ("a.pdf", 0),
        ("a.pdf", 101 * 1024 * 1024),
        ("", 10),
    ] {
        let r = start(&pool, &s).execute(u, name, size).await;
        assert!(
            matches!(r, Err(AppError::UnprocessableEntity(_))),
            "{name} {size}"
        );
    }

    let started = start(&pool, &s).execute(u, "a.pdf", 10).await.unwrap();
    let other = user(&pool).await;
    let r = complete(&pool, &s).execute(other, started.file_id).await;
    assert!(matches!(r, Err(AppError::NotFound(_))), "not their upload");
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_completed_import_lands_on_the_shelf_once(pool: PgPool) {
    let (u, s) = (user(&pool).await, Arc::new(FakeStorage::default()));
    let started = start(&pool, &s).execute(u, "Dune.pdf", 10).await.unwrap();
    let repo = PgCatalogRepository::new(pool.clone());
    let mut file = repo
        .find_book_file(started.file_id, u)
        .await
        .unwrap()
        .unwrap();

    let parsed = || ParsedBook {
        title: Some("Dune".into()),
        author: None,
        page_count: Some(400),
        language: None,
        cover_bytes: None,
        chunks: vec![],
    };
    let book = complete_import(&repo, &mut file, parsed()).await.unwrap();
    let item = file.library_item_id.expect("shelved");

    let (owner, on_shelf_book, st): (Uuid, Uuid, String) =
        sqlx::query_as("SELECT user_id, book_id, status::text FROM library_items WHERE id = $1")
            .bind(item)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((owner, on_shelf_book, st.as_str()), (u, book.id, "queued"));
    let stored = repo.find_book_file(file.id, u).await.unwrap().unwrap();
    assert_eq!(stored.library_item_id, Some(item), "the file reports it");

    // Re-importing the same book reuses the shelf entry.
    complete_import(&repo, &mut file, parsed()).await.unwrap();
    assert_eq!(file.library_item_id, Some(item));
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM library_items WHERE user_id = $1")
        .bind(u)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}
