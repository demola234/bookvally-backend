use crate::domain::book::Book;
use crate::domain::book_file::{BookFile, BookFormat};
use async_trait::async_trait;
use uuid::Uuid;

pub struct ParsedChunk {
    pub chapter: i32,
    pub sequence: i32,
    pub text: String,
    pub char_count: i32,
}

pub struct ParsedBook {
    pub title: Option<String>,
    pub author: Option<String>,
    pub page_count: Option<i32>,
    pub language: Option<String>,
    pub cover_bytes: Option<Vec<u8>>,
    pub chunks: Vec<ParsedChunk>,
}

#[async_trait]
pub trait CatalogRepository: Send + Sync {
    async fn create_book(&self, book: &Book) -> anyhow::Result<Uuid>;
    async fn find_book(&self, book_id: &Uuid) -> anyhow::Result<Option<Book>>;
    async fn list_books(&self, user_id: Uuid) -> anyhow::Result<Vec<Book>>;
    async fn update_book(&self, book: &Book) -> anyhow::Result<()>;
    /// Removes the caller's files for a book (deleting the book only once
    /// nothing references it). Returns the removed storage keys, or `None` if
    /// the caller has no files for it.
    async fn remove_user_copy(
        &self,
        book_id: Uuid,
        user_id: Uuid,
    ) -> anyhow::Result<Option<Vec<String>>>;
    async fn find_book_by_title(&self, title: &str) -> anyhow::Result<Option<Book>>;
    async fn find_books_by_author(&self, author: &str) -> anyhow::Result<Vec<Book>>;
    async fn find_books_by_genre(&self, genre: &str) -> anyhow::Result<Vec<Book>>;

    // book files
    async fn create_book_file(&self, file: &BookFile) -> anyhow::Result<Uuid>;
    async fn find_book_file(
        &self,
        file_id: Uuid,
        user_id: Uuid,
    ) -> anyhow::Result<Option<BookFile>>;
    async fn list_book_files(&self, user_id: Uuid) -> anyhow::Result<Vec<BookFile>>;
    async fn update_book_file(&self, file: &BookFile) -> anyhow::Result<()>;
    /// Puts the book on the user's shelf (no-op if it's there); returns the
    /// library item id.
    async fn add_to_shelf(&self, user_id: Uuid, book_id: Uuid) -> anyhow::Result<Uuid>;
    async fn delete_book_file(&self, file_id: Uuid, user_id: Uuid) -> anyhow::Result<()>;

    // tts text chunks
    async fn save_text_chunks(&self, file_id: Uuid, chunks: &[ParsedChunk]) -> anyhow::Result<()>;
    async fn get_text_chunks(
        &self,
        file_id: Uuid,
        chapter: Option<i32>,
    ) -> anyhow::Result<Vec<ParsedChunk>>;
}

#[async_trait]
pub trait FileParser: Send + Sync {
    async fn parse(&self, storage_key: &str, format: BookFormat) -> anyhow::Result<ParsedBook>;
}
