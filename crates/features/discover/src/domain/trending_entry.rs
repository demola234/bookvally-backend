use uuid::Uuid;

pub struct TrendingEntry {
    pub book_id: Uuid,
    pub title: String,
    pub author: Option<String>,
    pub cover_url: Option<String>,
    pub reader_count: i64,
    pub session_count: i64,
}
