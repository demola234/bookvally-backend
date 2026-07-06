use chrono::{DateTime, Utc};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub enum InviteChannel {
    Link,
    Email,
    Qr,
    Contacts,
}

impl InviteChannel {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Link => "link",
            Self::Email => "email",
            Self::Qr => "qr",
            Self::Contacts => "contacts",
        }
    }
}

impl TryFrom<String> for InviteChannel {
    type Error = String;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        match s.as_str() {
            "link" => Ok(Self::Link),
            "email" => Ok(Self::Email),
            "qr" => Ok(Self::Qr),
            "contacts" => Ok(Self::Contacts),
            _ => Err(format!("unknown invite_channel: {s}")),
        }
    }
}

pub struct Invite {
    pub id: Uuid,
    pub inviter_id: Uuid,
    pub code: String,
    pub channel: InviteChannel,
    pub invited_email: Option<String>,
    pub accepted_by: Option<Uuid>,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub accepted_at: Option<DateTime<Utc>>,
}
