use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::domain::{FriendProfile, Invite, Notification};

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AddFriendRequest {
    pub addressee_id: Uuid,
    pub context: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RespondFriendRequest {
    /// "accepted", "declined" or "blocked"
    pub status: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateInviteRequest {
    pub channel: String,
    pub invited_email: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct NotificationsQuery {
    pub unread_only: Option<bool>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FriendResponse {
    pub user_id: Uuid,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub friendship_id: Uuid,
    pub status: String,
    pub created_at: DateTime<Utc>,
}

impl From<FriendProfile> for FriendResponse {
    fn from(f: FriendProfile) -> Self {
        Self {
            user_id: f.user_id,
            display_name: f.display_name,
            avatar_url: f.avatar_url,
            friendship_id: f.friendship_id,
            status: f.status.as_str().to_string(),
            created_at: f.created_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct InviteResponse {
    pub id: Uuid,
    /// Who created the invite.
    pub inviter_id: Uuid,
    pub code: String,
    pub channel: String,
    pub invited_email: Option<String>,
    pub accepted_by: Option<Uuid>,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub accepted_at: Option<DateTime<Utc>>,
}

impl From<Invite> for InviteResponse {
    fn from(i: Invite) -> Self {
        Self {
            id: i.id,
            inviter_id: i.inviter_id,
            code: i.code,
            channel: i.channel.as_str().to_string(),
            invited_email: i.invited_email,
            accepted_by: i.accepted_by,
            status: i.status,
            created_at: i.created_at,
            accepted_at: i.accepted_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NotificationResponse {
    pub id: Uuid,
    pub kind: String,
    pub actor_id: Option<Uuid>,
    pub book_id: Option<Uuid>,
    /// Polymorphic extra data — shape varies by notification kind.
    /// Intentionally untyped; use `kind` to determine the expected structure.
    #[schema(value_type = Object, additional_properties = true, nullable = true)]
    pub payload: Option<serde_json::Value>,
    pub read_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl From<Notification> for NotificationResponse {
    fn from(n: Notification) -> Self {
        Self {
            id: n.id,
            kind: n.kind,
            actor_id: n.actor_id,
            book_id: n.book_id,
            payload: n.payload,
            read_at: n.read_at,
            created_at: n.created_at,
        }
    }
}

/// A user found by handle: enough to show them and send a friend request.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserCardResponse {
    pub user_id: Uuid,
    pub handle: String,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    /// `self`, `none`, `outgoing` (you sent a pending request), `incoming`
    /// (they sent you one) or `friends`.
    pub relationship: String,
    /// Set for `outgoing`, `incoming` and `friends`: use it to respond to or
    /// remove the friendship.
    pub friendship_id: Option<Uuid>,
}

impl From<crate::domain::UserCard> for UserCardResponse {
    fn from(c: crate::domain::UserCard) -> Self {
        Self {
            user_id: c.user_id,
            handle: c.handle,
            display_name: c.display_name,
            avatar_url: c.avatar_url,
            relationship: c.relationship.as_str().to_string(),
            friendship_id: c.friendship_id,
        }
    }
}

/// The accepted invite, plus the friendship it created with the inviter
/// (`null` if either user has blocked the other).
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AcceptInviteResponse {
    #[serde(flatten)]
    pub invite: InviteResponse,
    pub friendship_id: Option<Uuid>,
}
