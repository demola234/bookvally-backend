use async_trait::async_trait;
use uuid::Uuid;

use crate::domain::{FriendProfile, Friendship, FriendshipStatus, Invite, InviteChannel, Notification};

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

    async fn respond_to_friend_request(
        &self,
        friendship_id: Uuid,
        status: FriendshipStatus,
    ) -> anyhow::Result<Friendship>;

    async fn list_friends(&self, user_id: Uuid) -> anyhow::Result<Vec<FriendProfile>>;

    async fn list_pending_requests(&self, user_id: Uuid) -> anyhow::Result<Vec<FriendProfile>>;

    async fn remove_friend(&self, friendship_id: Uuid) -> anyhow::Result<()>;

    // Invites
    async fn create_invite(
        &self,
        inviter_id: Uuid,
        channel: InviteChannel,
        invited_email: Option<String>,
    ) -> anyhow::Result<Invite>;

    async fn get_invite_by_code(&self, code: &str) -> anyhow::Result<Option<Invite>>;

    async fn accept_invite(&self, code: &str, accepted_by: Uuid) -> anyhow::Result<Invite>;

    async fn list_invites(&self, inviter_id: Uuid) -> anyhow::Result<Vec<Invite>>;

    // Notifications
    async fn list_notifications(
        &self,
        user_id: Uuid,
        unread_only: bool,
    ) -> anyhow::Result<Vec<Notification>>;

    async fn mark_notification_read(&self, notification_id: Uuid, user_id: Uuid) -> anyhow::Result<()>;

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
    async fn send(&self, user_id: Uuid, title: &str, body: &str) -> anyhow::Result<()>;
}
