use kernel::AppError;

use crate::application::ports::DiscoverRepository;
use crate::domain::TrendingEntry;

pub struct GetTrending<R> {
    pub repository: R,
}

impl<R: DiscoverRepository> GetTrending<R> {
    pub async fn execute(&self) -> Result<Vec<TrendingEntry>, AppError> {
        self.repository
            .trending_books(24, 20)
            .await
            .map_err(AppError::internal)
    }
}
