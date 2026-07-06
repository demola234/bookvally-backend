use async_trait::async_trait;
use uuid::Uuid;

use crate::domain::{BookPaceProjection, Dashboard, MonthSummary, WeekSummary};

#[async_trait]
pub trait StatsRepository: Send + Sync + 'static {
    async fn get_dashboard(&self, user_id: Uuid) -> anyhow::Result<Dashboard>;

    async fn get_weekly_history(
        &self,
        user_id: Uuid,
        weeks: i64,
    ) -> anyhow::Result<Vec<WeekSummary>>;

    async fn get_monthly_history(
        &self,
        user_id: Uuid,
        months: i64,
    ) -> anyhow::Result<Vec<MonthSummary>>;

    async fn get_book_pace(
        &self,
        user_id: Uuid,
        library_item_id: Uuid,
    ) -> anyhow::Result<Option<BookPaceProjection>>;
}
