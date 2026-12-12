use chrono::{DateTime, Datelike, NaiveDate, Utc};
use rust_decimal::Decimal;
use tracing::{info, warn};
use uuid::Uuid;

use cache::cache::del;
use cache::ConnectionManager;

use persistence::{process_once, user_local_date, PgPool};

use crate::adapters::repository::PgStatsRepository;
use crate::application::ports::StatsRepository;

/// Name recorded in `processed_events`; must stay stable across releases.
pub const CONSUMER_NAME: &str = "stats";

pub struct StatsEventConsumer {
    pub pool: PgPool,
    pub redis: ConnectionManager,
}

impl StatsEventConsumer {
    /// Adds a session to the weekly and monthly read models, once per event;
    /// returns `false` for a duplicate.
    pub async fn handle_reading_session_logged(
        &self,
        event_id: Uuid,
        user_id: Uuid,
        read_at: DateTime<Utc>,
        minutes: f64,
        pages: i32,
    ) -> anyhow::Result<bool> {
        let minutes_decimal = Decimal::try_from(minutes).unwrap_or(Decimal::ZERO);

        let applied = process_once(&self.pool, CONSUMER_NAME, event_id, |db| async move {
            // Bucket by the local day the reading happened.
            let day = user_local_date(&db, user_id, read_at).await?;
            let week_start = iso_week_start(day);
            let (year, month) = (day.year() as i16, day.month() as i16);
            PgStatsRepository::with_db(db)
                .record_reading_session(user_id, week_start, year, month, minutes_decimal, pages)
                .await
        })
        .await?;
        if !applied {
            return Ok(false);
        }

        // Invalidate cached dashboard so the next read reflects the new session.
        let key = format!("stats:dashboard:{user_id}");
        if let Err(e) = del(&mut self.redis.clone(), &key).await {
            warn!(user_id = %user_id, "failed to invalidate stats cache: {e:#}");
        }

        info!(user_id = %user_id, minutes, pages, "stats read models updated");
        Ok(true)
    }
}

/// Monday of the ISO week containing `date`.
fn iso_week_start(date: NaiveDate) -> NaiveDate {
    let days_from_monday = date.weekday().num_days_from_monday();
    date - chrono::Duration::days(days_from_monday as i64)
}
