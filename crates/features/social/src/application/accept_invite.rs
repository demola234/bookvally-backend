use chrono::Utc;
use kernel::{AppError, EventEnvelope};
use messaging::{Outbox, SOCIAL_EVENT};
use uuid::Uuid;

use crate::application::ports::SocialRepository;
use crate::domain::{Friendship, FriendshipStatus, Invite};
use crate::events::{FriendAccepted, FRIEND_ACCEPTED};

/// Accepts an invite code and makes the inviter and the caller friends.
/// The inviter asked by sharing the code and the caller agrees by accepting,
/// so the friendship is accepted straight away (a pending or declined request
/// between them becomes accepted). A block in either direction is respected:
/// the invite is still used, but no friendship is made.
pub struct AcceptInvite<R> {
    pub repository: R,
    /// Shares the repository's transaction.
    pub outbox: Outbox,
}

impl<R: SocialRepository> AcceptInvite<R> {
    pub async fn execute(
        &self,
        caller: Uuid,
        code: &str,
    ) -> Result<(Invite, Option<Friendship>), AppError> {
        let not_found = || AppError::not_found("invite not found or already used");

        let invite = self
            .repository
            .get_invite_by_code(code)
            .await
            .map_err(AppError::internal)?
            .filter(|i| i.status == "pending")
            .ok_or_else(not_found)?;
        if invite.inviter_id == caller {
            return Err(AppError::UnprocessableEntity(
                "you can't accept your own invite".into(),
            ));
        }

        // Conditional on still being pending, so a code can't be used twice.
        let invite = self
            .repository
            .accept_invite(code, caller)
            .await
            .map_err(AppError::internal)?
            .ok_or_else(not_found)?;

        let existing = self
            .repository
            .get_friendship_between(invite.inviter_id, caller)
            .await
            .map_err(AppError::internal)?;

        let (friendship, newly_friends) = match existing {
            Some(f) if f.status == FriendshipStatus::Blocked => return Ok((invite, None)),
            Some(f) if f.status == FriendshipStatus::Accepted => (f, false),
            Some(f) => (
                self.repository
                    .set_friendship_status(f.id, FriendshipStatus::Accepted)
                    .await
                    .map_err(AppError::internal)?,
                true,
            ),
            None => (
                self.repository
                    .create_accepted_friendship(invite.inviter_id, caller, Some("invite".into()))
                    .await
                    .map_err(AppError::internal)?,
                true,
            ),
        };

        if newly_friends {
            let event = EventEnvelope::new(
                FRIEND_ACCEPTED,
                FriendAccepted {
                    requester_id: invite.inviter_id,
                    addressee_id: caller,
                    friendship_id: friendship.id,
                    accepted_at: Utc::now(),
                    via_invite: true,
                },
            );
            self.outbox
                .enqueue(SOCIAL_EVENT, &invite.inviter_id.to_string(), &event)
                .await
                .map_err(AppError::internal)?;
        }

        Ok((invite, Some(friendship)))
    }
}
