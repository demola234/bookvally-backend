use async_trait::async_trait;
use chrono::{DateTime, Utc};
use persistence::PgPool;
use uuid::Uuid;

use crate::application::ports::GamificationRepository;
use crate::domain::{GameState, LeaderboardEntry, LeagueStanding, UserAchievement, XpEvent};

#[derive(Clone)]
pub struct PgGamificationRepository {
    db: PgPool,
}

impl PgGamificationRepository {
    pub fn new(db: PgPool) -> Self {
        Self { db }
    }
}

// ── Row structs ───────────────────────────────────────────────────────────────

#[derive(sqlx::FromRow)]
struct XpEventRow {
    id: Uuid,
    user_id: Uuid,
    amount: i32,
    source: String,
    ref_type: Option<String>,
    ref_id: Option<Uuid>,
    created_at: DateTime<Utc>,
}

#[derive(sqlx::FromRow)]
struct GameStateRow {
    user_id: Uuid,
    xp_total: i64,
    level: i32,
    gems: i32,
}

#[derive(sqlx::FromRow)]
struct UserAchievementRow {
    id: Uuid,
    user_id: Uuid,
    achievement_id: Uuid,
    progress: Option<i32>,
    unlocked_at: Option<DateTime<Utc>>,
    is_pinned: bool,
    code: Option<String>,
    name: Option<String>,
    icon: Option<String>,
    category: Option<String>,
}

#[derive(sqlx::FromRow)]
struct LeagueStandingRow {
    membership_id: Uuid,
    cohort_id: Uuid,
    league_name: String,
    league_level: i16,
    xp: i32,
    rank: Option<i16>,
    result: Option<String>,
    joined_at: DateTime<Utc>,
}

#[derive(sqlx::FromRow)]
struct LeaderboardRow {
    user_id: Uuid,
    display_name: Option<String>,
    avatar_url: Option<String>,
    xp: i32,
    rank: Option<i16>,
}

// ── impl ──────────────────────────────────────────────────────────────────────

#[async_trait]
impl GamificationRepository for PgGamificationRepository {
    async fn award_xp(
        &self,
        user_id: Uuid,
        amount: i32,
        source: &str,
        ref_type: Option<&str>,
        ref_id: Option<Uuid>,
    ) -> anyhow::Result<XpEvent> {
        let row = sqlx::query_as!(
            XpEventRow,
            r#"
            INSERT INTO xp_events (user_id, amount, source, ref_type, ref_id)
            VALUES ($1, $2, $3::text::xp_source, $4, $5)
            RETURNING id, user_id, amount, source::text AS "source!", ref_type, ref_id, created_at
            "#,
            user_id,
            amount,
            source,
            ref_type,
            ref_id,
        )
        .fetch_one(&self.db)
        .await?;

        Ok(XpEvent {
            id: row.id,
            user_id: row.user_id,
            amount: row.amount,
            source: row.source,
            ref_type: row.ref_type,
            ref_id: row.ref_id,
            created_at: row.created_at,
        })
    }

    async fn get_game_state(&self, user_id: Uuid) -> anyhow::Result<Option<GameState>> {
        let row = sqlx::query_as!(
            GameStateRow,
            "SELECT user_id, xp_total, level, gems FROM user_game_state WHERE user_id = $1",
            user_id,
        )
        .fetch_optional(&self.db)
        .await?;

        Ok(row.map(|r| GameState {
            user_id: r.user_id,
            xp_total: r.xp_total,
            level: r.level,
            gems: r.gems,
        }))
    }

    async fn upsert_game_state(&self, user_id: Uuid, xp_delta: i32) -> anyhow::Result<GameState> {
        let row = sqlx::query_as!(
            GameStateRow,
            r#"
            INSERT INTO user_game_state (user_id, xp_total)
            VALUES ($1, $2)
            ON CONFLICT (user_id) DO UPDATE
                SET xp_total   = user_game_state.xp_total + $2,
                    updated_at = now()
            RETURNING user_id, xp_total, level, gems
            "#,
            user_id,
            xp_delta as i64,
        )
        .fetch_one(&self.db)
        .await?;

        Ok(GameState {
            user_id: row.user_id,
            xp_total: row.xp_total,
            level: row.level,
            gems: row.gems,
        })
    }

    async fn list_achievements(&self, user_id: Uuid) -> anyhow::Result<Vec<UserAchievement>> {
        let rows = sqlx::query_as!(
            UserAchievementRow,
            r#"
            SELECT
                ua.id, ua.user_id, ua.achievement_id, ua.progress,
                ua.unlocked_at, ua.is_pinned,
                a.code AS code, a.name AS name, a.icon AS icon,
                a.category::text AS category
            FROM user_achievements ua
            JOIN achievements a ON a.id = ua.achievement_id
            WHERE ua.user_id = $1
            ORDER BY ua.unlocked_at DESC NULLS LAST
            "#,
            user_id,
        )
        .fetch_all(&self.db)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| UserAchievement {
                id: r.id,
                user_id: r.user_id,
                achievement_id: r.achievement_id,
                progress: r.progress.unwrap_or(0),
                unlocked_at: r.unlocked_at,
                is_pinned: r.is_pinned,
                code: r.code,
                name: r.name,
                icon: r.icon,
                category: r.category,
            })
            .collect())
    }

    async fn increment_achievement_progress(
        &self,
        user_id: Uuid,
        achievement_code: &str,
        delta: i32,
    ) -> anyhow::Result<UserAchievement> {
        let row = sqlx::query_as!(
            UserAchievementRow,
            r#"
            WITH ach AS (
                SELECT id, code, name, icon, category::text AS category, threshold
                FROM achievements WHERE code = $2
            )
            INSERT INTO user_achievements (user_id, achievement_id, progress)
            SELECT $1, ach.id, $3 FROM ach
            ON CONFLICT (user_id, achievement_id) DO UPDATE
                SET progress    = user_achievements.progress + $3,
                    unlocked_at = CASE
                        WHEN user_achievements.unlocked_at IS NULL
                         AND (user_achievements.progress + $3) >= (SELECT threshold FROM ach)
                        THEN now()
                        ELSE user_achievements.unlocked_at
                    END
            RETURNING
                id, user_id, achievement_id, progress, unlocked_at, is_pinned,
                (SELECT code     FROM ach) AS code,
                (SELECT name     FROM ach) AS name,
                (SELECT icon     FROM ach) AS icon,
                (SELECT category FROM ach) AS category
            "#,
            user_id,
            achievement_code,
            delta,
        )
        .fetch_one(&self.db)
        .await?;

        Ok(UserAchievement {
            id: row.id,
            user_id: row.user_id,
            achievement_id: row.achievement_id,
            progress: row.progress.unwrap_or(0),
            unlocked_at: row.unlocked_at,
            is_pinned: row.is_pinned,
            code: row.code,
            name: row.name,
            icon: row.icon,
            category: row.category,
        })
    }

    async fn get_current_standing(
        &self,
        user_id: Uuid,
    ) -> anyhow::Result<Option<LeagueStanding>> {
        let row = sqlx::query_as!(
            LeagueStandingRow,
            r#"
            SELECT
                lm.id           AS membership_id,
                lm.cohort_id    AS cohort_id,
                l.name          AS league_name,
                l.level         AS league_level,
                lm.xp           AS xp,
                lm.rank         AS rank,
                lm.result::text AS result,
                lm.joined_at    AS joined_at
            FROM user_game_state ugs
            JOIN league_memberships lm ON lm.id = ugs.current_league_membership_id
            JOIN league_cohorts lc     ON lc.id = lm.cohort_id
            JOIN leagues l             ON l.id  = lc.league_id
            WHERE ugs.user_id = $1
            "#,
            user_id,
        )
        .fetch_optional(&self.db)
        .await?;

        Ok(row.map(|r| LeagueStanding {
            membership_id: r.membership_id,
            cohort_id: r.cohort_id,
            league_name: r.league_name,
            league_level: r.league_level,
            xp: r.xp,
            rank: r.rank,
            result: r.result,
            joined_at: r.joined_at,
        }))
    }

    async fn get_cohort_leaderboard(
        &self,
        cohort_id: Uuid,
    ) -> anyhow::Result<Vec<LeaderboardEntry>> {
        let rows = sqlx::query_as!(
            LeaderboardRow,
            r#"
            SELECT
                lm.user_id      AS user_id,
                u.display_name  AS display_name,
                u.avatar_url    AS avatar_url,
                lm.xp           AS xp,
                lm.rank         AS rank
            FROM league_memberships lm
            JOIN users u ON u.id = lm.user_id
            WHERE lm.cohort_id = $1
            ORDER BY lm.xp DESC
            "#,
            cohort_id,
        )
        .fetch_all(&self.db)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| LeaderboardEntry {
                user_id: r.user_id,
                display_name: r.display_name,
                avatar_url: r.avatar_url,
                xp: r.xp,
                rank: r.rank,
            })
            .collect())
    }
}
