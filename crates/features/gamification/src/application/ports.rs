use async_trait::async_trait;
use uuid::Uuid;

use crate::domain::{
    GameState, LeaderboardEntry, LeagueStanding, UnlockedAchievement, UserAchievement, XpEvent,
};

#[async_trait]
pub trait GamificationRepository: Send + Sync + 'static {
    // XP
    async fn award_xp(
        &self,
        user_id: Uuid,
        amount: i32,
        source: &str,
        ref_type: Option<&str>,
        ref_id: Option<Uuid>,
    ) -> anyhow::Result<XpEvent>;

    async fn get_game_state(&self, user_id: Uuid) -> anyhow::Result<Option<GameState>>;

    async fn upsert_game_state(&self, user_id: Uuid, xp_delta: i32) -> anyhow::Result<GameState>;

    // Achievements
    /// The whole catalog with the user's progress, unstarted ones at 0.
    async fn list_achievements(&self, user_id: Uuid) -> anyhow::Result<Vec<UserAchievement>>;

    /// Recomputes every achievement metric from source data, raises progress
    /// (never lowers it) and unlocks what crossed its threshold. Returns the
    /// achievements this call unlocked.
    async fn refresh_achievements(&self, user_id: Uuid)
        -> anyhow::Result<Vec<UnlockedAchievement>>;

    // League
    async fn get_current_standing(&self, user_id: Uuid) -> anyhow::Result<Option<LeagueStanding>>;

    async fn get_cohort_leaderboard(
        &self,
        cohort_id: Uuid,
    ) -> anyhow::Result<Vec<LeaderboardEntry>>;
}
