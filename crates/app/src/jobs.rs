use std::sync::Arc;
use std::time::Duration;

use feat_streaks::jobs::spawn_streak_rollover;

use crate::container::Container;

/// Book import workers per API instance.
const IMPORT_WORKERS: usize = 2;

/// Spawn periodic background jobs.
pub fn spawn_jobs(container: Arc<Container>) {
    // Imports and narration need file storage.
    if let Some(storage) = &container.storage {
        feat_catalog::jobs::spawn_import_workers(
            container.db.clone(),
            storage.clone(),
            IMPORT_WORKERS,
        );
        if !container.synthesizers.is_empty() {
            feat_tts::jobs::spawn_synthesis_workers(
                container.db.clone(),
                storage.clone(),
                container.synthesizers.clone(),
                container.config.tts.workers,
            );
        }
    }

    feat_gamification::jobs::spawn_league_close(container.db.clone(), Duration::from_secs(5 * 60));

    feat_notifications::jobs::spawn_reminders(container.db.clone(), Duration::from_secs(60));
    feat_notifications::jobs::spawn_retention(container.db.clone(), Duration::from_secs(60 * 60));

    spawn_streak_rollover(
        container.db.clone(),
        Duration::from_secs(container.config.streaks.rollover_interval_secs.max(60)),
    );
}
