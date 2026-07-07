use chrono::{Datelike, NaiveDate, Utc};
use rust_decimal::Decimal;
use tracing::{info, warn};
use uuid::Uuid;

use cache::cache::del;
use cache::ConnectionManager;

use crate::adapters::repository::PgStatsRepository;
use crate::application::ports::StatsRepository;

pub struct StatsEventConsumer {
    pub repository: PgStatsRepository,
    pub redis: ConnectionManager,
}

impl StatsEventConsumer {
    /// Called for every `reading_session.logged` event.
    /// Upserts minutes and pages into the weekly and monthly read models,
    /// then invalidates the user's cached dashboard.
    pub async fn handle_reading_session_logged(
        &self,
        user_id: Uuid,
        minutes: f64,
        pages: i32,
    ) -> anyhow::Result<()> {
        let now = Utc::now().date_naive();
        let week_start = iso_week_start(now);
        let year = now.year() as i16;
        let month = now.month() as i16;
        let minutes_decimal = Decimal::try_from(minutes).unwrap_or(Decimal::ZERO);

        self.repository
            .record_reading_session(user_id, week_start, year, month, minutes_decimal, pages)
            .await?;

        // Invalidate cached dashboard so the next read reflects the new session.
        let key = format!("stats:dashboard:{user_id}");
        if let Err(e) = del(&mut self.redis.clone(), &key).await {
            warn!(user_id = %user_id, "failed to invalidate stats cache: {e:#}");
        }

        info!(user_id = %user_id, minutes, pages, "stats read models updated");
        Ok(())
    }
}

/// Monday of the ISO week containing `date`.
fn iso_week_start(date: NaiveDate) -> NaiveDate {
    let days_from_monday = date.weekday().num_days_from_monday();
    date - chrono::Duration::days(days_from_monday as i64)
}
