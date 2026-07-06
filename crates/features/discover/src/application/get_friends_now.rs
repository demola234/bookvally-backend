use kernel::AppError;
use uuid::Uuid;

use crate::application::ports::DiscoverRepository;
use crate::domain::FriendReadingNow;

pub struct GetFriendsNow<R> {
    pub repository: R,
}

impl<R: DiscoverRepository> GetFriendsNow<R> {
    pub async fn execute(&self, user_id: Uuid) -> Result<Vec<FriendReadingNow>, AppError> {
        self.repository
            .friends_reading_now(user_id, 30)
            .await
            .map_err(AppError::internal)
    }
}
