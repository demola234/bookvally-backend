use kernel::AppError;
use uuid::Uuid;

const MAX_QUERY_CHARS: usize = 200;

use crate::application::ports::DiscoverRepository;
use crate::domain::BookSearchResult;

pub struct SearchBooks<R> {
    pub repository: R,
}

impl<R: DiscoverRepository> SearchBooks<R> {
    pub async fn execute(
        &self,
        viewer: Uuid,
        query: String,
        limit: Option<i64>,
        offset: Option<i64>,
    ) -> Result<Vec<BookSearchResult>, AppError> {
        let q = query.trim().to_string();
        if q.is_empty() {
            return Err(AppError::UnprocessableEntity(
                "search query must not be blank".into(),
            ));
        }
        if q.chars().count() > MAX_QUERY_CHARS {
            return Err(AppError::UnprocessableEntity(format!(
                "search query must be at most {MAX_QUERY_CHARS} characters"
            )));
        }

        let limit = limit.unwrap_or(20).clamp(1, 50);
        let offset = offset.unwrap_or(0).max(0);

        self.repository
            .search_books(viewer, &q, limit, offset)
            .await
            .map_err(AppError::internal)
    }
}
