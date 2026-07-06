use chrono::{DateTime, Utc};
use uuid::Uuid;

pub struct XpEvent {
    pub id: Uuid,
    pub user_id: Uuid,
    pub amount: i32,
    pub source: String,
    pub ref_type: Option<String>,
    pub ref_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

pub struct GameState {
    pub user_id: Uuid,
    pub xp_total: i64,
    pub level: i32,
    pub gems: i32,
}
