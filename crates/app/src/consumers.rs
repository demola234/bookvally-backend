//! Kafka consumers. Delivery is at-least-once (offsets are stored after a
//! message is handled or dead-lettered), so handlers must tolerate redelivery.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use rdkafka::message::{Message, OwnedMessage};
use tracing::{debug, error, info, warn};
use uuid::Uuid;

use feat_auth::events::{UserDeleted, UserRegistered, USER_DELETED, USER_REGISTERED};
use feat_gamification::consumers::GamificationEventConsumer;
use feat_notifications::application::dispatch::PushDispatcher;
use feat_notifications::commands::{PushRequested, PUSH_REQUESTED};
use feat_notifications::consumers::NotificationsConsumer;
use feat_profile::adapters::PgProfileRepository;
use feat_profile::consumers::ProfileEventConsumer;
use feat_stats::consumers::StatsEventConsumer;
use feat_streaks::consumers::StreaksEventConsumer;
use kernel::EventEnvelope;
use messaging::{
    KafkaConsumer, AUTH_EVENTS, CATALOG_EVENT, GAMIFICATION_EVENT, NOTIFICATION_COMMAND,
    READING_EVENT, SOCIAL_EVENT,
};
use persistence::PgPool;

use crate::container::Container;

/// Attempts per message before it is dead-lettered.
const MAX_ATTEMPTS: u32 = 5;
const BASE_BACKOFF: Duration = Duration::from_millis(500);
const MAX_BACKOFF: Duration = Duration::from_secs(30);

type Envelope = EventEnvelope<serde_json::Value>;

/// Why a handler failed, which decides whether retrying can help.
#[derive(Debug)]
pub enum HandlerError {
    /// The message is unusable (e.g. malformed payload); dead-lettered at once.
    Permanent(anyhow::Error),
    /// Probably temporary (database or network). Retried with backoff.
    Transient(anyhow::Error),
}

impl From<anyhow::Error> for HandlerError {
    fn from(e: anyhow::Error) -> Self {
        HandlerError::Transient(e)
    }
}

fn payload<T: serde::de::DeserializeOwned>(env: Envelope) -> Result<T, HandlerError> {
    serde_json::from_value(env.payload).map_err(|e| {
        HandlerError::Permanent(anyhow::anyhow!("bad {} payload: {e}", env.event_type))
    })
}

// `reading_session.logged` payload, decoded here rather than importing it
// from a feature crate.
#[derive(serde::Deserialize)]
struct ReadingSessionLoggedPayload {
    user_id: Uuid,
    library_item_id: Uuid,
    minutes: f64,
    pages_read: i32,
    #[serde(default)]
    session_mode: String,
    /// Absent on events published before this field existed.
    #[serde(default)]
    ended_at: Option<DateTime<Utc>>,
    #[serde(default)]
    logged_at: Option<DateTime<Utc>>,
}

impl ReadingSessionLoggedPayload {
    /// When the reading happened: session end, else log time, else event time.
    fn read_at(&self, occurred_at: DateTime<Utc>) -> DateTime<Utc> {
        self.ended_at.or(self.logged_at).unwrap_or(occurred_at)
    }
}

pub fn spawn_consumers(container: Arc<Container>) {
    let pool = container.db.clone();
    spawn_notifications_consumer(&container);
    spawn_push_dispatcher(&container);

    let profile = Arc::new(ProfileEventConsumer {
        repository: PgProfileRepository::new(pool.clone()),
    });
    spawn_consumer(
        &container,
        "profile",
        "profile-service",
        &[AUTH_EVENTS],
        move |env| {
            let h = profile.clone();
            async move {
                if env.event_type != USER_REGISTERED {
                    return Ok(());
                }
                let p: UserRegistered = payload(env)?;
                h.handle_user_registered(p.user_id, p.handle).await?;
                Ok(())
            }
        },
    );

    // Deleted accounts: remove their files. Missing objects count as deleted,
    // so a redelivery is harmless.
    let storage = container.storage.clone();
    spawn_consumer(
        &container,
        "account-cleanup",
        "account-cleanup",
        &[AUTH_EVENTS],
        move |env| {
            let storage = storage.clone();
            async move {
                if env.event_type != USER_DELETED {
                    return Ok(());
                }
                let p: UserDeleted = payload(env)?;
                let Some(storage) = storage else {
                    warn!(user_id = %p.user_id, files = p.storage_keys.len(), "no storage configured, files of deleted account kept");
                    return Ok(());
                };
                for key in &p.storage_keys {
                    storage.delete(key).await.map_err(anyhow::Error::from)?;
                }
                info!(user_id = %p.user_id, files = p.storage_keys.len(), "deleted account files removed");
                Ok(())
            }
        },
    );

    let gamification = Arc::new(GamificationEventConsumer { pool: pool.clone() });
    spawn_consumer(
        &container,
        "gamification",
        "gamification-service",
        &[READING_EVENT, SOCIAL_EVENT],
        move |env| {
            let h = gamification.clone();
            async move {
                use feat_library::events::{BookFinished, BOOK_FINISHED};
                use feat_social::events::{FriendAccepted, FRIEND_ACCEPTED};
                let id = env.id;
                // Events that move an achievement metric.
                let users = match env.event_type.as_str() {
                    BOOK_FINISHED => Some(vec![payload::<BookFinished>(env.clone())?.user_id]),
                    FRIEND_ACCEPTED => {
                        let p: FriendAccepted = payload(env.clone())?;
                        Some(vec![p.requester_id, p.addressee_id])
                    }
                    _ => None,
                };
                if let Some(users) = users {
                    if !h.refresh_for(id, &users).await? {
                        debug!(event_id = %id, "gamification: duplicate event skipped");
                    }
                    return Ok(());
                }
                if env.event_type != feat_reader::events::READING_SESSION_LOGGED {
                    return Ok(());
                }
                let p: ReadingSessionLoggedPayload = payload(env)?;
                if !h
                    .handle_reading_session_logged(
                        id,
                        p.user_id,
                        p.library_item_id,
                        p.minutes,
                        p.pages_read,
                        p.session_mode,
                    )
                    .await?
                {
                    debug!(event_id = %id, "gamification: duplicate event skipped");
                }
                Ok(())
            }
        },
    );

    let streaks = Arc::new(StreaksEventConsumer {
        pool: pool.clone(),
        goal_minutes: rust_decimal::Decimal::from(container.config.streaks.daily_goal_minutes),
    });
    spawn_consumer(
        &container,
        "streaks",
        "streaks-service",
        &[READING_EVENT],
        move |env| {
            let h = streaks.clone();
            async move {
                if env.event_type != feat_reader::events::READING_SESSION_LOGGED {
                    return Ok(());
                }
                let (id, occurred_at) = (env.id, env.occurred_at);
                let p: ReadingSessionLoggedPayload = payload(env)?;
                let read_at = p.read_at(occurred_at);
                if !h
                    .handle_reading_session_logged(id, p.user_id, read_at, p.minutes, p.pages_read)
                    .await?
                {
                    debug!(event_id = %id, "streaks: duplicate event skipped");
                }
                Ok(())
            }
        },
    );

    let stats = Arc::new(StatsEventConsumer {
        pool,
        redis: container.redis.clone(),
    });
    spawn_consumer(
        &container,
        "stats",
        "stats-service",
        &[READING_EVENT],
        move |env| {
            let h = stats.clone();
            async move {
                if env.event_type != feat_reader::events::READING_SESSION_LOGGED {
                    return Ok(());
                }
                let (id, occurred_at) = (env.id, env.occurred_at);
                let p: ReadingSessionLoggedPayload = payload(env)?;
                let read_at = p.read_at(occurred_at);
                if !h
                    .handle_reading_session_logged(id, p.user_id, read_at, p.minutes, p.pages_read)
                    .await?
                {
                    debug!(event_id = %id, "stats: duplicate event skipped");
                }
                Ok(())
            }
        },
    );
}

/// In-app notifications and pushes for social, reading and achievement events.
fn spawn_notifications_consumer(container: &Arc<Container>) {
    use feat_catalog::events::{BookFileImported, BOOK_FILE_IMPORTED};
    use feat_gamification::events::{
        AchievementUnlocked, LeagueWeekClosed, ACHIEVEMENT_UNLOCKED, LEAGUE_WEEK_CLOSED,
    };
    use feat_library::events::{BookFinished, BOOK_FINISHED};
    use feat_social::events::{FriendAccepted, FriendRequested, FRIEND_ACCEPTED, FRIEND_REQUESTED};

    let notifications = Arc::new(NotificationsConsumer {
        pool: container.db.clone(),
    });
    spawn_consumer(
        container,
        "notifications",
        "notifications-service",
        &[
            SOCIAL_EVENT,
            READING_EVENT,
            GAMIFICATION_EVENT,
            CATALOG_EVENT,
        ],
        move |env| {
            let h = notifications.clone();
            async move {
                let id = env.id;
                if feat_notifications::consumers::is_stale(env.occurred_at) {
                    debug!(event_id = %id, event_type = %env.event_type, "notifications: stale event skipped");
                    return Ok(());
                }
                let applied = match env.event_type.as_str() {
                    FRIEND_REQUESTED => {
                        let p: FriendRequested = payload(env)?;
                        h.friend_requested(id, p.requester_id, p.addressee_id)
                            .await?
                    }
                    FRIEND_ACCEPTED => {
                        let p: FriendAccepted = payload(env)?;
                        h.friend_accepted(id, p.requester_id, p.addressee_id, p.via_invite)
                            .await?
                    }
                    BOOK_FINISHED => {
                        let p: BookFinished = payload(env)?;
                        h.book_finished(id, p.user_id, p.library_item_id).await?
                    }
                    BOOK_FILE_IMPORTED => {
                        let p: BookFileImported = payload(env)?;
                        h.import_completed(id, p.user_id, p.book_id, p.title, p.library_item_id)
                            .await?
                    }
                    LEAGUE_WEEK_CLOSED => {
                        let p: LeagueWeekClosed = payload(env)?;
                        h.league_result(
                            id,
                            p.user_id,
                            p.result == "promoted",
                            p.rank,
                            p.next_league_name,
                        )
                        .await?
                    }
                    ACHIEVEMENT_UNLOCKED => {
                        let p: AchievementUnlocked = payload(env)?;
                        h.achievement_unlocked(
                            id,
                            p.user_id,
                            p.achievement_code,
                            p.achievement_name,
                        )
                        .await?
                    }
                    _ => return Ok(()),
                };
                if !applied {
                    debug!(event_id = %id, "notifications: duplicate event skipped");
                }
                Ok(())
            }
        },
    );
}

/// Sends the pushes queued by notifications (`notification.command`).
fn spawn_push_dispatcher(container: &Arc<Container>) {
    let dispatcher = Arc::new(PushDispatcher {
        pool: container.db.clone(),
        push: container.push.clone(),
    });
    spawn_consumer(
        container,
        "push",
        "push-dispatcher",
        &[NOTIFICATION_COMMAND],
        move |env| {
            let d = dispatcher.clone();
            async move {
                if env.event_type != PUSH_REQUESTED {
                    return Ok(());
                }
                let requested_at = env.occurred_at;
                let id = env.id;
                let cmd: PushRequested = payload(env)?;
                let outcome = d.dispatch(requested_at, &cmd).await?;
                debug!(event_id = %id, user_id = %cmd.user_id, ?outcome, "push dispatched");
                Ok(())
            }
        },
    );
}

/// Runs one consumer group on `topics` until the process exits.
fn spawn_consumer<H, Fut>(
    container: &Arc<Container>,
    name: &'static str,
    group: &'static str,
    topics: &'static [&'static str],
    handler: H,
) where
    H: Fn(Envelope) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<(), HandlerError>> + Send,
{
    let broker = container.config.kafka.brokers.join(",");
    let pool = container.db.clone();

    tokio::spawn(async move {
        let consumer = match KafkaConsumer::new(&broker, group, topics) {
            Ok(c) => c,
            Err(e) => {
                error!("{name} consumer failed to start: {e:#}");
                return;
            }
        };
        info!(
            "{name} consumer started, listening on {}",
            topics.join(", ")
        );

        loop {
            let msg = match consumer.next_message().await {
                Ok(m) => m,
                Err(e) => {
                    error!("{name}: kafka recv error: {e:#}");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    continue;
                }
            };

            if let Err(failure) = handle_with_retries(name, &msg, &handler).await {
                dead_letter(&pool, name, &msg, failure).await;
            }

            if let Err(e) = consumer.mark_done(&msg) {
                error!("{name}: failed to store offset: {e:#}");
            }
        }
    });
}

struct Failure {
    event_id: Option<Uuid>,
    error: String,
    attempts: u32,
}

async fn handle_with_retries<H, Fut>(
    name: &str,
    msg: &OwnedMessage,
    handler: &H,
) -> Result<(), Failure>
where
    H: Fn(Envelope) -> Fut,
    Fut: Future<Output = Result<(), HandlerError>>,
{
    let env = KafkaConsumer::decode::<serde_json::Value>(msg).map_err(|e| Failure {
        event_id: None,
        error: format!("undecodable message: {e:#}"),
        attempts: 0,
    })?;
    let event_id = env.id;

    let mut attempt = 0;
    loop {
        attempt += 1;
        match handler(env.clone()).await {
            Ok(()) => return Ok(()),
            Err(HandlerError::Permanent(e)) => {
                return Err(Failure {
                    event_id: Some(event_id),
                    error: format!("{e:#}"),
                    attempts: attempt,
                })
            }
            Err(HandlerError::Transient(e)) if attempt >= MAX_ATTEMPTS => {
                return Err(Failure {
                    event_id: Some(event_id),
                    error: format!("{e:#}"),
                    attempts: attempt,
                })
            }
            Err(HandlerError::Transient(e)) => {
                let wait = backoff(attempt);
                warn!(%event_id, attempt, ?wait, "{name}: handler failed, retrying: {e:#}");
                tokio::time::sleep(wait).await;
            }
        }
    }
}

fn backoff(attempt: u32) -> Duration {
    BASE_BACKOFF
        .saturating_mul(1 << attempt.saturating_sub(1).min(16))
        .min(MAX_BACKOFF)
}

/// Records a message the consumer gave up on, retrying until it's written
/// (committing the offset without it would lose the event).
async fn dead_letter(pool: &PgPool, name: &str, msg: &OwnedMessage, f: Failure) {
    error!(
        consumer = name,
        topic = msg.topic(),
        partition = msg.partition(),
        offset = msg.offset(),
        event_id = ?f.event_id,
        attempts = f.attempts,
        "dead-lettering event: {}",
        f.error
    );

    let mut attempt = 0;
    loop {
        attempt += 1;
        let result = sqlx::query(
            r#"INSERT INTO dead_letter_events
                   (consumer, topic, partition, "offset", event_id, payload, error, attempts)
               VALUES ($1, $2, $3, $4, $5, $6, $7, $8)"#,
        )
        .bind(name)
        .bind(msg.topic())
        .bind(msg.partition())
        .bind(msg.offset())
        .bind(f.event_id)
        .bind(msg.payload())
        .bind(&f.error)
        .bind(f.attempts as i32)
        .execute(pool)
        .await;

        match result {
            Ok(_) => return,
            Err(e) => {
                let wait = backoff(attempt);
                error!(
                    ?wait,
                    "{name}: failed to record dead letter, retrying: {e:#}"
                );
                tokio::time::sleep(wait).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_at_prefers_session_end() {
        let p = |ended: Option<&str>, logged: Option<&str>| ReadingSessionLoggedPayload {
            user_id: Uuid::nil(),
            library_item_id: Uuid::nil(),
            minutes: 1.0,
            pages_read: 0,
            session_mode: "text".into(),
            ended_at: ended.map(|s| s.parse().unwrap()),
            logged_at: logged.map(|s| s.parse().unwrap()),
        };
        let occurred: DateTime<Utc> = "2026-12-12T09:00:00Z".parse().unwrap();
        let t = |s: &str| s.parse::<DateTime<Utc>>().unwrap();

        // Read late on the 10th, synced on the 11th, processed on the 12th.
        assert_eq!(
            p(Some("2026-12-10T23:30:00Z"), Some("2026-12-11T08:00:00Z")).read_at(occurred),
            t("2026-12-10T23:30:00Z")
        );
        assert_eq!(
            p(None, Some("2026-12-11T08:00:00Z")).read_at(occurred),
            t("2026-12-11T08:00:00Z")
        );
        assert_eq!(p(None, None).read_at(occurred), occurred);
    }

    #[test]
    fn backoff_grows_and_caps() {
        assert_eq!(backoff(1), Duration::from_millis(500));
        assert_eq!(backoff(2), Duration::from_secs(1));
        assert_eq!(backoff(3), Duration::from_secs(2));
        assert_eq!(backoff(10), MAX_BACKOFF);
        assert_eq!(backoff(100), MAX_BACKOFF);
    }
}
