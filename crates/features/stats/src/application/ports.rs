use async_trait::async_trait;
use chrono::NaiveDate;
use rust_decimal::Decimal;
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

    /// Upsert a reading session into the weekly and monthly summary read models.
    async fn record_reading_session(
        &self,
        user_id: Uuid,
        week_start: NaiveDate,
        year: i16,
        month: i16,
        minutes: Decimal,
        pages: i32,
    ) -> anyhow::Result<()>;
}
