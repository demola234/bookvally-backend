use async_trait::async_trait;
use chrono::NaiveDate;
use persistence::{Db, PgPool};
use rust_decimal::Decimal;
use uuid::Uuid;

use crate::application::ports::StatsRepository;
use crate::domain::{
    project_pace, BookPaceProjection, Dashboard, GenreStat, MonthSummary, PaceInput, StreakInfo,
    WeekSummary,
};

#[derive(Clone)]
pub struct PgStatsRepository {
    db: Db,
}

impl PgStatsRepository {
    pub fn new(db: PgPool) -> Self {
        Self { db: db.into() }
    }

    /// Repository bound to a handle, e.g. a transaction.
    pub fn with_db(db: Db) -> Self {
        Self { db }
    }
}

#[derive(sqlx::FromRow)]
struct WeekRow {
    week_start: NaiveDate,
    minutes: Decimal,
    pages: i32,
    sessions: i32,
    books_finished: i32,
    xp_earned: i32,
}

#[derive(sqlx::FromRow)]
struct MonthRow {
    year: i16,
    month: i16,
    minutes: Decimal,
    pages: i32,
    sessions: i32,
    books_finished: i32,
    xp_earned: i32,
}

#[derive(sqlx::FromRow)]
struct GenreRow {
    genre: String,
    books_read: i32,
    minutes: Decimal,
}

#[derive(sqlx::FromRow)]
struct StreakRow {
    current_length: i32,
    longest_length: i32,
}

#[derive(sqlx::FromRow)]
struct GameStateRow {
    xp_total: i64,
    level: i32,
}

#[derive(sqlx::FromRow)]
struct BooksFinishedRow {
    count: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct PaceItemRow {
    finished: bool,
    current_page: i32,
    progress_pct: Decimal,
    total_pages: Option<i32>,
    today: NaiveDate,
}

/// Weekly history in the user's local weeks, newest first, one row per week
/// (empty weeks as zeros). Minutes, pages and sessions come from the read
/// model; books finished and XP from their source tables.
const WEEKLY_SQL: &str = "
    WITH u AS (SELECT timezone AS tz, (now() AT TIME ZONE timezone)::date AS today
               FROM users WHERE id = $1),
    w AS (SELECT (date_trunc('week', u.today) - make_interval(weeks => i))::date AS start, u.tz
          FROM u, generate_series(0, $2 - 1) i)
    SELECT w.start AS week_start,
           COALESCE(s.minutes, 0) AS minutes, COALESCE(s.pages, 0) AS pages,
           COALESCE(s.sessions, 0) AS sessions,
           (SELECT count(*)::int FROM library_items li
             WHERE li.user_id = $1 AND li.status = 'finished'
               AND li.finished_at >= w.start::timestamp AT TIME ZONE w.tz
               AND li.finished_at < (w.start + 7)::timestamp AT TIME ZONE w.tz) AS books_finished,
           (SELECT COALESCE(sum(amount), 0)::int FROM xp_events x
             WHERE x.user_id = $1
               AND x.created_at >= w.start::timestamp AT TIME ZONE w.tz
               AND x.created_at < (w.start + 7)::timestamp AT TIME ZONE w.tz) AS xp_earned
    FROM w
    LEFT JOIN weekly_reading_summaries s ON s.user_id = $1 AND s.week_start = w.start
    ORDER BY w.start DESC";

/// Monthly history, like `WEEKLY_SQL`.
const MONTHLY_SQL: &str = "
    WITH u AS (SELECT timezone AS tz, (now() AT TIME ZONE timezone)::date AS today
               FROM users WHERE id = $1),
    m AS (SELECT (date_trunc('month', u.today) - make_interval(months => i))::date AS start, u.tz
          FROM u, generate_series(0, $2 - 1) i)
    SELECT EXTRACT(YEAR FROM m.start)::smallint AS year,
           EXTRACT(MONTH FROM m.start)::smallint AS month,
           COALESCE(s.minutes, 0) AS minutes, COALESCE(s.pages, 0) AS pages,
           COALESCE(s.sessions, 0) AS sessions,
           (SELECT count(*)::int FROM library_items li
             WHERE li.user_id = $1 AND li.status = 'finished'
               AND li.finished_at >= m.start::timestamp AT TIME ZONE m.tz
               AND li.finished_at < (m.start + interval '1 month') AT TIME ZONE m.tz) AS books_finished,
           (SELECT COALESCE(sum(amount), 0)::int FROM xp_events x
             WHERE x.user_id = $1
               AND x.created_at >= m.start::timestamp AT TIME ZONE m.tz
               AND x.created_at < (m.start + interval '1 month') AT TIME ZONE m.tz) AS xp_earned
    FROM m
    LEFT JOIN monthly_reading_summaries s
           ON s.user_id = $1 AND s.year = EXTRACT(YEAR FROM m.start)
          AND s.month = EXTRACT(MONTH FROM m.start)
    ORDER BY m.start DESC";

/// Per genre (case-insensitive): books finished and minutes read. Books with
/// no genre are left out.
const GENRES_SQL: &str = "
    SELECT min(trim(b.genre)) AS genre,
           (count(*) FILTER (WHERE li.status = 'finished'))::int AS books_read,
           COALESCE(sum(s.minutes), 0) AS minutes
    FROM library_items li
    JOIN books b ON b.id = li.book_id
    LEFT JOIN LATERAL (
        SELECT sum(minutes) AS minutes FROM reading_sessions rs
        WHERE rs.library_item_id = li.id AND rs.user_id = $1
    ) s ON true
    WHERE li.user_id = $1 AND trim(b.genre) <> ''
    GROUP BY lower(trim(b.genre))
    HAVING count(*) FILTER (WHERE li.status = 'finished') > 0 OR sum(s.minutes) > 0
    ORDER BY minutes DESC, books_read DESC";

#[async_trait]
impl StatsRepository for PgStatsRepository {
    async fn get_dashboard(&self, user_id: Uuid) -> anyhow::Result<Dashboard> {
        let current_week = self
            .get_weekly_history(user_id, 1)
            .await?
            .into_iter()
            .next();
        let recent_months = self.get_monthly_history(user_id, 6).await?;
        let genre_breakdown: Vec<GenreStat> = sqlx::query_as::<_, GenreRow>(GENRES_SQL)
            .bind(user_id)
            .fetch_all(&mut *self.db.conn().await?)
            .await?
            .into_iter()
            .map(|r| GenreStat {
                genre: r.genre,
                books_read: r.books_read,
                minutes: r.minutes,
            })
            .collect();

        // 4. Streak
        let streak = sqlx::query_as!(
            StreakRow,
            r#"
            SELECT current_length, longest_length
            FROM streaks WHERE user_id = $1
            "#,
            user_id,
        )
        .fetch_optional(&mut *self.db.conn().await?)
        .await?
        .map(|r| StreakInfo {
            current_length: r.current_length,
            longest_length: r.longest_length,
        });

        // 5. XP + level
        let game = sqlx::query_as!(
            GameStateRow,
            r#"
            SELECT xp_total, level FROM user_game_state WHERE user_id = $1
            "#,
            user_id,
        )
        .fetch_optional(&mut *self.db.conn().await?)
        .await?;
        let (xp_total, level) = game.map(|g| (g.xp_total, g.level)).unwrap_or((0, 1));

        // 6. Total books finished
        let finished_row = sqlx::query_as!(
            BooksFinishedRow,
            r#"
            SELECT COUNT(*) AS count
            FROM library_items
            WHERE user_id = $1 AND status = 'finished'
            "#,
            user_id,
        )
        .fetch_one(&mut *self.db.conn().await?)
        .await?;
        let books_finished_all_time = finished_row.count.unwrap_or(0) as i32;

        Ok(Dashboard {
            user_id,
            streak,
            current_week,
            recent_months,
            genre_breakdown,
            xp_total,
            level,
            books_finished_all_time,
        })
    }

    async fn get_weekly_history(
        &self,
        user_id: Uuid,
        weeks: i64,
    ) -> anyhow::Result<Vec<WeekSummary>> {
        let rows: Vec<WeekRow> = sqlx::query_as(WEEKLY_SQL)
            .bind(user_id)
            .bind(weeks as i32)
            .fetch_all(&mut *self.db.conn().await?)
            .await?;
        Ok(rows
            .into_iter()
            .map(|r| WeekSummary {
                week_start: r.week_start,
                minutes: r.minutes,
                pages: r.pages,
                sessions: r.sessions,
                books_finished: r.books_finished,
                xp_earned: r.xp_earned,
            })
            .collect())
    }

    async fn get_monthly_history(
        &self,
        user_id: Uuid,
        months: i64,
    ) -> anyhow::Result<Vec<MonthSummary>> {
        let rows: Vec<MonthRow> = sqlx::query_as(MONTHLY_SQL)
            .bind(user_id)
            .bind(months as i32)
            .fetch_all(&mut *self.db.conn().await?)
            .await?;
        Ok(rows
            .into_iter()
            .map(|r| MonthSummary {
                year: r.year,
                month: r.month,
                minutes: r.minutes,
                pages: r.pages,
                sessions: r.sessions,
                books_finished: r.books_finished,
                xp_earned: r.xp_earned,
            })
            .collect())
    }

    async fn get_book_pace(
        &self,
        user_id: Uuid,
        library_item_id: Uuid,
    ) -> anyhow::Result<Option<BookPaceProjection>> {
        let item: Option<PaceItemRow> = sqlx::query_as(
            "SELECT li.status = 'finished' AS finished,
                    COALESCE(li.current_page, 0) AS current_page,
                    COALESCE(li.progress_pct, 0) AS progress_pct,
                    b.total_pages,
                    (now() AT TIME ZONE u.timezone)::date AS today
             FROM library_items li
             JOIN books b ON b.id = li.book_id
             JOIN users u ON u.id = li.user_id
             WHERE li.id = $2 AND li.user_id = $1",
        )
        .bind(user_id)
        .bind(library_item_id)
        .fetch_optional(&mut *self.db.conn().await?)
        .await?;
        let Some(item) = item else {
            return Ok(None);
        };

        let days: Vec<(NaiveDate, i64, Decimal)> = sqlx::query_as(
            "SELECT (rs.ended_at AT TIME ZONE u.timezone)::date AS day,
                    COALESCE(sum(GREATEST(rs.pages_read, 0)), 0)::bigint AS pages,
                    COALESCE(sum(GREATEST(rs.minutes, 0)), 0) AS minutes
             FROM reading_sessions rs
             JOIN users u ON u.id = rs.user_id
             WHERE rs.library_item_id = $2 AND rs.user_id = $1 AND rs.ended_at IS NOT NULL
             GROUP BY 1",
        )
        .bind(user_id)
        .bind(library_item_id)
        .fetch_all(&mut *self.db.conn().await?)
        .await?;

        Ok(Some(project_pace(&PaceInput {
            library_item_id,
            finished: item.finished,
            current_page: item.current_page,
            progress_pct: item.progress_pct,
            total_pages: item.total_pages,
            today: item.today,
            days,
        })))
    }

    async fn record_reading_session(
        &self,
        user_id: Uuid,
        week_start: NaiveDate,
        year: i16,
        month: i16,
        minutes: Decimal,
        pages: i32,
    ) -> anyhow::Result<()> {
        sqlx::query!(
            r#"
            INSERT INTO weekly_reading_summaries (user_id, week_start, minutes, pages, sessions)
            VALUES ($1, $2, $3, $4, 1)
            ON CONFLICT (user_id, week_start)
            DO UPDATE SET
                minutes  = weekly_reading_summaries.minutes  + EXCLUDED.minutes,
                pages    = weekly_reading_summaries.pages    + EXCLUDED.pages,
                sessions = weekly_reading_summaries.sessions + 1,
                updated_at = now()
            "#,
            user_id,
            week_start,
            minutes,
            pages,
        )
        .execute(&mut *self.db.conn().await?)
        .await?;

        sqlx::query!(
            r#"
            INSERT INTO monthly_reading_summaries (user_id, year, month, minutes, pages, sessions)
            VALUES ($1, $2, $3, $4, $5, 1)
            ON CONFLICT (user_id, year, month)
            DO UPDATE SET
                minutes  = monthly_reading_summaries.minutes  + EXCLUDED.minutes,
                pages    = monthly_reading_summaries.pages    + EXCLUDED.pages,
                sessions = monthly_reading_summaries.sessions + 1,
                updated_at = now()
            "#,
            user_id,
            year as i32,
            month as i32,
            minutes,
            pages,
        )
        .execute(&mut *self.db.conn().await?)
        .await?;

        Ok(())
    }
}
