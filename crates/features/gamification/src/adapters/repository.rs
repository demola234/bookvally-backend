use async_trait::async_trait;
use chrono::{DateTime, Utc};
use persistence::{Db, PgPool};
use uuid::Uuid;

use crate::application::ports::GamificationRepository;
use crate::domain::{
    GameState, LeaderboardEntry, LeagueStanding, UnlockedAchievement, UserAchievement, XpEvent,
};

#[derive(Clone)]
pub struct PgGamificationRepository {
    db: Db,
}

impl PgGamificationRepository {
    pub fn new(db: PgPool) -> Self {
        Self { db: db.into() }
    }

    /// Repository bound to a handle, e.g. a transaction.
    pub fn with_db(db: Db) -> Self {
        Self { db }
    }
}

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
        .fetch_one(&mut *self.db.conn().await?)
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
        .fetch_optional(&mut *self.db.conn().await?)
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
        .fetch_one(&mut *self.db.conn().await?)
        .await?;

        Ok(GameState {
            user_id: row.user_id,
            xp_total: row.xp_total,
            level: row.level,
            gems: row.gems,
        })
    }

    async fn list_achievements(&self, user_id: Uuid) -> anyhow::Result<Vec<UserAchievement>> {
        let rows: Vec<AchievementRow> = sqlx::query_as(
            "SELECT a.id AS achievement_id, a.code, a.name, a.description, a.icon,
                    a.category::text AS category, COALESCE(a.tier, 1)::smallint AS tier,
                    COALESCE(a.threshold, 1) AS threshold,
                    COALESCE(ua.progress, 0) AS progress, ua.unlocked_at,
                    COALESCE(ua.is_pinned, false) AS is_pinned
             FROM achievements a
             LEFT JOIN user_achievements ua
                    ON ua.achievement_id = a.id AND ua.user_id = $1
             ORDER BY ua.unlocked_at DESC NULLS LAST, a.category, a.threshold",
        )
        .bind(user_id)
        .fetch_all(&mut *self.db.conn().await?)
        .await?;
        Ok(rows.into_iter().map(UserAchievement::from).collect())
    }

    async fn refresh_achievements(
        &self,
        user_id: Uuid,
    ) -> anyhow::Result<Vec<UnlockedAchievement>> {
        // A row this statement unlocks gets this transaction's now(); one a
        // concurrent refresh unlocked first keeps its own (earlier) time, so
        // each unlock is reported exactly once.
        Ok(sqlx::query_as(
            "WITH metrics (metric, value) AS (
                SELECT 'books_finished', count(*)::int FROM library_items
                 WHERE user_id = $1 AND status = 'finished'
                UNION ALL
                SELECT 'genres_read', count(DISTINCT lower(trim(b.genre)))::int
                  FROM library_items li JOIN books b ON b.id = li.book_id
                 WHERE li.user_id = $1 AND li.status IN ('reading', 'finished')
                   AND trim(b.genre) <> ''
                UNION ALL
                SELECT 'friends', count(*)::int FROM friendships
                 WHERE status = 'accepted' AND $1 IN (requester_id, addressee_id)
                UNION ALL
                SELECT 'highlights', count(*)::int FROM highlights WHERE user_id = $1
                UNION ALL
                SELECT 'plans_completed', count(*)::int FROM plan_subscriptions
                 WHERE user_id = $1 AND status = 'completed'
                UNION ALL
                SELECT 'group_plans_completed', count(*)::int FROM plan_subscriptions
                 WHERE user_id = $1 AND status = 'completed' AND group_id IS NOT NULL
                UNION ALL
                SELECT 'longest_streak',
                       COALESCE((SELECT longest_length FROM streaks WHERE user_id = $1), 0)
                UNION ALL
                -- Same cap as XP: at most 10 pages per minute of a session.
                SELECT 'pages_read', COALESCE(sum(LEAST(GREATEST(pages_read, 0),
                           ceil(GREATEST(minutes, 0))::int * $2)), 0)::int
                  FROM reading_sessions WHERE user_id = $1
                UNION ALL
                SELECT 'listening_minutes', COALESCE(sum(floor(GREATEST(minutes, 0))), 0)::int
                  FROM reading_sessions WHERE user_id = $1 AND mode = 'listen'
            )
            INSERT INTO user_achievements AS ua (user_id, achievement_id, progress, unlocked_at)
            SELECT $1, a.id, m.value,
                   CASE WHEN m.value >= COALESCE(a.threshold, 1) THEN now() END
            FROM achievements a
            JOIN metrics m ON m.metric = a.metric
            WHERE m.value > 0
            ON CONFLICT (user_id, achievement_id) DO UPDATE
               SET progress    = GREATEST(ua.progress, EXCLUDED.progress),
                   unlocked_at = COALESCE(ua.unlocked_at, EXCLUDED.unlocked_at)
             WHERE EXCLUDED.progress > COALESCE(ua.progress, 0)
                OR (ua.unlocked_at IS NULL AND EXCLUDED.unlocked_at IS NOT NULL)
            RETURNING
                (SELECT code FROM achievements WHERE id = ua.achievement_id) AS code,
                (SELECT name FROM achievements WHERE id = ua.achievement_id) AS name,
                ua.unlocked_at = now() AS newly_unlocked",
        )
        .bind(user_id)
        .bind(crate::domain::session_rewards::MAX_PAGES_PER_MINUTE)
        .fetch_all(&mut *self.db.conn().await?)
        .await?
        .into_iter()
        .filter_map(|r: RefreshedRow| {
            r.newly_unlocked
                .unwrap_or(false)
                .then_some(UnlockedAchievement {
                    code: r.code,
                    name: r.name,
                })
        })
        .collect())
    }

    async fn get_current_standing(&self, user_id: Uuid) -> anyhow::Result<Option<LeagueStanding>> {
        let row = sqlx::query_as!(
            LeagueStandingRow,
            r#"
            SELECT
                lm.id           AS membership_id,
                lm.cohort_id    AS cohort_id,
                l.name          AS league_name,
                l.level         AS league_level,
                lm.xp           AS xp,
                -- Final rank once the week is closed, live rank until then.
                COALESCE(lm.rank, (
                    SELECT count(*) + 1 FROM league_memberships o
                    WHERE o.cohort_id = lm.cohort_id
                      AND (o.xp > lm.xp OR (o.xp = lm.xp AND o.joined_at < lm.joined_at))
                ))::smallint    AS rank,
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
        .fetch_optional(&mut *self.db.conn().await?)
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
                COALESCE(lm.rank, ROW_NUMBER() OVER (ORDER BY lm.xp DESC, lm.joined_at))::smallint AS rank
            FROM league_memberships lm
            JOIN users u ON u.id = lm.user_id
            WHERE lm.cohort_id = $1
            ORDER BY lm.xp DESC, lm.joined_at
            "#,
            cohort_id,
        )
        .fetch_all(&mut *self.db.conn().await?)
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

use crate::domain::league_rules::{
    close_week, next_level, LeagueRules, Standing, WeekResult, COHORT_SIZE,
};

/// A member's outcome when a cohort's week closes.
pub struct ClosedMembership {
    pub user_id: Uuid,
    pub rank: i16,
    pub result: WeekResult,
    pub league_name: String,
    /// League they'll play in next week.
    pub next_league_name: String,
}

impl PgGamificationRepository {
    /// Adds weekly league XP, first placing the user in a cohort if needed
    /// (league from their last week, lowest for newcomers). Run in the same
    /// transaction as the XP award.
    pub async fn record_league_xp(
        &self,
        user_id: Uuid,
        xp: i32,
        week_start: chrono::NaiveDate,
    ) -> anyhow::Result<()> {
        let mut conn = self.db.conn().await?;

        let existing: Option<Uuid> = sqlx::query_scalar(
            "UPDATE league_memberships lm SET xp = lm.xp + $3
             FROM league_cohorts c
             WHERE c.id = lm.cohort_id AND lm.user_id = $1 AND c.week_start = $2
             RETURNING lm.id",
        )
        .bind(user_id)
        .bind(week_start)
        .bind(xp)
        .fetch_optional(&mut *conn)
        .await?;
        if existing.is_some() {
            return Ok(());
        }

        // A last week that hasn't been closed yet counts as "stayed".
        let last: Option<(i16, Option<String>)> = sqlx::query_as(
            "SELECT l.level, lm.result::text
             FROM league_memberships lm
             JOIN league_cohorts c ON c.id = lm.cohort_id
             JOIN leagues l ON l.id = c.league_id
             WHERE lm.user_id = $1 AND c.week_start < $2
             ORDER BY c.week_start DESC LIMIT 1",
        )
        .bind(user_id)
        .bind(week_start)
        .fetch_optional(&mut *conn)
        .await?;
        let (lowest, highest): (i16, i16) =
            sqlx::query_as("SELECT min(level), max(level) FROM leagues")
                .fetch_one(&mut *conn)
                .await?;
        let last = last.map(|(level, result)| {
            (
                level,
                result
                    .as_deref()
                    .and_then(WeekResult::parse)
                    .unwrap_or(WeekResult::Stayed),
            )
        });
        let level = next_level(last, lowest, highest);
        let league_id: Uuid = sqlx::query_scalar("SELECT id FROM leagues WHERE level = $1")
            .bind(level)
            .fetch_one(&mut *conn)
            .await?;

        // SKIP LOCKED: a cohort being filled concurrently is passed over
        // rather than overfilled.
        let cohort: Option<Uuid> = sqlx::query_scalar(
            "SELECT c.id FROM league_cohorts c
             WHERE c.league_id = $1 AND c.week_start = $2 AND c.closed_at IS NULL
               AND (SELECT count(*) FROM league_memberships m WHERE m.cohort_id = c.id) < $3
             ORDER BY c.created_at
             LIMIT 1
             FOR UPDATE SKIP LOCKED",
        )
        .bind(league_id)
        .bind(week_start)
        .bind(COHORT_SIZE)
        .fetch_optional(&mut *conn)
        .await?;
        let cohort_id = match cohort {
            Some(id) => id,
            None => sqlx::query_scalar(
                "INSERT INTO league_cohorts (league_id, week_start) VALUES ($1, $2) RETURNING id",
            )
            .bind(league_id)
            .bind(week_start)
            .fetch_one(&mut *conn)
            .await?,
        };

        let membership_id: Uuid = sqlx::query_scalar(
            "INSERT INTO league_memberships (cohort_id, user_id, xp) VALUES ($1, $2, $3) RETURNING id",
        )
        .bind(cohort_id)
        .bind(user_id)
        .bind(xp)
        .fetch_one(&mut *conn)
        .await?;
        sqlx::query(
            "INSERT INTO user_game_state (user_id, current_league_membership_id) VALUES ($1, $2)
             ON CONFLICT (user_id) DO UPDATE SET current_league_membership_id = $2, updated_at = now()",
        )
        .bind(user_id)
        .bind(membership_id)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    /// Unclosed cohorts from weeks before `current_week_start`.
    pub async fn cohorts_to_close(
        &self,
        current_week_start: chrono::NaiveDate,
    ) -> anyhow::Result<Vec<Uuid>> {
        Ok(sqlx::query_scalar(
            "SELECT id FROM league_cohorts
             WHERE closed_at IS NULL AND week_start < $1
             ORDER BY week_start, id",
        )
        .bind(current_week_start)
        .fetch_all(&mut *self.db.conn().await?)
        .await?)
    }

    /// Ranks a finished cohort and records results. Locks and re-checks the
    /// cohort so it's closed once; empty if it was already closed.
    pub async fn close_cohort(&self, cohort_id: Uuid) -> anyhow::Result<Vec<ClosedMembership>> {
        let mut conn = self.db.conn().await?;

        let league: Option<(i16, String, i32, i32)> = sqlx::query_as(
            "SELECT l.level, l.name, COALESCE(l.promote_count, 0)::int, COALESCE(l.demote_count, 0)::int
             FROM league_cohorts c JOIN leagues l ON l.id = c.league_id
             WHERE c.id = $1 AND c.closed_at IS NULL
             FOR UPDATE OF c",
        )
        .bind(cohort_id)
        .fetch_optional(&mut *conn)
        .await?;
        let Some((level, league_name, promote_count, demote_count)) = league else {
            return Ok(Vec::new());
        };
        let (lowest, highest): (i16, i16) =
            sqlx::query_as("SELECT min(level), max(level) FROM leagues")
                .fetch_one(&mut *conn)
                .await?;
        let names: Vec<(i16, String)> = sqlx::query_as("SELECT level, name FROM leagues")
            .fetch_all(&mut *conn)
            .await?;
        let name_of = |lvl: i16| {
            names
                .iter()
                .find(|(l, _)| *l == lvl)
                .map(|(_, n)| n.clone())
                .unwrap_or_default()
        };

        let members: Vec<(Uuid, Uuid, i32, DateTime<Utc>)> = sqlx::query_as(
            "SELECT id, user_id, xp, joined_at FROM league_memberships WHERE cohort_id = $1",
        )
        .bind(cohort_id)
        .fetch_all(&mut *conn)
        .await?;
        let rules = LeagueRules {
            promote_count,
            demote_count,
            is_top: level >= highest,
            is_bottom: level <= lowest,
        };
        let outcomes = close_week(
            rules,
            members
                .iter()
                .map(|(id, _, xp, joined_at)| Standing {
                    membership_id: *id,
                    xp: *xp,
                    joined_at: *joined_at,
                })
                .collect(),
        );

        let mut closed = Vec::with_capacity(outcomes.len());
        for (membership_id, rank, result) in outcomes {
            sqlx::query(
                "UPDATE league_memberships SET rank = $2, result = $3::league_result WHERE id = $1",
            )
            .bind(membership_id)
            .bind(rank)
            .bind(result.as_str())
            .execute(&mut *conn)
            .await?;
            let user_id = members
                .iter()
                .find(|m| m.0 == membership_id)
                .map(|m| m.1)
                .unwrap_or_default();
            closed.push(ClosedMembership {
                user_id,
                rank,
                result,
                league_name: league_name.clone(),
                next_league_name: name_of(next_level(Some((level, result)), lowest, highest)),
            });
        }
        sqlx::query("UPDATE league_cohorts SET closed_at = now() WHERE id = $1")
            .bind(cohort_id)
            .execute(&mut *conn)
            .await?;
        Ok(closed)
    }

    pub async fn is_cohort_member(&self, cohort_id: Uuid, user_id: Uuid) -> anyhow::Result<bool> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM league_memberships WHERE cohort_id = $1 AND user_id = $2)",
        )
        .bind(cohort_id)
        .bind(user_id)
        .fetch_one(&mut *self.db.conn().await?)
        .await?)
    }
}

#[derive(sqlx::FromRow)]
struct AchievementRow {
    achievement_id: Uuid,
    code: String,
    name: String,
    description: Option<String>,
    icon: Option<String>,
    category: String,
    tier: i16,
    threshold: i32,
    progress: i32,
    unlocked_at: Option<DateTime<Utc>>,
    is_pinned: bool,
}

impl From<AchievementRow> for UserAchievement {
    fn from(r: AchievementRow) -> Self {
        Self {
            achievement_id: r.achievement_id,
            code: r.code,
            name: r.name,
            description: r.description,
            icon: r.icon,
            category: r.category,
            tier: r.tier,
            threshold: r.threshold,
            progress: r.progress,
            unlocked_at: r.unlocked_at,
            is_pinned: r.is_pinned,
        }
    }
}

#[derive(sqlx::FromRow)]
struct RefreshedRow {
    code: String,
    name: String,
    newly_unlocked: Option<bool>,
}
