use chrono::{DateTime, Utc};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::domain::{GameState, LeaderboardEntry, LeagueStanding, UserAchievement};

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameStateResponse {
    pub user_id: Uuid,
    pub xp_total: i64,
    pub level: i32,
    pub gems: i32,
}

impl From<GameState> for GameStateResponse {
    fn from(g: GameState) -> Self {
        Self {
            user_id: g.user_id,
            xp_total: g.xp_total,
            level: g.level,
            gems: g.gems,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserAchievementResponse {
    pub achievement_id: Uuid,
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub category: String,
    pub tier: i16,
    /// Progress needed to unlock; show `progress / threshold`.
    pub threshold: i32,
    /// 0 for achievements not started.
    pub progress: i32,
    pub unlocked_at: Option<DateTime<Utc>>,
    pub is_pinned: bool,
}

impl From<UserAchievement> for UserAchievementResponse {
    fn from(a: UserAchievement) -> Self {
        Self {
            achievement_id: a.achievement_id,
            code: a.code,
            name: a.name,
            description: a.description,
            icon: a.icon,
            category: a.category,
            tier: a.tier,
            threshold: a.threshold,
            progress: a.progress,
            unlocked_at: a.unlocked_at,
            is_pinned: a.is_pinned,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LeagueStandingResponse {
    pub membership_id: Uuid,
    pub cohort_id: Uuid,
    pub league_name: String,
    pub league_level: i16,
    pub xp: i32,
    pub rank: Option<i16>,
    pub result: Option<String>,
    pub joined_at: DateTime<Utc>,
}

impl From<LeagueStanding> for LeagueStandingResponse {
    fn from(l: LeagueStanding) -> Self {
        Self {
            membership_id: l.membership_id,
            cohort_id: l.cohort_id,
            league_name: l.league_name,
            league_level: l.league_level,
            xp: l.xp,
            rank: l.rank,
            result: l.result,
            joined_at: l.joined_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LeaderboardEntryResponse {
    pub user_id: Uuid,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub xp: i32,
    pub rank: Option<i16>,
}

impl From<LeaderboardEntry> for LeaderboardEntryResponse {
    fn from(e: LeaderboardEntry) -> Self {
        Self {
            user_id: e.user_id,
            display_name: e.display_name,
            avatar_url: e.avatar_url,
            xp: e.xp,
            rank: e.rank,
        }
    }
}
