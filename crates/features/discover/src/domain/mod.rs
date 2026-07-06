pub mod search_result;
pub mod trending_entry;

use chrono::{DateTime, Utc};
use uuid::Uuid;

pub use search_result::BookSearchResult;
pub use trending_entry::TrendingEntry;

pub struct FriendReadingNow {
    pub user_id: Uuid,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub book_id: Uuid,
    pub book_title: String,
    pub book_cover_url: Option<String>,
    pub since: DateTime<Utc>,
}
