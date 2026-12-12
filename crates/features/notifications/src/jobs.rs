//! Scheduled work: reading reminders, and deleting old notifications.

use std::time::Duration;

use chrono::NaiveDate;
use persistence::{Db, PgPool};
use serde_json::json;
use tracing::{debug, error, info};
use uuid::Uuid;

use crate::application::notify::{notify, NewNotification};
use crate::domain::NotificationKind;

/// How late a reminder may still go out (e.g. after a restart). Later than
/// this it's skipped for the day rather than arriving at an odd hour.
pub const CATCH_UP_WINDOW_MINUTES: i32 = 60;

/// A reminder claimed for sending; `streak` is the user's current streak.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct DueReminder {
    pub reminder_id: Uuid,
    pub user_id: Uuid,
    pub streak: i32,
    /// The user's local date it's sent for.
    pub local_date: NaiveDate,
}

/// Spawns the reminder sweep, every `interval`.
pub fn spawn_reminders(pool: PgPool, interval: Duration) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            if let Err(e) = send_due_reminders(&pool).await {
                error!("reminder sweep error: {e:#}");
            }
        }
    });
}

/// Claims every due reminder and notifies it, in one transaction: a reminder
/// is marked sent iff its notification (and push) is queued. Returns how many.
pub async fn send_due_reminders(pool: &PgPool) -> anyhow::Result<usize> {
    let sent = persistence::transaction(pool, |db| async move {
        let due = claim_due_reminders(&db).await?;
        for r in &due {
            notify(&db, reminder_notification(r)).await?;
        }
        anyhow::Ok(due.len())
    })
    .await??;
    if sent == 0 {
        debug!("no reminders due");
    } else {
        info!(sent, "reading reminders sent");
    }
    Ok(sent)
}

/// Marks due reminders as sent for the user's local today and returns them.
/// One statement, so concurrent sweeps (several API instances) can't both
/// claim the same reminder. Skips users who already read today.
pub async fn claim_due_reminders(db: &Db) -> anyhow::Result<Vec<DueReminder>> {
    Ok(sqlx::query_as(
        "WITH due AS (
            SELECT r.id, (now() AT TIME ZONE u.timezone) AS local
            FROM reminders r
            JOIN users u ON u.id = r.user_id
            WHERE r.enabled
              AND u.status = 'active'
        )
        UPDATE reminders r
        SET last_sent_on = due.local::date
        FROM due
        WHERE r.id = due.id
          AND (r.days_of_week & (1 << (EXTRACT(ISODOW FROM due.local)::int - 1))) <> 0
          AND due.local::time >= r.time_local
          AND due.local::time - r.time_local < make_interval(mins => $1)
          AND r.last_sent_on IS DISTINCT FROM due.local::date
          AND NOT EXISTS (
              SELECT 1 FROM streaks st
              WHERE st.user_id = r.user_id AND st.last_extended_on = due.local::date
          )
        RETURNING r.id AS reminder_id, r.user_id,
                  COALESCE((SELECT current_length FROM streaks WHERE user_id = r.user_id), 0) AS streak,
                  due.local::date AS local_date",
    )
    .bind(CATCH_UP_WINDOW_MINUTES)
    .fetch_all(&mut *db.conn().await?)
    .await?)
}

pub fn reminder_notification(r: &DueReminder) -> NewNotification {
    let body = if r.streak > 0 {
        format!(
            "Keep your {}-day streak going with a few pages today",
            r.streak
        )
    } else {
        "A few pages today? Your next streak starts with one session".to_string()
    };
    NewNotification::new(
        r.user_id,
        NotificationKind::ReadingReminder,
        "Time to read",
        body,
    )
    .payload(Some(json!({ "reminderId": r.reminder_id })))
    .dedupe_key(format!("reminder:{}:{}", r.reminder_id, r.local_date))
}

/// Read notifications are deleted after this long.
pub const READ_RETENTION: chrono::Duration = chrono::Duration::days(90);
/// Every notification is deleted after this long, read or not.
pub const MAX_RETENTION: chrono::Duration = chrono::Duration::days(180);
/// Rows per delete statement, so a large backlog doesn't hold long locks.
const PRUNE_BATCH: i64 = 1000;

/// Spawns the retention sweep, every `interval`.
pub fn spawn_retention(pool: PgPool, interval: Duration) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            match prune_notifications(&pool).await {
                Ok(0) => debug!("no notifications to prune"),
                Ok(n) => info!(deleted = n, "old notifications pruned"),
                Err(e) => error!("notification retention error: {e:#}"),
            }
        }
    });
}

/// Deletes notifications past retention, in batches; returns how many.
/// Safe to run on several instances at once.
pub async fn prune_notifications(pool: &PgPool) -> anyhow::Result<u64> {
    let mut total = 0;
    loop {
        let n = sqlx::query(
            "DELETE FROM notifications WHERE id IN (
                SELECT id FROM notifications
                WHERE created_at < now() - $2
                   OR (created_at < now() - $1 AND read_at IS NOT NULL)
                LIMIT $3
            )",
        )
        .bind(READ_RETENTION)
        .bind(MAX_RETENTION)
        .bind(PRUNE_BATCH)
        .execute(pool)
        .await?
        .rows_affected();
        total += n;
        if n < PRUNE_BATCH as u64 {
            return Ok(total);
        }
    }
}
