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

        // A blocked pair and a missing user look the same, so a request
        // can't reveal that someone has blocked the sender.
        let not_found = || AppError::not_found("user");
        if !self
            .repository
            .is_active_user(addressee_id)
            .await
            .map_err(AppError::internal)?
        {
            return Err(not_found());
        }

        let existing = self
            .repository
            .get_friendship_between(requester_id, addressee_id)
            .await
            .map_err(AppError::internal)?;

        match existing {
            None => self
                .repository
                .send_friend_request(requester_id, addressee_id, context)
                .await
                .map_err(AppError::internal),
            Some(f) => match f.status {
                FriendshipStatus::Pending | FriendshipStatus::Accepted => {
                    Err(AppError::UnprocessableEntity(
                        "friend request already exists or already friends".into(),
                    ))
                }
                FriendshipStatus::Blocked => Err(not_found()),
                // A declined request can be sent again, by either person;
                // the pair keeps a single row.
                FriendshipStatus::Declined => self
                    .repository
                    .reopen_friend_request(f.id, requester_id, addressee_id, context)
                    .await
                    .map_err(AppError::internal),
            },
        }
    }
}
