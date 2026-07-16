use std::sync::Arc;

use chrono::NaiveDate;
use tracing::{info, warn};

use crate::application::ports::StreakRepository;

pub struct RollOverStreaks<R> {
    pub repository: Arc<R>,
}

impl<R: StreakRepository> RollOverStreaks<R> {
    /// Process all users who missed yesterday.
    /// For each: consume a freeze if available, otherwise break the streak.
    /// Returns the number of users processed.
    pub async fn execute(&self, yesterday: NaiveDate) -> anyhow::Result<u64> {
        let user_ids = self.repository.find_streaks_needing_rollover(yesterday).await?;
        let total = user_ids.len() as u64;

        for user_id in user_ids {
            if let Err(e) = self.process_one(user_id, yesterday).await {
                warn!(user_id = %user_id, "rollover failed: {e:#}");
            }
        }

        info!(processed = total, date = %yesterday, "streak rollover complete");
        Ok(total)
    }

    async fn process_one(
        &self,
        user_id: uuid::Uuid,
        yesterday: NaiveDate,
    ) -> anyhow::Result<()> {
        let freezes = self.repository.count_available_freezes(user_id).await?;

        let mut streak = self.repository.get_or_create(user_id).await?;

        if freezes > 0 {
            self.repository.consume_one_freeze(user_id, yesterday).await?;
            streak.consume_freeze(yesterday)?;
        } else {
            streak.break_streak();
        }

        self.repository.save_streak(&streak).await?;
        Ok(())
    }
}
