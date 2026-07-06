use async_trait::async_trait;
use chrono::{DateTime, Utc};
use persistence::PgPool;
use uuid::Uuid;

use crate::application::ports::DiscoverRepository;
use crate::domain::{BookSearchResult, FriendReadingNow, TrendingEntry};

#[derive(Clone)]
pub struct PgDiscoverRepository {
    db: PgPool,
}

impl PgDiscoverRepository {
    pub fn new(db: PgPool) -> Self {
        Self { db }
    }
}

#[derive(sqlx::FromRow)]
struct BookRow {
    id: Uuid,
    title: String,
    author: Option<String>,
    cover_url: Option<String>,
    genre: Option<String>,
    published_year: Option<i16>,
}

#[derive(sqlx::FromRow)]
struct TrendingRow {
    book_id: Uuid,
    title: String,
    author: Option<String>,
    cover_url: Option<String>,
    reader_count: i64,
    session_count: i64,
}

#[derive(sqlx::FromRow)]
struct FriendRow {
    user_id: Uuid,
    display_name: Option<String>,
    avatar_url: Option<String>,
    book_id: Uuid,
    book_title: String,
    book_cover_url: Option<String>,
    since: DateTime<Utc>,
}

#[async_trait]
impl DiscoverRepository for PgDiscoverRepository {
    async fn search_books(
        &self,
        query: &str,
        limit: i64,
        offset: i64,
    ) -> anyhow::Result<Vec<BookSearchResult>> {
        let pattern = format!("%{}%", query);
        let rows = sqlx::query_as!(
            BookRow,
            r#"
            SELECT id, title, author, cover_url, genre, published_year
            FROM books
            WHERE title ILIKE $1 OR author ILIKE $1
            ORDER BY title
            LIMIT $2 OFFSET $3
            "#,
            pattern,
            limit,
            offset,
        )
        .fetch_all(&self.db)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| BookSearchResult {
                id: r.id,
                title: r.title,
                author: r.author,
                cover_url: r.cover_url,
                genre: r.genre,
                published_year: r.published_year,
            })
            .collect())
    }

    async fn trending_books(
        &self,
        window_hours: i64,
        limit: i64,
    ) -> anyhow::Result<Vec<TrendingEntry>> {
        let rows = sqlx::query_as!(
            TrendingRow,
            r#"
            SELECT
                b.id           AS book_id,
                b.title        AS title,
                b.author       AS author,
                b.cover_url    AS cover_url,
                COUNT(DISTINCT rs.user_id) AS "reader_count!: i64",
                COUNT(rs.id)              AS "session_count!: i64"
            FROM reading_sessions rs
            JOIN library_items li ON li.id = rs.library_item_id
            JOIN books b ON b.id = li.book_id
            WHERE rs.started_at >= NOW() - ($1::bigint * interval '1 hour')
            GROUP BY b.id, b.title, b.author, b.cover_url
            ORDER BY COUNT(DISTINCT rs.user_id) DESC
            LIMIT $2
            "#,
            window_hours,
            limit,
        )
        .fetch_all(&self.db)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| TrendingEntry {
                book_id: r.book_id,
                title: r.title,
                author: r.author,
                cover_url: r.cover_url,
                reader_count: r.reader_count,
                session_count: r.session_count,
            })
            .collect())
    }

    async fn friends_reading_now(
        &self,
        user_id: Uuid,
        active_within_minutes: i64,
    ) -> anyhow::Result<Vec<FriendReadingNow>> {
        let rows = sqlx::query_as!(
            FriendRow,
            r#"
            SELECT
                u.id           AS user_id,
                u.display_name AS display_name,
                u.avatar_url   AS avatar_url,
                b.id           AS book_id,
                b.title        AS book_title,
                b.cover_url    AS book_cover_url,
                rs.started_at  AS since
            FROM reading_sessions rs
            JOIN library_items li ON li.id = rs.library_item_id
            JOIN books b          ON b.id  = li.book_id
            JOIN users u          ON u.id  = rs.user_id
            WHERE rs.user_id IN (
                SELECT CASE
                    WHEN requester_id = $1 THEN addressee_id
                    ELSE requester_id
                END
                FROM friendships
                WHERE (requester_id = $1 OR addressee_id = $1)
                  AND status = 'accepted'
            )
            AND rs.started_at >= NOW() - ($2::bigint * interval '1 minute')
            ORDER BY rs.started_at DESC
            "#,
            user_id,
            active_within_minutes,
        )
        .fetch_all(&self.db)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| FriendReadingNow {
                user_id: r.user_id,
                display_name: r.display_name,
                avatar_url: r.avatar_url,
                book_id: r.book_id,
                book_title: r.book_title,
                book_cover_url: r.book_cover_url,
                since: r.since,
            })
            .collect())
    }
}
