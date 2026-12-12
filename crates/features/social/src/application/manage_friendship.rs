use chrono::Utc;
use kernel::{AppError, EventEnvelope};
use messaging::{Outbox, SOCIAL_EVENT};
use uuid::Uuid;

use crate::application::ports::SocialRepository;
use crate::domain::{Friendship, FriendshipStatus};
use crate::events::{FriendAccepted, FRIEND_ACCEPTED};

/// Accept, decline or block a friend request. Only the person the request
/// was sent to can answer it, and only once.
pub struct RespondToFriendRequest<R> {
    pub repository: R,
    /// Shares the repository's transaction.
    pub outbox: Outbox,
}

impl<R: SocialRepository> RespondToFriendRequest<R> {
    pub async fn execute(
        &self,
        caller: Uuid,
        friendship_id: Uuid,
        status: FriendshipStatus,
    ) -> Result<Friendship, AppError> {
        // Someone else's friendship looks the same as a missing one.
        let existing = self
            .repository
            .get_friendship(friendship_id)
            .await
            .map_err(AppError::internal)?
            .filter(|f| f.requester_id == caller || f.addressee_id == caller)
            .ok_or_else(|| AppError::not_found("friend request"))?;

        if existing.requester_id == caller {
            return Err(AppError::UnprocessableEntity(
                "only the person who received the request can respond to it".into(),
            ));
        }
        if status == FriendshipStatus::Pending {
            return Err(AppError::UnprocessableEntity(
                "status must be accepted, declined or blocked".into(),
            ));
        }
        let not_pending =
            || AppError::UnprocessableEntity("this request has already been answered".into());
        if existing.status != FriendshipStatus::Pending {
            return Err(not_pending());
        }

        // Conditional update: a concurrent response can't also succeed.
        let friendship = self
            .repository
            .respond_to_friend_request(friendship_id, caller, status)
            .await
            .map_err(AppError::internal)?
            .ok_or_else(not_pending)?;

        if friendship.status == FriendshipStatus::Accepted {
            let event = EventEnvelope::new(
                FRIEND_ACCEPTED,
                FriendAccepted {
                    requester_id: friendship.requester_id,
                    addressee_id: friendship.addressee_id,
                    friendship_id: friendship.id,
                    accepted_at: Utc::now(),
                    via_invite: false,
                },
            );
            self.outbox
                .enqueue(SOCIAL_EVENT, &friendship.requester_id.to_string(), &event)
                .await
                .map_err(AppError::internal)?;
        }

        Ok(friendship)
    }
}

/// Unfriend, or withdraw/dismiss a request. Either participant may do it.
pub struct RemoveFriend<R> {
    pub repository: R,
}

impl<R: SocialRepository> RemoveFriend<R> {
    pub async fn execute(&self, caller: Uuid, friendship_id: Uuid) -> Result<(), AppError> {
        let removed = self
            .repository
            .remove_friend(friendship_id, caller)
            .await
            .map_err(AppError::internal)?;
        if removed {
            Ok(())
        } else {
            Err(AppError::not_found("friendship"))
        }
    }
}
