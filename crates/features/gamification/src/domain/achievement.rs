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

/// One catalog achievement with the user's progress (0 if not started).
#[derive(Debug, Clone)]
pub struct UserAchievement {
    pub achievement_id: Uuid,
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub category: String,
    pub tier: i16,
    /// Progress needed to unlock.
    pub threshold: i32,
    pub progress: i32,
    pub unlocked_at: Option<DateTime<Utc>>,
    pub is_pinned: bool,
}

/// An achievement unlocked by a progress refresh.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct UnlockedAchievement {
    pub code: String,
    pub name: String,
}
