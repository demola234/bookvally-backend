use std::time::Duration;

use persistence::PgPool;
use tracing::{debug, error, info, warn};

use crate::adapters::repository::PgStreakRepository;
use crate::application::ports::StreakRepository;
use crate::application::roll_over_streaks::roll_over_user;

/// Arbitrary constant identifying the rollover's Postgres advisory lock.
const ROLLOVER_LOCK_KEY: i64 = 0x5354_524b_524f_4c4c; // "STRKROLL"

/// Spawns the streak rollover sweep. Days are per user timezone, so it runs
/// every `interval` (and at startup, catching up after downtime), settling
/// anyone who missed a local day. One instance at a time (advisory lock).
pub fn spawn_streak_rollover(pool: PgPool, interval: Duration) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            if let Err(e) = run_sweep(&pool).await {
                error!("streak rollover error: {e:#}");
            }
        }
    });
}

async fn run_sweep(pool: &PgPool) -> anyhow::Result<()> {
    // Session-level lock: released on unlock or if the connection dies.
    let mut lock_conn = pool.acquire().await?;
    let acquired: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(ROLLOVER_LOCK_KEY)
        .fetch_one(&mut *lock_conn)
        .await?;
    if !acquired {
        debug!("streak rollover already running on another instance");
        return Ok(());
    }

    let result = sweep(pool).await;

    if let Err(e) = sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(ROLLOVER_LOCK_KEY)
        .execute(&mut *lock_conn)
        .await
    {
        // Detach so the connection isn't returned to the pool holding the lock.
        warn!("failed to release rollover lock: {e:#}");
        lock_conn.detach();
    }
    result
}

async fn sweep(pool: &PgPool) -> anyhow::Result<()> {
    let candidates = PgStreakRepository::new(pool.clone())
        .find_streaks_needing_rollover()
        .await?;
    let (mut changed, mut failed) = (0u64, 0u64);

    for user_id in &candidates {
        let user_id = *user_id;
        let outcome = persistence::transaction(pool, |db| async move {
            roll_over_user(&PgStreakRepository::with_db(db), user_id).await
        })
        .await
        .and_then(|r| r);
        match outcome {
            Ok(true) => changed += 1,
            Ok(false) => {}
            Err(e) => {
                failed += 1;
                warn!(%user_id, "rollover failed: {e:#}");
            }
        }
    }

    if !candidates.is_empty() {
        info!(
            candidates = candidates.len(),
            changed, failed, "streak rollover sweep complete"
        );
    }
    Ok(())
}
