use chrono::{DateTime, Utc};
use uuid::Uuid;

pub struct Achievement {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub category: String,
    pub tier: i16,
    pub threshold: Option<i32>,
}

pub struct UserAchievement {
    pub id: Uuid,
    pub user_id: Uuid,
    pub achievement_id: Uuid,
    pub progress: i32,
    pub unlocked_at: Option<DateTime<Utc>>,
    pub is_pinned: bool,
    // Joined fields
    pub code: Option<String>,
    pub name: Option<String>,
    pub icon: Option<String>,
    pub category: Option<String>,
}
