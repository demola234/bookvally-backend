use chrono::{DateTime, NaiveDate, Utc};
use uuid::Uuid;

pub struct StreakFreeze {
    pub id: Uuid,
    pub user_id: Uuid,
    pub status: String,
    pub source: String,
    pub acquired_at: DateTime<Utc>,
    pub used_on: Option<NaiveDate>,
}
