use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The caller's relationship to another user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Relationship {
    /// The caller looked up themselves.
    #[serde(rename = "self")]
    SelfUser,
    None,
    /// The caller sent a request that is still pending.
    Outgoing,
    /// The other user sent the caller a pending request.
    Incoming,
    Friends,
}

impl Relationship {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SelfUser => "self",
            Self::None => "none",
            Self::Outgoing => "outgoing",
            Self::Incoming => "incoming",
            Self::Friends => "friends",
        }
    }
}

/// The minimum needed to show a user and befriend them. Unlike the profile,
/// it's returned whatever the profile's visibility.
#[derive(Debug, Clone)]
pub struct UserCard {
    pub user_id: Uuid,
    pub handle: String,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub relationship: Relationship,
    /// Set for `outgoing`, `incoming` and `friends`.
    pub friendship_id: Option<Uuid>,
}
