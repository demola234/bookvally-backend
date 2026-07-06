use kernel::AppError;
use uuid::Uuid;

use crate::application::ports::GamificationRepository;
use crate::domain::{GameState, XpEvent};

pub struct AwardXp<R> {
    pub repository: R,
}

impl<R: GamificationRepository> AwardXp<R> {
    pub async fn execute(
        &self,
        user_id: Uuid,
        amount: i32,
        source: String,
        ref_type: Option<String>,
        ref_id: Option<Uuid>,
    ) -> Result<(XpEvent, GameState), AppError> {
        let event = self
            .repository
            .award_xp(
                user_id,
                amount,
                &source,
                ref_type.as_deref(),
                ref_id,
            )
            .await
            .map_err(AppError::internal)?;

        let state = self
            .repository
            .upsert_game_state(user_id, amount)
            .await
            .map_err(AppError::internal)?;

        Ok((event, state))
    }
}
