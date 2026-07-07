use std::sync::Arc;

use chrono::{Duration, Utc};
use tracing::error;

use crate::adapters::repository::PgStreakRepository;
use crate::application::roll_over_streaks::RollOverStreaks;

/// Spawns the daily streak rollover task.
/// Runs once immediately at startup (catches up if the worker was down at midnight),
/// then repeats every 24 hours.
pub fn spawn_streak_rollover(repo: Arc<PgStreakRepository>) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(24 * 60 * 60));
        loop {
            interval.tick().await;
            let yesterday = (Utc::now() - Duration::days(1)).date_naive();
            let job = RollOverStreaks { repository: repo.clone() };
            if let Err(e) = job.execute(yesterday).await
            {
                error!("streak rollover error: {e:#}");
            }
        }
    });
}
