use serde::{Deserialize, Serialize};
use chrono::{DateTime, Utc};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeagueStanding {
    pub membership_id: Uuid,
    pub cohort_id: Uuid,
    pub league_name: String,
    pub league_level: i16,
    pub xp: i32,
    pub rank: Option<i16>,
    pub result: Option<String>,
    pub joined_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeaderboardEntry {
    pub user_id: Uuid,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub xp: i32,
    pub rank: Option<i16>,
}
