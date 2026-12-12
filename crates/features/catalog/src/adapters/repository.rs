use async_trait::async_trait;
use chrono::DateTime;
use chrono::Utc;
use persistence::{Db, PgPool};
use uuid::Uuid;

use crate::application::ports::{CatalogRepository, ParsedChunk};
use crate::domain::book::Book;
use crate::domain::book_file::{BookFile, BookFormat, ImportStatus};

#[derive(Clone)]
pub struct PgCatalogRepository {
    db: Db,
}

impl PgCatalogRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { db: pool.into() }
    }

    /// Repository bound to a handle, e.g. a transaction.
    pub fn with_db(db: Db) -> Self {
        Self { db }
    }
}

#[derive(sqlx::FromRow)]
struct BookRow {
    id: Uuid,
    title: String,
    author: Option<String>,
    published_year: Option<i16>,
    isbn: Option<String>,
    genre: Option<String>,
    synopsis: Option<String>,
    total_pages: Option<i32>,
    cover_url: Option<String>,
    is_public_domain: bool,
    metadata_source: Option<String>,
    created_at: DateTime<Utc>,
}

impl From<BookRow> for Book {
    fn from(r: BookRow) -> Self {
        Self {
            id: r.id,
            title: r.title,
            author: r.author,
            published_year: r.published_year,
            isbn: r.isbn,
            genre: r.genre,
            synopsis: r.synopsis,
            total_pages: r.total_pages,
            cover_url: r.cover_url,
            is_public_domain: r.is_public_domain,
            metadata_source: r.metadata_source,
            created_at: r.created_at,
        }
    }
}

#[derive(sqlx::FromRow)]
struct BookFileRow {
    id: Uuid,
    user_id: Uuid,
    book_id: Option<Uuid>,
    cloud_connection_id: Option<Uuid>,
    source: String,
    file_name: String,
    format: String,
    size_bytes: Option<i64>,
    storage_key: Option<String>,
    import_status: String,
    import_progress: Option<i16>,
    imported_at: Option<DateTime<Utc>>,
    import_error: Option<String>,
    library_item_id: Option<Uuid>,
    created_at: DateTime<Utc>,
}

impl From<BookFileRow> for BookFile {
    fn from(r: BookFileRow) -> Self {
        Self {
            id: r.id,
            user_id: r.user_id,
            book_id: r.book_id,
            cloud_connection_id: r.cloud_connection_id,
            source: r.source,
            file_name: r.file_name,
            format: BookFormat::try_from(r.format).unwrap_or(BookFormat::Pdf),
            size_bytes: r.size_bytes,
            storage_key: r.storage_key,
            import_status: ImportStatus::try_from(r.import_status).unwrap_or(ImportStatus::Pending),
            import_progress: r.import_progress,
            imported_at: r.imported_at,
            import_error: r.import_error,
            library_item_id: r.library_item_id,
            created_at: r.created_at,
        }
    }
}

const SELECT_COLS: &str = "id, title, author, published_year, isbn, genre,
     synopsis, total_pages, cover_url, is_public_domain,
     metadata_source, created_at";

#[async_trait]
impl CatalogRepository for PgCatalogRepository {
    async fn create_book(&self, book: &Book) -> anyhow::Result<Uuid> {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO books (
                id, title, author, published_year, isbn, genre,
                synopsis, total_pages, cover_url, is_public_domain, metadata_source
            ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
            RETURNING id",
        )
        .bind(book.id)
        .bind(&book.title)
        .bind(&book.author)
        .bind(book.published_year)
        .bind(&book.isbn)
        .bind(&book.genre)
        .bind(&book.synopsis)
        .bind(book.total_pages)
        .bind(&book.cover_url)
        .bind(book.is_public_domain)
        .bind(&book.metadata_source)
        .fetch_one(&mut *self.db.conn().await?)
        .await
        .map_err(|e| anyhow::anyhow!("create_book: {e}"))
    }

    async fn find_book(&self, book_id: &Uuid) -> anyhow::Result<Option<Book>> {
        let row =
            sqlx::query_as::<_, BookRow>(&format!("SELECT {SELECT_COLS} FROM books WHERE id = $1"))
                .bind(book_id)
                .fetch_optional(&mut *self.db.conn().await?)
                .await?;

        Ok(row.map(Book::from))
    }

    async fn list_books(&self, user_id: Uuid) -> anyhow::Result<Vec<Book>> {
        let rows = sqlx::query_as::<_, BookRow>(&format!(
            "SELECT {SELECT_COLS} FROM books
             WHERE id IN (SELECT DISTINCT book_id FROM book_files WHERE user_id = $1)
             ORDER BY created_at DESC",
        ))
        .bind(user_id)
        .fetch_all(&mut *self.db.conn().await?)
        .await?;

        Ok(rows.into_iter().map(Book::from).collect())
    }

    async fn update_book(&self, book: &Book) -> anyhow::Result<()> {
        sqlx::query(
            "UPDATE books SET
                title = $1, author = $2, published_year = $3, isbn = $4, genre = $5,
                synopsis = $6, total_pages = $7, cover_url = $8,
                is_public_domain = $9, metadata_source = $10
             WHERE id = $11",
        )
        .bind(&book.title)
        .bind(&book.author)
        .bind(book.published_year)
        .bind(&book.isbn)
        .bind(&book.genre)
        .bind(&book.synopsis)
        .bind(book.total_pages)
        .bind(&book.cover_url)
        .bind(book.is_public_domain)
        .bind(&book.metadata_source)
        .bind(book.id)
        .execute(&mut *self.db.conn().await?)
        .await?;

        Ok(())
    }

    async fn remove_user_copy(
        &self,
        book_id: Uuid,
        user_id: Uuid,
    ) -> anyhow::Result<Option<Vec<String>>> {
        // A savepoint if this repository is already inside a transaction.
        let mut conn = self.db.conn().await?;
        let mut tx = sqlx::Connection::begin(&mut *conn).await?;

        let removed: Vec<Option<String>> = sqlx::query_scalar(
            "DELETE FROM book_files WHERE book_id = $1 AND user_id = $2 RETURNING storage_key",
        )
        .bind(book_id)
        .bind(user_id)
        .fetch_all(&mut *tx)
        .await?;

        if removed.is_empty() {
            return Ok(None);
        }

        // Books can be shared (shelves, plans): only drop the row once
        // nothing else references it.
        sqlx::query(
            "DELETE FROM books b
             WHERE b.id = $1
               AND NOT EXISTS (SELECT 1 FROM book_files     WHERE book_id = b.id)
               AND NOT EXISTS (SELECT 1 FROM library_items  WHERE book_id = b.id)
               AND NOT EXISTS (SELECT 1 FROM plan_day_items WHERE book_id = b.id)",
        )
        .bind(book_id)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(Some(removed.into_iter().flatten().collect()))
    }

    async fn find_book_by_title(&self, title: &str) -> anyhow::Result<Option<Book>> {
        let row = sqlx::query_as::<_, BookRow>(&format!(
            "SELECT {SELECT_COLS} FROM books WHERE lower(title) = lower($1) LIMIT 1",
        ))
        .bind(title)
        .fetch_optional(&mut *self.db.conn().await?)
        .await?;

        Ok(row.map(Book::from))
    }

    async fn find_books_by_author(&self, author: &str) -> anyhow::Result<Vec<Book>> {
        let rows = sqlx::query_as::<_, BookRow>(&format!(
            "SELECT {SELECT_COLS} FROM books WHERE lower(author) = lower($1)",
        ))
        .bind(author)
        .fetch_all(&mut *self.db.conn().await?)
        .await?;

        Ok(rows.into_iter().map(Book::from).collect())
    }

    async fn find_books_by_genre(&self, genre: &str) -> anyhow::Result<Vec<Book>> {
        let rows = sqlx::query_as::<_, BookRow>(&format!(
            "SELECT {SELECT_COLS} FROM books WHERE lower(genre) = lower($1)",
        ))
        .bind(genre)
        .fetch_all(&mut *self.db.conn().await?)
        .await?;

        Ok(rows.into_iter().map(Book::from).collect())
    }

    async fn create_book_file(&self, file: &BookFile) -> anyhow::Result<Uuid> {
        let format = match file.format {
            BookFormat::Pdf => "pdf",
            BookFormat::Epub => "epub",
        };
        let status = file.import_status.as_str();

        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO book_files (
                id, user_id, book_id, cloud_connection_id, source,
                file_name, format, size_bytes, storage_key,
                import_status, import_progress, imported_at
            ) VALUES ($1, $2, $3, $4, $5::cloud_provider, $6, $7::book_format, $8, $9, $10::import_status, $11, $12)
            RETURNING id",
        )
        .bind(file.id)
        .bind(file.user_id)
        .bind(file.book_id)
        .bind(file.cloud_connection_id)
        .bind(&file.source)
        .bind(&file.file_name)
        .bind(format)
        .bind(file.size_bytes)
        .bind(&file.storage_key)
        .bind(status)
        .bind(file.import_progress)
        .bind(file.imported_at)
        .fetch_one(&mut *self.db.conn().await?)
        .await
        .map_err(|e| anyhow::anyhow!("create_book_file: {e}"))
    }

    async fn find_book_file(
        &self,
        file_id: Uuid,
        user_id: Uuid,
    ) -> anyhow::Result<Option<BookFile>> {
        let row = sqlx::query_as::<_, BookFileRow>(
            "SELECT id, user_id, book_id, cloud_connection_id, source::text,
                    file_name, format::text, size_bytes, storage_key,
                    import_status::text, import_progress, imported_at, import_error, library_item_id, created_at
             FROM book_files
             WHERE id = $1 AND user_id = $2",
        )
        .bind(file_id)
        .bind(user_id)
        .fetch_optional(&mut *self.db.conn().await?)
        .await?;

        Ok(row.map(BookFile::from))
    }

    async fn list_book_files(&self, user_id: Uuid) -> anyhow::Result<Vec<BookFile>> {
        let rows = sqlx::query_as::<_, BookFileRow>(
            "SELECT id, user_id, book_id, cloud_connection_id, source::text,
                    file_name, format::text, size_bytes, storage_key,
                    import_status::text, import_progress, imported_at, import_error, library_item_id, created_at
             FROM book_files
             WHERE user_id = $1
             ORDER BY created_at DESC",
        )
        .bind(user_id)
        .fetch_all(&mut *self.db.conn().await?)
        .await?;

        Ok(rows.into_iter().map(BookFile::from).collect())
    }

    async fn update_book_file(&self, file: &BookFile) -> anyhow::Result<()> {
        let status = file.import_status.as_str();

        sqlx::query(
            "UPDATE book_files SET
                book_id         = $1,
                import_status   = $2::import_status,
                import_progress = $3,
                imported_at     = $4,
                storage_key     = $5,
                size_bytes      = $8,
                import_error    = $9,
                library_item_id = $10
             WHERE id = $6 AND user_id = $7",
        )
        .bind(file.book_id)
        .bind(status)
        .bind(file.import_progress)
        .bind(file.imported_at)
        .bind(&file.storage_key)
        .bind(file.id)
        .bind(file.user_id)
        .bind(file.size_bytes)
        .bind(&file.import_error)
        .bind(file.library_item_id)
        .execute(&mut *self.db.conn().await?)
        .await?;

        Ok(())
    }

    async fn add_to_shelf(&self, user_id: Uuid, book_id: Uuid) -> anyhow::Result<Uuid> {
        // The existing entry if the book is already on the shelf.
        Ok(sqlx::query_scalar(
            "INSERT INTO library_items (user_id, book_id) VALUES ($1, $2)
             ON CONFLICT (user_id, book_id) DO UPDATE SET user_id = EXCLUDED.user_id
             RETURNING id",
        )
        .bind(user_id)
        .bind(book_id)
        .fetch_one(&mut *self.db.conn().await?)
        .await?)
    }

    async fn delete_book_file(&self, file_id: Uuid, user_id: Uuid) -> anyhow::Result<()> {
        sqlx::query("DELETE FROM book_files WHERE id = $1 AND user_id = $2")
            .bind(file_id)
            .bind(user_id)
            .execute(&mut *self.db.conn().await?)
            .await?;
        Ok(())
    }

    async fn save_text_chunks(&self, file_id: Uuid, chunks: &[ParsedChunk]) -> anyhow::Result<()> {
        // Delete existing chunks first so re-parsing is idempotent.
        sqlx::query("DELETE FROM book_text_chunks WHERE book_file_id = $1")
            .bind(file_id)
            .execute(&mut *self.db.conn().await?)
            .await?;

        for chunk in chunks {
            sqlx::query(
                "INSERT INTO book_text_chunks (book_file_id, chapter, sequence, text, char_count)
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(file_id)
            .bind(chunk.chapter)
            .bind(chunk.sequence)
            .bind(&chunk.text)
            .bind(chunk.char_count)
            .execute(&mut *self.db.conn().await?)
            .await?;
        }

        Ok(())
    }

    async fn get_text_chunks(
        &self,
        file_id: Uuid,
        chapter: Option<i32>,
    ) -> anyhow::Result<Vec<ParsedChunk>> {
        #[derive(sqlx::FromRow)]
        struct ChunkRow {
            chapter: i32,
            sequence: i32,
            text: String,
            char_count: i32,
        }

        let rows = if let Some(ch) = chapter {
            sqlx::query_as::<_, ChunkRow>(
                "SELECT chapter, sequence, text, char_count
                 FROM book_text_chunks
                 WHERE book_file_id = $1 AND chapter = $2
                 ORDER BY sequence ASC",
            )
            .bind(file_id)
            .bind(ch)
            .fetch_all(&mut *self.db.conn().await?)
            .await?
        } else {
            sqlx::query_as::<_, ChunkRow>(
                "SELECT chapter, sequence, text, char_count
                 FROM book_text_chunks
                 WHERE book_file_id = $1
                 ORDER BY chapter ASC, sequence ASC",
            )
            .bind(file_id)
            .fetch_all(&mut *self.db.conn().await?)
            .await?
        };

        Ok(rows
            .into_iter()
            .map(|r| ParsedChunk {
                chapter: r.chapter,
                sequence: r.sequence,
                text: r.text,
                char_count: r.char_count,
            })
            .collect())
    }
}

/// A claimed import job: the file plus what the worker needs to process it.
pub struct ImportJob {
    pub file: BookFile,
    pub source_url: Option<String>,
    /// Including this attempt.
    pub attempts: i32,
}

#[derive(sqlx::FromRow)]
struct ImportJobRow {
    #[sqlx(flatten)]
    file: BookFileRow,
    source_url: Option<String>,
    import_attempts: i32,
}

/// A worker that died mid-import loses its claim after this long.
const IMPORT_LEASE: &str = "15 minutes";

/// Import job queue operations (`book_files` rows in 'pending'/'importing').
impl PgCatalogRepository {
    /// Queues an `awaiting_upload` file once its bytes are in storage.
    /// False if it isn't the user's or isn't awaiting an upload.
    pub async fn mark_uploaded(
        &self,
        file_id: Uuid,
        user_id: Uuid,
        size_bytes: i64,
    ) -> anyhow::Result<bool> {
        let updated = sqlx::query(
            "UPDATE book_files SET import_status = 'pending', size_bytes = $3,
                    import_progress = 50, import_next_attempt_at = now()
             WHERE id = $1 AND user_id = $2 AND import_status = 'awaiting_upload'",
        )
        .bind(file_id)
        .bind(user_id)
        .bind(size_bytes)
        .execute(&mut *self.db.conn().await?)
        .await?
        .rows_affected();
        Ok(updated == 1)
    }

    /// Records where a queued import downloads from.
    pub async fn set_import_source(&self, file_id: Uuid, source_url: &str) -> anyhow::Result<()> {
        sqlx::query("UPDATE book_files SET source_url = $2 WHERE id = $1")
            .bind(file_id)
            .bind(source_url)
            .execute(&mut *self.db.conn().await?)
            .await?;
        Ok(())
    }

    /// Claims the next due import (`SKIP LOCKED`); an 'importing' row whose
    /// lease expired is reclaimed.
    pub async fn claim_import_job(&self) -> anyhow::Result<Option<ImportJob>> {
        let row: Option<ImportJobRow> = sqlx::query_as(&format!(
            "UPDATE book_files SET
                import_status     = 'importing',
                import_attempts   = import_attempts + 1,
                import_started_at = now(),
                import_progress   = 0
             WHERE id = (
                SELECT id FROM book_files
                WHERE import_next_attempt_at <= now()
                  AND (import_status = 'pending'
                       OR (import_status = 'importing'
                           AND import_started_at < now() - interval '{IMPORT_LEASE}'))
                ORDER BY import_next_attempt_at
                FOR UPDATE SKIP LOCKED
                LIMIT 1
             )
             RETURNING id, user_id, book_id, cloud_connection_id, source::text AS source,
                       file_name, format::text AS format, size_bytes, storage_key,
                       import_status::text AS import_status, import_progress, imported_at,
                       import_error, library_item_id, created_at, source_url, import_attempts"
        ))
        .fetch_optional(&mut *self.db.conn().await?)
        .await?;
        Ok(row.map(|r| ImportJob {
            file: BookFile::from(r.file),
            source_url: r.source_url,
            attempts: r.import_attempts,
        }))
    }

    pub async fn set_import_progress(&self, file_id: Uuid, progress: i16) -> anyhow::Result<()> {
        sqlx::query("UPDATE book_files SET import_progress = $2 WHERE id = $1")
            .bind(file_id)
            .bind(progress)
            .execute(&mut *self.db.conn().await?)
            .await?;
        Ok(())
    }

    /// Puts a job back in the queue to try again after `retry_in_secs`.
    pub async fn retry_import_later(
        &self,
        file_id: Uuid,
        error: &str,
        retry_in_secs: i64,
    ) -> anyhow::Result<()> {
        sqlx::query(
            "UPDATE book_files SET
                import_status = 'pending',
                import_error = $2,
                import_next_attempt_at = now() + make_interval(secs => $3)
             WHERE id = $1",
        )
        .bind(file_id)
        .bind(error)
        .bind(retry_in_secs as f64)
        .execute(&mut *self.db.conn().await?)
        .await?;
        Ok(())
    }

    pub async fn fail_import(&self, file_id: Uuid, error: &str) -> anyhow::Result<()> {
        sqlx::query(
            "UPDATE book_files SET import_status = 'failed', import_error = $2 WHERE id = $1",
        )
        .bind(file_id)
        .bind(error)
        .execute(&mut *self.db.conn().await?)
        .await?;
        Ok(())
    }

    /// Re-queues a failed or completed file; returns whether it was queued.
    pub async fn requeue_import(&self, file_id: Uuid, user_id: Uuid) -> anyhow::Result<bool> {
        let n = sqlx::query(
            "UPDATE book_files SET
                import_status = 'pending', import_error = NULL, import_attempts = 0,
                import_progress = 0, import_next_attempt_at = now()
             WHERE id = $1 AND user_id = $2 AND import_status IN ('failed', 'completed')",
        )
        .bind(file_id)
        .bind(user_id)
        .execute(&mut *self.db.conn().await?)
        .await?
        .rows_affected();
        Ok(n > 0)
    }
}
