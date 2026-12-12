use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const ACHIEVEMENT_UNLOCKED: &str = "achievement.unlocked";

/// Published to `gamification.event` when a user's progress first reaches an
/// achievement's threshold.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AchievementUnlocked {
    pub user_id: Uuid,
    pub achievement_code: String,
    pub achievement_name: String,
}

pub const LEAGUE_WEEK_CLOSED: &str = "league.week_closed";

/// Published to `gamification.event` for each member promoted or demoted when
/// a league week closes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeagueWeekClosed {
    pub user_id: Uuid,
    pub result: String,
    pub rank: i16,
    pub league_name: String,
    pub next_league_name: String,
}
