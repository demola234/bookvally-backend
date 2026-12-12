use async_trait::async_trait;
use chrono::{DateTime, Utc};
use persistence::PgPool;
use uuid::Uuid;

use crate::application::ports::DiscoverRepository;
use crate::domain::{BookSearchResult, FriendReadingNow, TrendingEntry};

/// Distinct holders needed before a book that isn't public domain or the
/// viewer's own becomes discoverable, so one person's upload stays private.
pub const MIN_SHARED_HOLDERS: i64 = 3;

/// Which books viewer `$4` may discover (`$5` = [`MIN_SHARED_HOLDERS`]).
const DISCOVERABLE: &str = r#"(
    b.is_public_domain
    OR EXISTS (SELECT 1 FROM library_items li WHERE li.book_id = b.id AND li.user_id = $4)
    OR EXISTS (SELECT 1 FROM book_files bf WHERE bf.book_id = b.id AND bf.user_id = $4)
    OR (SELECT count(*) FROM (
            SELECT user_id FROM library_items WHERE book_id = b.id
            UNION
            SELECT user_id FROM book_files WHERE book_id = b.id
        ) holders) >= $5
)"#;

/// Escapes LIKE wildcards so user input matches literally.
fn escape_like(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        if matches!(c, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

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
        viewer: Uuid,
        query: &str,
        limit: i64,
        offset: i64,
    ) -> anyhow::Result<Vec<BookSearchResult>> {
        let pattern = format!("%{}%", escape_like(query));
        let rows: Vec<BookRow> = sqlx::query_as(&format!(
            r#"
            SELECT b.id, b.title, b.author, b.cover_url, b.genre, b.published_year
            FROM books b
            WHERE (b.title ILIKE $1 ESCAPE '\' OR b.author ILIKE $1 ESCAPE '\')
              AND {DISCOVERABLE}
            ORDER BY b.title, b.id
            LIMIT $2 OFFSET $3
            "#
        ))
        .bind(pattern)
        .bind(limit)
        .bind(offset)
        .bind(viewer)
        .bind(MIN_SHARED_HOLDERS)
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
        // Aggregates everyone's reading: require enough distinct readers so no
        // individual's upload or reading surfaces.
        let rows: Vec<TrendingRow> = sqlx::query_as(
            r#"
            SELECT
                b.id                       AS book_id,
                b.title                    AS title,
                b.author                   AS author,
                b.cover_url                AS cover_url,
                COUNT(DISTINCT rs.user_id) AS reader_count,
                COUNT(rs.id)               AS session_count
            FROM reading_sessions rs
            JOIN library_items li ON li.id = rs.library_item_id
            JOIN books b ON b.id = li.book_id
            WHERE rs.started_at >= NOW() - ($1::bigint * interval '1 hour')
            GROUP BY b.id, b.title, b.author, b.cover_url
            HAVING COUNT(DISTINCT rs.user_id) >= $3
            ORDER BY COUNT(DISTINCT rs.user_id) DESC, b.id
            LIMIT $2
            "#,
        )
        .bind(window_hours)
        .bind(limit)
        .bind(MIN_SHARED_HOLDERS)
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
            LEFT JOIN user_settings us ON us.user_id = rs.user_id
            WHERE COALESCE(us.activity_sharing, true)
            AND rs.user_id IN (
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

#[cfg(test)]
mod tests {
    use super::escape_like;

    #[test]
    fn like_wildcards_are_escaped() {
        assert_eq!(escape_like("dune"), "dune");
        assert_eq!(escape_like("%"), "\\%");
        assert_eq!(escape_like("a_b"), "a\\_b");
        assert_eq!(escape_like("100%\\"), "100\\%\\\\");
    }
}
