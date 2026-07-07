use async_trait::async_trait;
use chrono::NaiveDate;
use persistence::PgPool;
use rust_decimal::Decimal;
use uuid::Uuid;

use crate::application::ports::StreakRepository;
use crate::domain::{DailyActivity, Streak};

#[derive(Clone)]
pub struct PgStreakRepository {
    db: PgPool,
}

impl PgStreakRepository {
    pub fn new(db: PgPool) -> Self {
        Self { db }
    }
}

#[derive(sqlx::FromRow)]
struct StreakRow {
    user_id: Uuid,
    current_length: i32,
    longest_length: i32,
    started_on: Option<NaiveDate>,
    last_extended_on: Option<NaiveDate>,
    freezes_equipped: i16,
}

#[derive(sqlx::FromRow)]
struct ActivityRow {
    user_id: Uuid,
    activity_date: NaiveDate,
    minutes: Option<Decimal>,
    pages: Option<i32>,
    xp_earned: Option<i32>,
    met_daily_goal: bool,
}

#[async_trait]
impl StreakRepository for PgStreakRepository {
    async fn get_or_create(&self, user_id: Uuid) -> anyhow::Result<Streak> {
        let row = sqlx::query_as!(
            StreakRow,
            r#"
            INSERT INTO streaks (user_id)
            VALUES ($1)
            ON CONFLICT (user_id) DO UPDATE SET updated_at = streaks.updated_at
            RETURNING user_id, current_length, longest_length,
                      started_on, last_extended_on, freezes_equipped
            "#,
            user_id,
        )
        .fetch_one(&self.db)
        .await?;

        Ok(Streak {
            user_id: row.user_id,
            current_length: row.current_length,
            longest_length: row.longest_length,
            started_on: row.started_on,
            last_extended_on: row.last_extended_on,
            freezes_equipped: row.freezes_equipped,
        })
    }

    async fn save_streak(&self, streak: &Streak) -> anyhow::Result<()> {
        sqlx::query!(
            r#"
            UPDATE streaks SET
                current_length   = $2,
                longest_length   = $3,
                started_on       = $4,
                last_extended_on = $5,
                freezes_equipped = $6,
                updated_at       = now()
            WHERE user_id = $1
            "#,
            streak.user_id,
            streak.current_length,
            streak.longest_length,
            streak.started_on,
            streak.last_extended_on,
            streak.freezes_equipped,
        )
        .execute(&self.db)
        .await?;
        Ok(())
    }

    async fn get_or_create_activity(
        &self,
        user_id: Uuid,
        date: NaiveDate,
    ) -> anyhow::Result<DailyActivity> {
        let row = sqlx::query_as!(
            ActivityRow,
            r#"
            INSERT INTO daily_activity (user_id, activity_date)
            VALUES ($1, $2)
            ON CONFLICT (user_id, activity_date) DO UPDATE SET updated_at = daily_activity.updated_at
            RETURNING user_id, activity_date, minutes, pages, xp_earned, met_daily_goal
            "#,
            user_id,
            date,
        )
        .fetch_one(&self.db)
        .await?;

        Ok(DailyActivity {
            user_id: row.user_id,
            activity_date: row.activity_date,
            minutes: row.minutes.unwrap_or_default(),
            pages: row.pages.unwrap_or_default(),
            xp_earned: row.xp_earned.unwrap_or_default(),
            met_daily_goal: row.met_daily_goal,
        })
    }

    async fn save_activity(&self, activity: &DailyActivity) -> anyhow::Result<()> {
        sqlx::query!(
            r#"
            UPDATE daily_activity SET
                minutes        = $3,
                pages          = $4,
                xp_earned      = $5,
                met_daily_goal = $6,
                updated_at     = now()
            WHERE user_id = $1 AND activity_date = $2
            "#,
            activity.user_id,
            activity.activity_date,
            activity.minutes,
            activity.pages,
            activity.xp_earned,
            activity.met_daily_goal,
        )
        .execute(&self.db)
        .await?;
        Ok(())
    }

    async fn count_available_freezes(&self, user_id: Uuid) -> anyhow::Result<i64> {
        let row = sqlx::query!(
            "SELECT COUNT(*) AS count FROM streak_freezes WHERE user_id = $1 AND status = 'available'",
            user_id,
        )
        .fetch_one(&self.db)
        .await?;
        Ok(row.count.unwrap_or(0))
    }

    async fn consume_one_freeze(&self, user_id: Uuid, used_on: NaiveDate) -> anyhow::Result<()> {
        sqlx::query!(
            r#"
            UPDATE streak_freezes SET status = 'used', used_on = $2
            WHERE id = (
                SELECT id FROM streak_freezes
                WHERE user_id = $1 AND status = 'available'
                ORDER BY acquired_at
                LIMIT 1
            )
            "#,
            user_id,
            used_on,
        )
        .execute(&self.db)
        .await?;
        Ok(())
    }

    async fn find_streaks_needing_rollover(
        &self,
        yesterday: NaiveDate,
    ) -> anyhow::Result<Vec<Uuid>> {
        let rows = sqlx::query!(
            r#"
            SELECT user_id FROM streaks
            WHERE current_length > 0
              AND (last_extended_on IS NULL OR last_extended_on < $1)
            "#,
            yesterday,
        )
        .fetch_all(&self.db)
        .await?;
        Ok(rows.into_iter().map(|r| r.user_id).collect())
    }
}
