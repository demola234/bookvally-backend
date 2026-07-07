use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const READING_SESSION_LOGGED: &str = "reading_session.logged";
pub const BOOK_FINISHED: &str = "book.finished";

/// Published to `reading.event` whenever a reading session is saved via the library endpoint.
/// Shape is intentionally identical to `reader::events::ReadingSessionLogged` so that
/// gamification and streaks consumers need no changes — Kafka is the contract.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadingSessionLogged {
    pub user_id: Uuid,
    pub library_item_id: Uuid,
    pub minutes: f64,
    pub pages_read: i32,
    pub session_mode: String,
    pub logged_at: DateTime<Utc>,
}

/// Published to `reading.event` when a user marks a library item as finished.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookFinished {
    pub user_id: Uuid,
    pub library_item_id: Uuid,
    pub finished_at: DateTime<Utc>,
}
