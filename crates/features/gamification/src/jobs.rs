use std::time::Duration;

use chrono::Utc;
use kernel::EventEnvelope;
use messaging::{Outbox, GAMIFICATION_EVENT};
use persistence::PgPool;
use tracing::{debug, error, info, warn};

use crate::adapters::repository::PgGamificationRepository;
use crate::domain::league_rules::{league_week_start, WeekResult};
use crate::events::{LeagueWeekClosed, LEAGUE_WEEK_CLOSED};

/// Arbitrary constant identifying the league close's advisory lock.
const LEAGUE_CLOSE_LOCK_KEY: i64 = 0x4c45_4147_434c_4f53; // "LEAGCLOS"

/// Closes finished league weeks and emits `league.week_closed` events. Runs
/// every `interval` and at startup; one instance at a time (advisory lock).
pub fn spawn_league_close(pool: PgPool, interval: Duration) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            if let Err(e) = run(&pool).await {
                error!("league close error: {e:#}");
            }
        }
    });
}

async fn run(pool: &PgPool) -> anyhow::Result<()> {
    let mut lock_conn = pool.acquire().await?;
    let acquired: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(LEAGUE_CLOSE_LOCK_KEY)
        .fetch_one(&mut *lock_conn)
        .await?;
    if !acquired {
        debug!("league close already running on another instance");
        return Ok(());
    }

    let result = close_finished_weeks(pool).await;

    if let Err(e) = sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(LEAGUE_CLOSE_LOCK_KEY)
        .execute(&mut *lock_conn)
        .await
    {
        warn!("failed to release league close lock: {e:#}");
        lock_conn.detach();
    }
    result
}

async fn close_finished_weeks(pool: &PgPool) -> anyhow::Result<()> {
    let current_week = league_week_start(Utc::now());
    let cohorts = PgGamificationRepository::new(pool.clone())
        .cohorts_to_close(current_week)
        .await?;

    for cohort_id in cohorts {
        // Results and their events commit together.
        let outcome = persistence::transaction(pool, |db| async move {
            let closed = PgGamificationRepository::with_db(db.clone())
                .close_cohort(cohort_id)
                .await?;
            let outbox = Outbox::new(db);
            let (mut promoted, mut demoted) = (0, 0);
            for m in &closed {
                let result = match m.result {
                    WeekResult::Promoted => {
                        promoted += 1;
                        "promoted"
                    }
                    WeekResult::Demoted => {
                        demoted += 1;
                        "demoted"
                    }
                    WeekResult::Stayed => continue,
                };
                let event = EventEnvelope::new(
                    LEAGUE_WEEK_CLOSED,
                    LeagueWeekClosed {
                        user_id: m.user_id,
                        result: result.to_string(),
                        rank: m.rank,
                        league_name: m.league_name.clone(),
                        next_league_name: m.next_league_name.clone(),
                    },
                );
                outbox
                    .enqueue(GAMIFICATION_EVENT, &m.user_id.to_string(), &event)
                    .await?;
            }
            anyhow::Ok((closed.len(), promoted, demoted))
        })
        .await
        .and_then(|r| r);

        match outcome {
            Ok((0, _, _)) => {}
            Ok((members, promoted, demoted)) => {
                info!(%cohort_id, members, promoted, demoted, "league week closed")
            }
            Err(e) => warn!(%cohort_id, "failed to close league cohort: {e:#}"),
        }
    }
    Ok(())
}
