use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde_json::Value;
use uuid::Uuid;

pub struct Notification {
    pub id: Uuid,
    pub user_id: Uuid,
    pub kind: String,
    pub actor_id: Option<Uuid>,
    pub book_id: Option<Uuid>,
    pub payload: Option<Value>,
    pub read_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

/// A push sent to all of a user's devices. `data` reaches the app with the
/// banner (FCM data: string values only) so a tap can open the right screen.
#[derive(Debug, Clone, PartialEq)]
pub struct PushMessage {
    pub title: String,
    pub body: String,
    pub data: BTreeMap<String, String>,
}

impl PushMessage {
    /// A push for a stored notification, carrying the same fields the
    /// notifications list returns.
    pub fn for_notification(n: &Notification, title: impl Into<String>, body: String) -> Self {
        Self {
            title: title.into(),
            body,
            data: push_data(n),
        }
    }
}

/// `kind`, `notificationId`, `actorId`, `bookId`, plus the payload's top-level
/// fields (non-strings JSON-encoded). The fixed keys win over payload keys.
pub fn push_data(n: &Notification) -> BTreeMap<String, String> {
    let mut data = BTreeMap::new();
    if let Some(Value::Object(fields)) = &n.payload {
        for (k, v) in fields {
            let v = match v {
                Value::String(s) => s.clone(),
                Value::Null => continue,
                other => other.to_string(),
            };
            data.insert(k.clone(), v);
        }
    }
    data.insert("kind".into(), n.kind.clone());
    data.insert("notificationId".into(), n.id.to_string());
    if let Some(a) = n.actor_id {
        data.insert("actorId".into(), a.to_string());
    }
    if let Some(b) = n.book_id {
        data.insert("bookId".into(), b.to_string());
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn notification(payload: Option<Value>) -> Notification {
        Notification {
            id: Uuid::from_u128(1),
            user_id: Uuid::from_u128(2),
            kind: "friend_accepted".into(),
            actor_id: Some(Uuid::from_u128(3)),
            book_id: None,
            payload,
            read_at: None,
            created_at: Utc::now(),
        }
    }

    #[test]
    fn carries_ids_and_kind() {
        let d = push_data(&notification(None));
        assert_eq!(d["kind"], "friend_accepted");
        assert_eq!(d["notificationId"], Uuid::from_u128(1).to_string());
        assert_eq!(d["actorId"], Uuid::from_u128(3).to_string());
        assert!(!d.contains_key("bookId"));
    }

    #[test]
    fn flattens_payload_as_strings_and_keeps_fixed_keys() {
        let d = push_data(&notification(Some(json!({
            "viaInvite": true, "rank": 3, "league": "Gold", "skip": null, "kind": "spoof"
        }))));
        assert_eq!(d["viaInvite"], "true");
        assert_eq!(d["rank"], "3");
        assert_eq!(d["league"], "Gold");
        assert!(!d.contains_key("skip"));
        assert_eq!(d["kind"], "friend_accepted");
    }
}
