use async_trait::async_trait;
use uuid::Uuid;

use crate::domain::{BookSearchResult, FriendReadingNow, TrendingEntry};

#[async_trait]
pub trait DiscoverRepository: Send + Sync + 'static {
    /// Books matching `query` that `viewer` may discover: public domain,
    /// their own, or held by enough users to be shared catalog entries.
    async fn search_books(
        &self,
        viewer: Uuid,
        query: &str,
        limit: i64,
        offset: i64,
    ) -> anyhow::Result<Vec<BookSearchResult>>;

    async fn trending_books(
        &self,
        window_hours: i64,
        limit: i64,
    ) -> anyhow::Result<Vec<TrendingEntry>>;

    async fn friends_reading_now(
        &self,
        user_id: Uuid,
        active_within_minutes: i64,
    ) -> anyhow::Result<Vec<FriendReadingNow>>;
}
