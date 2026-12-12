use async_trait::async_trait;
use uuid::Uuid;

use crate::domain::{
    FriendProfile, Friendship, FriendshipStatus, Invite, InviteChannel, Notification, PushMessage,
    UserCard,
};

#[async_trait]
pub trait SocialRepository: Send + Sync + 'static {
    // Friendships
    async fn send_friend_request(
        &self,
        requester_id: Uuid,
        addressee_id: Uuid,
        context: Option<String>,
    ) -> anyhow::Result<Friendship>;

    async fn get_friendship_between(
        &self,
        user_a: Uuid,
        user_b: Uuid,
    ) -> anyhow::Result<Option<Friendship>>;

    async fn get_friendship(&self, friendship_id: Uuid) -> anyhow::Result<Option<Friendship>>;

    /// An active user by exact handle (case-insensitive), with their
    /// relationship to `viewer`. `None` if there's no such user, the account
    /// isn't active, or either has blocked the other.
    async fn find_user_card(&self, viewer: Uuid, handle: &str) -> anyhow::Result<Option<UserCard>>;

    /// Answers a pending request addressed to `addressee_id`; `None` if there
    /// is none (conditional, so concurrent responses can't both win).
    async fn respond_to_friend_request(
        &self,
        friendship_id: Uuid,
        addressee_id: Uuid,
        status: FriendshipStatus,
    ) -> anyhow::Result<Option<Friendship>>;

    async fn list_friends(&self, user_id: Uuid) -> anyhow::Result<Vec<FriendProfile>>;

    async fn list_pending_requests(&self, user_id: Uuid) -> anyhow::Result<Vec<FriendProfile>>;

    /// Turns an existing (declined) friendship row into a new pending
    /// request from `requester_id` to `addressee_id`.
    async fn reopen_friend_request(
        &self,
        friendship_id: Uuid,
        requester_id: Uuid,
        addressee_id: Uuid,
        context: Option<String>,
    ) -> anyhow::Result<Friendship>;

    /// Whether the user exists and their account is active.
    async fn is_active_user(&self, user_id: Uuid) -> anyhow::Result<bool>;

    /// Inserts an already-accepted friendship (e.g. from an invite).
    async fn create_accepted_friendship(
        &self,
        requester_id: Uuid,
        addressee_id: Uuid,
        context: Option<String>,
    ) -> anyhow::Result<Friendship>;

    /// Sets a friendship's status regardless of its current one.
    async fn set_friendship_status(
        &self,
        friendship_id: Uuid,
        status: FriendshipStatus,
    ) -> anyhow::Result<Friendship>;

    /// Deletes the friendship if `user_id` is one of its two participants.
    /// Returns whether anything was deleted.
    async fn remove_friend(&self, friendship_id: Uuid, user_id: Uuid) -> anyhow::Result<bool>;

    // Invites
    async fn create_invite(
        &self,
        inviter_id: Uuid,
        channel: InviteChannel,
        invited_email: Option<String>,
    ) -> anyhow::Result<Invite>;

    async fn get_invite_by_code(&self, code: &str) -> anyhow::Result<Option<Invite>>;

    /// Marks a pending invite accepted; `None` if it doesn't exist or was used.
    async fn accept_invite(&self, code: &str, accepted_by: Uuid) -> anyhow::Result<Option<Invite>>;

    async fn list_invites(&self, inviter_id: Uuid) -> anyhow::Result<Vec<Invite>>;

    // Notifications
    async fn list_notifications(
        &self,
        user_id: Uuid,
        unread_only: bool,
    ) -> anyhow::Result<Vec<Notification>>;

    async fn mark_notification_read(
        &self,
        notification_id: Uuid,
        user_id: Uuid,
    ) -> anyhow::Result<()>;

    async fn mark_all_notifications_read(&self, user_id: Uuid) -> anyhow::Result<()>;

    async fn create_notification(
        &self,
        user_id: Uuid,
        kind: &str,
        actor_id: Option<Uuid>,
        book_id: Option<Uuid>,
        payload: Option<serde_json::Value>,
    ) -> anyhow::Result<Notification>;
}

#[async_trait]
pub trait PushGateway: Send + Sync + 'static {
    async fn send(&self, user_id: Uuid, message: &PushMessage) -> anyhow::Result<()>;
}
