use kernel::AppError;
use uuid::Uuid;

use crate::application::ports::StatsRepository;
use crate::domain::BookPaceProjection;

pub struct ProjectAnalytics<R> {
    pub repository: R,
}

impl<R: StatsRepository> ProjectAnalytics<R> {
    pub async fn book_pace(
        &self,
        user_id: Uuid,
        library_item_id: Uuid,
    ) -> Result<Option<BookPaceProjection>, AppError> {
        self.repository
            .get_book_pace(user_id, library_item_id)
            .await
            .map_err(AppError::internal)
    }
}
