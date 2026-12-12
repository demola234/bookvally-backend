use async_trait::async_trait;
use chrono::NaiveDate;
use uuid::Uuid;

use crate::domain::{DailyActivity, Streak};

#[async_trait]
pub trait StreakRepository: Send + Sync {
    async fn get_or_create(&self, user_id: Uuid) -> anyhow::Result<Streak>;
    /// Read-only lookup: never creates a row.
    async fn find(&self, user_id: Uuid) -> anyhow::Result<Option<Streak>>;
    async fn save_streak(&self, streak: &Streak) -> anyhow::Result<()>;
    async fn get_or_create_activity(
        &self,
        user_id: Uuid,
        date: NaiveDate,
    ) -> anyhow::Result<DailyActivity>;
    async fn save_activity(&self, activity: &DailyActivity) -> anyhow::Result<()>;
    async fn count_available_freezes(&self, user_id: Uuid) -> anyhow::Result<i64>;
    async fn consume_one_freeze(&self, user_id: Uuid, used_on: NaiveDate) -> anyhow::Result<()>;

    /// Users with an active streak that missed a full day in their timezone.
    async fn find_streaks_needing_rollover(&self) -> anyhow::Result<Vec<Uuid>>;

    /// Days since `since` on which the user met their reading goal.
    async fn met_days(&self, user_id: Uuid, since: NaiveDate) -> anyhow::Result<Vec<NaiveDate>>;

    /// Days since `since` covered by a used freeze.
    async fn frozen_days(&self, user_id: Uuid, since: NaiveDate) -> anyhow::Result<Vec<NaiveDate>>;

    /// Today's date in the user's timezone.
    async fn local_today(&self, user_id: Uuid) -> anyhow::Result<NaiveDate>;

    /// The user's own daily reading goal (minutes) from their settings, if set.
    async fn daily_goal_minutes(&self, user_id: Uuid) -> anyhow::Result<Option<i16>>;
}
