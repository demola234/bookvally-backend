use std::sync::Arc;

use chrono::Utc;
use rust_decimal::Decimal;
use tracing::info;
use uuid::Uuid;

use crate::adapters::repository::PgStreakRepository;
use crate::application::record_daily_activity::RecordDailyActivity;

pub struct StreaksEventConsumer {
    pub repository: Arc<PgStreakRepository>,
    pub goal_minutes: Decimal,
}

impl StreaksEventConsumer {
    /// Called for every `reading_session.logged` event.
    /// Records the session as daily activity, advancing the streak if the goal is newly met.
    pub async fn handle_reading_session_logged(
        &self,
        user_id: Uuid,
        minutes: f64,
        pages: i32,
    ) -> anyhow::Result<()> {
        let date = Utc::now().date_naive();
        let minutes_decimal = Decimal::try_from(minutes).unwrap_or(Decimal::ZERO);
        // XP tracked by gamification; pass 0 so streaks stays independent.
        RecordDailyActivity::new(self.repository.clone(), self.goal_minutes)
            .execute(user_id, date, minutes_decimal, pages, 0)
            .await?;

        info!(user_id = %user_id, minutes, "recorded daily activity for streak");
        Ok(())
    }
}
