use persistence::{process_once, Db, PgPool};
use tracing::info;
use uuid::Uuid;

use crate::adapters::repository::PgGamificationRepository;
use crate::application::award_xp::AwardXp;
use crate::application::refresh_achievements::refresh_achievements;
use crate::domain::league_rules::league_week_start;
use crate::domain::session_rewards::{session_rewards, SessionRewards};

/// Name recorded in `processed_events`; must stay stable across releases.
pub const CONSUMER_NAME: &str = "gamification";

pub struct GamificationEventConsumer {
    pub pool: PgPool,
}

impl GamificationEventConsumer {
    /// Awards XP and achievement progress for a session, once per event;
    /// returns `false` for a duplicate.
    pub async fn handle_reading_session_logged(
        &self,
        event_id: Uuid,
        user_id: Uuid,
        library_item_id: Uuid,
        minutes: f64,
        pages_read: i32,
        session_mode: String,
    ) -> anyhow::Result<bool> {
        let rewards = session_rewards(minutes, pages_read, &session_mode);
        process_once(&self.pool, CONSUMER_NAME, event_id, |db| async move {
            Self::apply(db, user_id, library_item_id, rewards).await
        })
        .await
    }

    async fn apply(
        db: Db,
        user_id: Uuid,
        library_item_id: Uuid,
        rewards: SessionRewards,
    ) -> anyhow::Result<()> {
        let repository = PgGamificationRepository::with_db(db.clone());
        if rewards.xp > 0 {
            let (xp_event, state) = AwardXp {
                repository: repository.clone(),
            }
            .execute(
                user_id,
                rewards.xp,
                "reading_minutes".to_string(),
                Some("library_item".to_string()),
                Some(library_item_id),
            )
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;

            info!(
                user_id = %user_id,
                xp_awarded = xp_event.amount,
                total_xp = state.xp_total,
                "awarded XP for reading session"
            );

            // Same transaction as the XP: weekly league XP can't drift from it.
            repository
                .record_league_xp(user_id, rewards.xp, league_week_start(chrono::Utc::now()))
                .await?;
        }

        refresh_achievements(&db, user_id).await?;
        Ok(())
    }

    /// Events that change an achievement metric (a finished book, a new
    /// friend): refresh the user's progress, once per event.
    pub async fn refresh_for(&self, event_id: Uuid, user_ids: &[Uuid]) -> anyhow::Result<bool> {
        let user_ids = user_ids.to_vec();
        process_once(&self.pool, CONSUMER_NAME, event_id, |db| async move {
            for user_id in user_ids {
                refresh_achievements(&db, user_id).await?;
            }
            Ok(())
        })
        .await
    }
}
