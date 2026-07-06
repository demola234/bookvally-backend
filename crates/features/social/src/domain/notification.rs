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
