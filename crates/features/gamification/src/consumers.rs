use tracing::{info, warn};
use uuid::Uuid;

use crate::adapters::repository::PgGamificationRepository;
use crate::application::award_xp::AwardXp;
use crate::application::ports::GamificationRepository;

pub struct GamificationEventConsumer {
    pub repository: PgGamificationRepository,
}

impl GamificationEventConsumer {
    /// Called for every `reading_session.logged` event.
    /// Awards XP at 1 XP/minute (minimum 5) using the `reading_minutes` source.
    pub async fn handle_reading_session_logged(
        &self,
        user_id: Uuid,
        library_item_id: Uuid,
        minutes: f64,
    ) -> anyhow::Result<()> {
        let xp = (minutes as i32).max(5);

        let (xp_event, state) = AwardXp {
            repository: self.repository.clone(),
        }
        .execute(
            user_id,
            xp,
            "reading_minutes".to_string(),
            Some("library_item".to_string()),
            Some(library_item_id),
        )
        .await?;

        info!(
            user_id = %user_id,
            xp_awarded = xp_event.amount,
            total_xp = state.xp_total,
            "awarded XP for reading session"
        );

        // Increment volume achievements. These are best-effort — if an achievement
        // code doesn't exist in the DB yet the error is logged and we move on.
        let pages_delta = (minutes as i32).max(1);
        if let Err(e) = self
            .repository
            .increment_achievement_progress(user_id, "volume_pages_read", pages_delta)
            .await
        {
            warn!("achievement progress update failed (volume_pages_read): {e:#}");
        }

        Ok(())
    }
}
