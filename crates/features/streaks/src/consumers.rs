use std::sync::Arc;

use chrono::{DateTime, Utc};
use persistence::{process_once, user_local_date, PgPool};
use rust_decimal::Decimal;
use tracing::info;
use uuid::Uuid;

use crate::adapters::repository::PgStreakRepository;
use crate::application::record_daily_activity::RecordDailyActivity;

/// Name recorded in `processed_events`; must stay stable across releases.
pub const CONSUMER_NAME: &str = "streaks";

pub struct StreaksEventConsumer {
    pub pool: PgPool,
    /// Goal for users without their own `daily_goal_minutes` setting.
    pub goal_minutes: Decimal,
}

impl StreaksEventConsumer {
    /// Records a session (credited to `read_at`'s day in the user's timezone),
    /// once per event; returns `false` for a duplicate.
    pub async fn handle_reading_session_logged(
        &self,
        event_id: Uuid,
        user_id: Uuid,
        read_at: DateTime<Utc>,
        minutes: f64,
        pages: i32,
    ) -> anyhow::Result<bool> {
        let minutes_decimal = Decimal::try_from(minutes).unwrap_or(Decimal::ZERO);
        let goal = self.goal_minutes;

        let applied = process_once(&self.pool, CONSUMER_NAME, event_id, |db| async move {
            let date = user_local_date(&db, user_id, read_at).await?;
            let repo = Arc::new(PgStreakRepository::with_db(db));
            // XP tracked by gamification; pass 0 so streaks stays independent.
            RecordDailyActivity::new(repo, goal)
                .execute(user_id, date, minutes_decimal, pages, 0)
                .await
        })
        .await?;

        if applied {
            info!(user_id = %user_id, minutes, "recorded daily activity for streak");
        }
        Ok(applied)
    }
}
