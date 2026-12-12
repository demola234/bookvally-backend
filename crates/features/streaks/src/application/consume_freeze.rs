use std::sync::Arc;

use chrono::NaiveDate;
use uuid::Uuid;

use crate::application::ports::StreakRepository;

pub struct ConsumeFreeze<R> {
    repo: Arc<R>,
}

impl<R: StreakRepository> ConsumeFreeze<R> {
    pub fn new(repo: Arc<R>) -> Self {
        Self { repo }
    }

    /// Apply an equipped freeze for a missed day.
    /// Returns `Err` if no freeze is equipped or day already processed.
    pub async fn execute(&self, user_id: Uuid, missed_day: NaiveDate) -> anyhow::Result<()> {
        let mut streak = self.repo.get_or_create(user_id).await?;
        streak
            .consume_freeze(missed_day)
            .map_err(|e| anyhow::anyhow!(e))?;
        self.repo.save_streak(&streak).await?;
        self.repo.consume_one_freeze(user_id, missed_day).await?;
        Ok(())
    }
}
