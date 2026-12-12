use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const FRIEND_REQUESTED: &str = "friend.requested";
pub const FRIEND_ACCEPTED: &str = "friend.accepted";

/// Published to `social.event` when someone sends a friend request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FriendRequested {
    pub friendship_id: Uuid,
    pub requester_id: Uuid,
    pub addressee_id: Uuid,
}

/// Published to `social.event` when a friend request is accepted.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FriendAccepted {
    pub requester_id: Uuid,
    pub addressee_id: Uuid,
    pub friendship_id: Uuid,
    pub accepted_at: DateTime<Utc>,
    /// The addressee accepted the requester's invite rather than a request.
    #[serde(default)]
    pub via_invite: bool,
}
