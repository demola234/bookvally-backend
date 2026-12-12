//! Reading reminders: pushes each due reminder at the user's local time.

use std::sync::Arc;
use std::time::Duration;

use persistence::PgPool;
use tracing::{debug, error, info, warn};
use uuid::Uuid;

use crate::application::ports::PushGateway;
use crate::domain::PushMessage;

/// How late a reminder may still go out (e.g. after a restart). Later than
/// this it's skipped for the day rather than arriving at an odd hour.
pub const CATCH_UP_WINDOW_MINUTES: i32 = 60;

/// A reminder claimed for sending; `streak` is the user's current streak.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct DueReminder {
    pub reminder_id: Uuid,
    pub user_id: Uuid,
    pub streak: i32,
}

/// Spawns the reminder sweep, every `interval`.
pub fn spawn_reminders(pool: PgPool, push: Arc<dyn PushGateway>, interval: Duration) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            if let Err(e) = send_due_reminders(&pool, push.as_ref()).await {
                error!("reminder sweep error: {e:#}");
            }
        }
    });
}

/// Claims and sends every due reminder; returns how many were sent.
pub async fn send_due_reminders(pool: &PgPool, push: &dyn PushGateway) -> anyhow::Result<usize> {
    let due = claim_due_reminders(pool).await?;
    for r in &due {
        if let Err(e) = push.send(r.user_id, &reminder_message(r)).await {
            warn!(user_id = %r.user_id, "reminder push failed: {e:#}");
        }
    }
    if due.is_empty() {
        debug!("no reminders due");
    } else {
        info!(sent = due.len(), "reading reminders sent");
    }
    Ok(due.len())
}

/// Marks due reminders as sent for the user's local today and returns them.
/// One statement, so concurrent sweeps (several API instances) can't both
/// claim the same reminder. Skips users who already read today.
pub async fn claim_due_reminders(pool: &PgPool) -> anyhow::Result<Vec<DueReminder>> {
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
                  COALESCE((SELECT current_length FROM streaks WHERE user_id = r.user_id), 0) AS streak",
    )
    .bind(CATCH_UP_WINDOW_MINUTES)
    .fetch_all(pool)
    .await?)
}

pub fn reminder_message(r: &DueReminder) -> PushMessage {
    let body = if r.streak > 0 {
        format!(
            "Keep your {}-day streak going with a few pages today",
            r.streak
        )
    } else {
        "A few pages today? Your next streak starts with one session".to_string()
    };
    PushMessage {
        title: "Time to read".into(),
        body,
        data: [
            ("kind".to_string(), "reading_reminder".to_string()),
            ("reminderId".to_string(), r.reminder_id.to_string()),
        ]
        .into(),
    }
}
