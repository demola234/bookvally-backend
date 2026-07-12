use kernel::AppError;
use uuid::Uuid;


use crate::application::ports::{PushGateway, SocialRepository};
use crate::domain::Notification;

pub struct SendNotification<R, P> {
    pub repository: R,
    pub push: P,
}

/// Title/body shown in the push banner for each notification kind.
/// Falls back to a generic message for kinds not listed here.
fn push_copy(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "friend_request" => ("New friend request", "Someone wants to connect with you"),
        "friend_accepted" => ("Friend request accepted", "You have a new friend"),
        "friend_finished_book" => ("Friend activity", "A friend just finished a book"),
        "invite_accepted" => ("Invite accepted", "Your invite was accepted"),
        _ => ("New notification", "You have a new notification"),
    }
}

impl<R: SocialRepository, P: PushGateway> SendNotification<R, P> {
    pub async fn execute(
        &self,
        user_id: Uuid,
        kind: String,
        actor_id: Option<Uuid>,
        book_id: Option<Uuid>,
        payload: Option<serde_json::Value>,
    ) -> Result<Notification, AppError> {
        let notification = self
            .repository
            .create_notification(user_id, &kind, actor_id, book_id, payload)
            .await
            .map_err(AppError::internal)?;

        let (title, body) = push_copy(&kind);
        if let Err(e) = self.push.send(user_id, title, body).await {
            tracing::warn!(user_id = %user_id, error = %e, "failed to send push for notification");
        }

        Ok(notification)
    }
}
