use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const BOOK_FILE_IMPORTED: &str = "book_file.imported";

/// Published to `catalog.event` when a queued import finishes and the book
/// is ready to read.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookFileImported {
    pub user_id: Uuid,
    pub book_file_id: Uuid,
    pub book_id: Uuid,
    pub title: String,
    /// The book's entry on the user's shelf.
    #[serde(default)]
    pub library_item_id: Option<Uuid>,
}
