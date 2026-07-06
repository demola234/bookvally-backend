use kernel::AppError;
use uuid::Uuid;

use crate::application::ports::SocialRepository;
use crate::domain::Notification;

pub struct SendNotification<R> {
    pub repository: R,
}

impl<R: SocialRepository> SendNotification<R> {
    pub async fn execute(
        &self,
        user_id: Uuid,
        kind: String,
        actor_id: Option<Uuid>,
        book_id: Option<Uuid>,
        payload: Option<serde_json::Value>,
    ) -> Result<Notification, AppError> {
        self.repository
            .create_notification(user_id, &kind, actor_id, book_id, payload)
            .await
            .map_err(AppError::internal)
    }
}
