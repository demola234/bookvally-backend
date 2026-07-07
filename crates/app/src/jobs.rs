use std::sync::Arc;

use feat_streaks::adapters::repository::PgStreakRepository;
use feat_streaks::jobs::spawn_streak_rollover;

use crate::container::Container;

/// Spawn periodic background jobs.
pub fn spawn_jobs(container: Arc<Container>) {
    let repo = Arc::new(PgStreakRepository::new(container.db.clone()));
    spawn_streak_rollover(repo);
}
