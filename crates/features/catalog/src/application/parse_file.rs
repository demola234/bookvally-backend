use chrono::Utc;

use crate::application::ports::{CatalogRepository, ParsedBook};
use crate::domain::book::Book;
use crate::domain::book_file::{BookFile, ImportStatus};

/// Final step of an import: create or refresh the book, store its text and
/// mark the file completed. Run in one transaction with the imported event.
pub async fn complete_import<R: CatalogRepository>(
    repository: &R,
    file: &mut BookFile,
    parsed: ParsedBook,
) -> anyhow::Result<Book> {
    let book = match file.book_id {
        Some(id) => match repository.find_book(&id).await? {
            Some(mut book) => {
                if let Some(t) = parsed.title {
                    book.title = t;
                }
                if let Some(a) = parsed.author {
                    book.author = Some(a);
                }
                if let Some(p) = parsed.page_count {
                    book.total_pages = Some(p);
                }
                if let Some(l) = parsed.language {
                    book.metadata_source = Some(l);
                }
                repository.update_book(&book).await?;
                book
            }
            None => create_book(repository, file, &parsed).await?,
        },
        None => create_book(repository, file, &parsed).await?,
    };

    file.book_id = Some(book.id);
    file.library_item_id = Some(repository.add_to_shelf(file.user_id, book.id).await?);
    file.import_status = ImportStatus::Completed;
    file.import_progress = Some(100);
    file.imported_at = Some(Utc::now());
    file.import_error = None;
    repository.update_book_file(file).await?;

    if !parsed.chunks.is_empty() {
        repository.save_text_chunks(file.id, &parsed.chunks).await?;
    }
    Ok(book)
}

async fn create_book<R: CatalogRepository>(
    repository: &R,
    file: &BookFile,
    parsed: &ParsedBook,
) -> anyhow::Result<Book> {
    let mut book = Book::new(
        parsed
            .title
            .clone()
            .unwrap_or_else(|| file.file_name.clone()),
    );
    book.author = parsed.author.clone();
    book.total_pages = parsed.page_count;
    let id = repository.create_book(&book).await?;
    book.id = id;
    Ok(book)
}
