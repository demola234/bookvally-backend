use kernel::AppError;
use uuid::Uuid;

use crate::application::ports::SocialRepository;
use crate::domain::{Friendship, FriendshipStatus};

pub struct AddFriend<R> {
    pub repository: R,
}

impl<R: SocialRepository> AddFriend<R> {
    pub async fn execute(
        &self,
        requester_id: Uuid,
        addressee_id: Uuid,
        context: Option<String>,
    ) -> Result<Friendship, AppError> {
        if requester_id == addressee_id {
            return Err(AppError::UnprocessableEntity(
                "cannot send friend request to yourself".into(),
            ));
        }

        if let Some(existing) = self
            .repository
            .get_friendship_between(requester_id, addressee_id)
            .await
            .map_err(AppError::internal)?
        {
            match existing.status {
                FriendshipStatus::Pending | FriendshipStatus::Accepted => {
                    return Err(AppError::UnprocessableEntity(
                        "friend request already exists or already friends".into(),
                    ));
                }
                _ => {}
            }
        }

        self.repository
            .send_friend_request(requester_id, addressee_id, context)
            .await
            .map_err(AppError::internal)
    }
}
