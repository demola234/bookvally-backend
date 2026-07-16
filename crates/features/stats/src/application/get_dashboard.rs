use kernel::AppError;
use uuid::Uuid;

use crate::application::ports::StatsRepository;
use crate::domain::Dashboard;

pub struct GetDashboard<R> {
    pub repository: R,
}

impl<R: StatsRepository> GetDashboard<R> {
    pub async fn execute(&self, user_id: Uuid) -> Result<Dashboard, AppError> {
        self.repository
            .get_dashboard(user_id)
            .await
            .map_err(AppError::internal)
    }
}
