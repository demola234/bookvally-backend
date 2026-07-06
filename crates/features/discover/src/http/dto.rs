use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::domain::{BookSearchResult, FriendReadingNow, TrendingEntry};

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct SearchQuery {
    pub q: String,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BookSearchResponse {
    pub id: Uuid,
    pub title: String,
    pub author: Option<String>,
    pub cover_url: Option<String>,
    pub genre: Option<String>,
    pub published_year: Option<i16>,
}

impl From<BookSearchResult> for BookSearchResponse {
    fn from(r: BookSearchResult) -> Self {
        Self {
            id: r.id,
            title: r.title,
            author: r.author,
            cover_url: r.cover_url,
            genre: r.genre,
            published_year: r.published_year,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TrendingResponse {
    pub book_id: Uuid,
    pub title: String,
    pub author: Option<String>,
    pub cover_url: Option<String>,
    pub reader_count: i64,
    pub session_count: i64,
}

impl From<TrendingEntry> for TrendingResponse {
    fn from(e: TrendingEntry) -> Self {
        Self {
            book_id: e.book_id,
            title: e.title,
            author: e.author,
            cover_url: e.cover_url,
            reader_count: e.reader_count,
            session_count: e.session_count,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FriendNowResponse {
    pub user_id: Uuid,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub book_id: Uuid,
    pub book_title: String,
    pub book_cover_url: Option<String>,
    pub since: DateTime<Utc>,
}

impl From<FriendReadingNow> for FriendNowResponse {
    fn from(f: FriendReadingNow) -> Self {
        Self {
            user_id: f.user_id,
            display_name: f.display_name,
            avatar_url: f.avatar_url,
            book_id: f.book_id,
            book_title: f.book_title,
            book_cover_url: f.book_cover_url,
            since: f.since,
        }
    }
}
