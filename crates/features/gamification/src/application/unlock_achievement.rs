use kernel::AppError;
use uuid::Uuid;

use crate::application::ports::GamificationRepository;
use crate::domain::UserAchievement;

pub struct UnlockAchievement<R> {
    pub repository: R,
}

impl<R: GamificationRepository> UnlockAchievement<R> {
    /// Increment progress for `achievement_code` by `delta`.
    /// The repository upserts and marks `unlocked_at` when progress >= threshold.
    pub async fn execute(
        &self,
        user_id: Uuid,
        achievement_code: String,
        delta: i32,
    ) -> Result<UserAchievement, AppError> {
        self.repository
            .increment_achievement_progress(user_id, &achievement_code, delta)
            .await
            .map_err(AppError::internal)
    }
}
