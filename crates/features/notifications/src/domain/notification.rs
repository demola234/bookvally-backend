use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// A stored inbox entry. `kind` is the raw `notification_type` value.
#[derive(Debug, Clone, PartialEq)]
pub struct Notification {
    pub id: Uuid,
    pub user_id: Uuid,
    pub kind: String,
    /// The newest actor.
    pub actor_id: Option<Uuid>,
    /// Everyone who triggered it (several when grouped), newest first.
    pub actor_ids: Vec<Uuid>,
    pub book_id: Option<Uuid>,
    pub payload: Option<Value>,
    /// Set on notifications that merge with later ones of the same group.
    pub group_key: Option<String>,
    pub read_at: Option<DateTime<Utc>>,
    pub seen_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

/// A push sent to all of a user's devices. `data` reaches the app with the
/// banner (FCM data: string values only) so a tap can open the right screen.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PushMessage {
    pub title: String,
    pub body: String,
    pub data: BTreeMap<String, String>,
    /// A later push with the same key replaces this one on the device
    /// (shown banner and undelivered queue) instead of stacking.
    #[serde(default)]
    pub collapse_key: Option<String>,
}

/// `kind`, `notificationId` (when stored), `actorId`, `bookId`, plus the
/// payload's top-level fields (non-strings JSON-encoded). The fixed keys win
/// over payload keys.
pub fn push_data(
    kind: &str,
    notification_id: Option<Uuid>,
    actor_id: Option<Uuid>,
    book_id: Option<Uuid>,
    payload: Option<&Value>,
) -> BTreeMap<String, String> {
    let mut data = BTreeMap::new();
    if let Some(Value::Object(fields)) = payload {
        for (k, v) in fields {
            let v = match v {
                Value::String(s) => s.clone(),
                Value::Null => continue,
                other => other.to_string(),
            };
            data.insert(k.clone(), v);
        }
    }
    data.insert("kind".into(), kind.to_string());
    if let Some(id) = notification_id {
        data.insert("notificationId".into(), id.to_string());
    }
    if let Some(a) = actor_id {
        data.insert("actorId".into(), a.to_string());
    }
    if let Some(b) = book_id {
        data.insert("bookId".into(), b.to_string());
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn carries_ids_and_kind() {
        let id = Uuid::from_u128(1);
        let d = push_data(
            "friend_accepted",
            Some(id),
            Some(Uuid::from_u128(3)),
            None,
            None,
        );
        assert_eq!(d["kind"], "friend_accepted");
        assert_eq!(d["notificationId"], id.to_string());
        assert_eq!(d["actorId"], Uuid::from_u128(3).to_string());
        assert!(!d.contains_key("bookId"));
    }

    #[test]
    fn flattens_payload_as_strings_and_keeps_fixed_keys() {
        let payload = json!({
            "viaInvite": true, "rank": 3, "league": "Gold", "skip": null, "kind": "spoof"
        });
        let d = push_data("friend_accepted", None, None, None, Some(&payload));
        assert_eq!(d["viaInvite"], "true");
        assert_eq!(d["rank"], "3");
        assert_eq!(d["league"], "Gold");
        assert!(!d.contains_key("skip"));
        assert!(!d.contains_key("notificationId"));
        assert_eq!(d["kind"], "friend_accepted");
    }
}
