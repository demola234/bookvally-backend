use async_trait::async_trait;
use uuid::Uuid;

use crate::domain::{GameState, LeaderboardEntry, LeagueStanding, UserAchievement, XpEvent};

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
    async fn list_achievements(&self, user_id: Uuid) -> anyhow::Result<Vec<UserAchievement>>;

    async fn increment_achievement_progress(
        &self,
        user_id: Uuid,
        achievement_code: &str,
        delta: i32,
    ) -> anyhow::Result<UserAchievement>;

    // League
    async fn get_current_standing(
        &self,
        user_id: Uuid,
    ) -> anyhow::Result<Option<LeagueStanding>>;

    async fn get_cohort_leaderboard(
        &self,
        cohort_id: Uuid,
    ) -> anyhow::Result<Vec<LeaderboardEntry>>;
}
