use async_trait::async_trait;
use chrono::NaiveDate;
use persistence::PgPool;
use rust_decimal::Decimal;
use uuid::Uuid;

use crate::application::ports::StatsRepository;
use crate::domain::{BookPaceProjection, Dashboard, GenreStat, MonthSummary, StreakInfo, WeekSummary};

#[derive(Clone)]
pub struct PgStatsRepository {
    db: PgPool,
}

impl PgStatsRepository {
    pub fn new(db: PgPool) -> Self {
        Self { db }
    }
}

// ── Row structs ───────────────────────────────────────────────────────────────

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
struct PaceRow {
    library_item_id: Uuid,
    avg_pages_per_day: Option<Decimal>,
    avg_minutes_per_day: Option<Decimal>,
    projected_finish_on: Option<NaiveDate>,
}

// ── impl ──────────────────────────────────────────────────────────────────────

#[async_trait]
impl StatsRepository for PgStatsRepository {
    async fn get_dashboard(&self, user_id: Uuid) -> anyhow::Result<Dashboard> {
        // 1. Current week summary
        let current_week = sqlx::query_as!(
            WeekRow,
            r#"
            SELECT week_start, minutes, pages, sessions, books_finished, xp_earned
            FROM weekly_reading_summaries
            WHERE user_id = $1
              AND week_start = date_trunc('week', now())::date
            "#,
            user_id,
        )
        .fetch_optional(&self.db)
        .await?
        .map(|r| WeekSummary {
            week_start: r.week_start,
            minutes: r.minutes,
            pages: r.pages,
            sessions: r.sessions,
            books_finished: r.books_finished,
            xp_earned: r.xp_earned,
        });

        // 2. Last 6 months
        let month_rows = sqlx::query_as!(
            MonthRow,
            r#"
            SELECT year, month, minutes, pages, sessions, books_finished
            FROM monthly_reading_summaries
            WHERE user_id = $1
            ORDER BY year DESC, month DESC
            LIMIT 6
            "#,
            user_id,
        )
        .fetch_all(&self.db)
        .await?;
        let recent_months = month_rows
            .into_iter()
            .map(|r| MonthSummary {
                year: r.year,
                month: r.month,
                minutes: r.minutes,
                pages: r.pages,
                sessions: r.sessions,
                books_finished: r.books_finished,
            })
            .collect();

        // 3. Genre breakdown
        let genre_rows = sqlx::query_as!(
            GenreRow,
            r#"
            SELECT genre, books_read, minutes
            FROM user_genre_stats
            WHERE user_id = $1
            ORDER BY minutes DESC
            "#,
            user_id,
        )
        .fetch_all(&self.db)
        .await?;
        let genre_breakdown = genre_rows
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
        .fetch_optional(&self.db)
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
        .fetch_optional(&self.db)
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
        .fetch_one(&self.db)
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
        let rows = sqlx::query_as!(
            WeekRow,
            r#"
            SELECT week_start, minutes, pages, sessions, books_finished, xp_earned
            FROM weekly_reading_summaries
            WHERE user_id = $1
            ORDER BY week_start DESC
            LIMIT $2
            "#,
            user_id,
            weeks,
        )
        .fetch_all(&self.db)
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
        let rows = sqlx::query_as!(
            MonthRow,
            r#"
            SELECT year, month, minutes, pages, sessions, books_finished
            FROM monthly_reading_summaries
            WHERE user_id = $1
            ORDER BY year DESC, month DESC
            LIMIT $2
            "#,
            user_id,
            months,
        )
        .fetch_all(&self.db)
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
            })
            .collect())
    }

    async fn get_book_pace(
        &self,
        user_id: Uuid,
        library_item_id: Uuid,
    ) -> anyhow::Result<Option<BookPaceProjection>> {
        let row = sqlx::query_as!(
            PaceRow,
            r#"
            SELECT library_item_id, avg_pages_per_day, avg_minutes_per_day, projected_finish_on
            FROM book_pace_projections
            WHERE user_id = $1 AND library_item_id = $2
            "#,
            user_id,
            library_item_id,
        )
        .fetch_optional(&self.db)
        .await?;
        Ok(row.map(|r| BookPaceProjection {
            library_item_id: r.library_item_id,
            avg_pages_per_day: r.avg_pages_per_day,
            avg_minutes_per_day: r.avg_minutes_per_day,
            projected_finish_on: r.projected_finish_on,
        }))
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
        .execute(&self.db)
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
        .execute(&self.db)
        .await?;

        Ok(())
    }
}
