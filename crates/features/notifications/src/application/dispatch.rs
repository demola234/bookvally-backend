//! Sends queued push commands, honouring quiet hours.

use std::sync::Arc;

use chrono::{DateTime, NaiveTime, Utc};
use persistence::PgPool;
use tracing::debug;

use crate::application::ports::PushGateway;
use crate::commands::PushRequested;
use crate::domain::QuietHours;

/// Pushes older than this are dropped (the inbox entry stays): after an
/// outage, a burst of stale banners is worse than none.
pub const MAX_PUSH_AGE: chrono::Duration = chrono::Duration::hours(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dispatch {
    Sent,
    /// Older than [`MAX_PUSH_AGE`].
    Stale,
    /// Inside the user's quiet hours; dropped, not delayed.
    QuietHours,
    /// The user no longer exists or isn't active.
    Skipped,
}

pub struct PushDispatcher {
    pub pool: PgPool,
    pub push: Arc<dyn PushGateway>,
}

impl PushDispatcher {
    /// `requested_at` is when the push was queued. Errors are worth retrying
    /// (database or gateway failures).
    pub async fn dispatch(
        &self,
        requested_at: DateTime<Utc>,
        cmd: &PushRequested,
    ) -> anyhow::Result<Dispatch> {
        if Utc::now() - requested_at > MAX_PUSH_AGE {
            debug!(user_id = %cmd.user_id, "stale push dropped");
            return Ok(Dispatch::Stale);
        }

        let row: Option<(NaiveTime, Option<NaiveTime>, Option<NaiveTime>)> = sqlx::query_as(
            "SELECT (now() AT TIME ZONE u.timezone)::time, s.quiet_hours_start, s.quiet_hours_end
             FROM users u
             LEFT JOIN notification_settings s ON s.user_id = u.id
             WHERE u.id = $1 AND u.status = 'active'",
        )
        .bind(cmd.user_id)
        .fetch_optional(&self.pool)
        .await?;
        let Some((local_now, start, end)) = row else {
            return Ok(Dispatch::Skipped);
        };

        let quiet = start.zip(end).and_then(|(s, e)| QuietHours::new(s, e));
        if quiet.is_some_and(|q| q.contains(local_now)) {
            debug!(user_id = %cmd.user_id, "push dropped in quiet hours");
            return Ok(Dispatch::QuietHours);
        }

        self.push.send(cmd.user_id, &cmd.message).await?;
        Ok(Dispatch::Sent)
    }
}
