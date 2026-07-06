use kernel::AppError;
use uuid::Uuid;

use crate::application::ports::GamificationRepository;
use crate::domain::{LeaderboardEntry, LeagueStanding};

pub struct GetLeagueStanding<R> {
    pub repository: R,
}

impl<R: GamificationRepository> GetLeagueStanding<R> {
    pub async fn execute(&self, user_id: Uuid) -> Result<Option<LeagueStanding>, AppError> {
        self.repository
            .get_current_standing(user_id)
            .await
            .map_err(AppError::internal)
    }

    pub async fn leaderboard(
        &self,
        cohort_id: Uuid,
    ) -> Result<Vec<LeaderboardEntry>, AppError> {
        self.repository
            .get_cohort_leaderboard(cohort_id)
            .await
            .map_err(AppError::internal)
    }
}
