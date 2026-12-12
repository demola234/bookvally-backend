use kernel::EventEnvelope;
use messaging::{Outbox, GAMIFICATION_EVENT};
use persistence::Db;
use tracing::info;
use uuid::Uuid;

use crate::adapters::repository::PgGamificationRepository;
use crate::application::ports::GamificationRepository;
use crate::domain::UnlockedAchievement;
use crate::events::{AchievementUnlocked, ACHIEVEMENT_UNLOCKED};

/// Brings the user's achievement progress up to date and records an
/// `achievement.unlocked` event per unlock, in the caller's transaction (so
/// the event exists iff the unlock does).
pub async fn refresh_achievements(
    db: &Db,
    user_id: Uuid,
) -> anyhow::Result<Vec<UnlockedAchievement>> {
    let unlocked = PgGamificationRepository::with_db(db.clone())
        .refresh_achievements(user_id)
        .await?;
    for a in &unlocked {
        let event = EventEnvelope::new(
            ACHIEVEMENT_UNLOCKED,
            AchievementUnlocked {
                user_id,
                achievement_code: a.code.clone(),
                achievement_name: a.name.clone(),
            },
        );
        Outbox::new(db.clone())
            .enqueue(GAMIFICATION_EVENT, &user_id.to_string(), &event)
            .await?;
        info!(%user_id, code = %a.code, "achievement unlocked");
    }
    Ok(unlocked)
}
