use std::sync::Arc;
use tracing::{error, info};

use feat_auth::events::{UserRegistered, USER_REGISTERED};
use feat_gamification::adapters::repository::PgGamificationRepository;
use feat_gamification::consumers::GamificationEventConsumer;
use feat_profile::adapters::PgProfileRepository;
use feat_profile::consumers::ProfileEventConsumer;
use feat_stats::adapters::repository::PgStatsRepository;
use feat_stats::consumers::StatsEventConsumer;
use feat_streaks::adapters::repository::PgStreakRepository;
use feat_streaks::consumers::StreaksEventConsumer;
use messaging::{KafkaConsumer, AUTH_EVENTS, READING_EVENT};
use rust_decimal_macros::dec;

use crate::container::Container;

// Deserialise the reading session payload without importing across feature crates.
// The shape is defined by the Kafka contract (reading_session.logged event).
#[derive(serde::Deserialize)]
struct ReadingSessionLoggedPayload {
    user_id: uuid::Uuid,
    library_item_id: uuid::Uuid,
    minutes: f64,
    pages_read: i32,
}

pub fn spawn_consumers(container: Arc<Container>) {
    spawn_profile_consumer(container.clone());
    spawn_gamification_consumer(container.clone());
    spawn_streaks_consumer(container.clone());
    spawn_stats_consumer(container);
}

fn spawn_profile_consumer(container: Arc<Container>) {
    let pool = container.db.clone();
    let broker = container.config.kafka.brokers.join(",");

    tokio::spawn(async move {
        let consumer = match KafkaConsumer::new(&broker, "profile-service", &[AUTH_EVENTS]) {
            Ok(c) => c,
            Err(e) => {
                error!("profile consumer failed to start: {e:#}");
                return;
            }
        };

        let handler = ProfileEventConsumer {
            repository: PgProfileRepository::new(pool),
        };

        info!("profile consumer started, listening on {AUTH_EVENTS}");

        loop {
            let msg = match consumer.next_message().await {
                Ok(m) => m,
                Err(e) => {
                    error!("kafka recv error: {e:#}");
                    continue;
                }
            };

            let envelope = match KafkaConsumer::decode::<serde_json::Value>(&msg) {
                Ok(e) => e,
                Err(e) => {
                    error!("decode error: {e:#}");
                    continue;
                }
            };

            if envelope.event_type != USER_REGISTERED {
                continue;
            }

            let payload: UserRegistered = match serde_json::from_value(
                serde_json::to_value(envelope.payload()).unwrap_or_default(),
            ) {
                Ok(p) => p,
                Err(e) => {
                    error!("deserialize UserRegistered error: {e:#}");
                    continue;
                }
            };

            if let Err(e) = handler
                .handle_user_registered(payload.user_id, payload.handle)
                .await
            {
                error!("handle_user_registered error: {e:#}");
            }
        }
    });
}

fn spawn_gamification_consumer(container: Arc<Container>) {
    let pool = container.db.clone();
    let broker = container.config.kafka.brokers.join(",");

    tokio::spawn(async move {
        let consumer =
            match KafkaConsumer::new(&broker, "gamification-service", &[READING_EVENT]) {
                Ok(c) => c,
                Err(e) => {
                    error!("gamification consumer failed to start: {e:#}");
                    return;
                }
            };

        let handler = GamificationEventConsumer {
            repository: PgGamificationRepository::new(pool),
        };

        info!("gamification consumer started, listening on {READING_EVENT}");

        loop {
            let msg = match consumer.next_message().await {
                Ok(m) => m,
                Err(e) => {
                    error!("kafka recv error: {e:#}");
                    continue;
                }
            };

            let envelope = match KafkaConsumer::decode::<serde_json::Value>(&msg) {
                Ok(e) => e,
                Err(e) => {
                    error!("decode error: {e:#}");
                    continue;
                }
            };

            if envelope.event_type != feat_reader::events::READING_SESSION_LOGGED {
                continue;
            }

            let payload: ReadingSessionLoggedPayload = match serde_json::from_value(
                serde_json::to_value(envelope.payload()).unwrap_or_default(),
            ) {
                Ok(p) => p,
                Err(e) => {
                    error!("deserialize ReadingSessionLogged error: {e:#}");
                    continue;
                }
            };

            if let Err(e) = handler
                .handle_reading_session_logged(
                    payload.user_id,
                    payload.library_item_id,
                    payload.minutes,
                )
                .await
            {
                error!("handle_reading_session_logged error: {e:#}");
            }
        }
    });
}

fn spawn_streaks_consumer(container: Arc<Container>) {
    let pool = container.db.clone();
    let broker = container.config.kafka.brokers.join(",");

    tokio::spawn(async move {
        let consumer = match KafkaConsumer::new(&broker, "streaks-service", &[READING_EVENT]) {
            Ok(c) => c,
            Err(e) => {
                error!("streaks consumer failed to start: {e:#}");
                return;
            }
        };

        let handler = StreaksEventConsumer {
            repository: std::sync::Arc::new(PgStreakRepository::new(pool)),
            goal_minutes: dec!(15),
        };

        info!("streaks consumer started, listening on {READING_EVENT}");

        loop {
            let msg = match consumer.next_message().await {
                Ok(m) => m,
                Err(e) => {
                    error!("kafka recv error: {e:#}");
                    continue;
                }
            };

            let envelope = match KafkaConsumer::decode::<serde_json::Value>(&msg) {
                Ok(e) => e,
                Err(e) => {
                    error!("decode error: {e:#}");
                    continue;
                }
            };

            if envelope.event_type != feat_reader::events::READING_SESSION_LOGGED {
                continue;
            }

            let payload: ReadingSessionLoggedPayload = match serde_json::from_value(
                serde_json::to_value(envelope.payload()).unwrap_or_default(),
            ) {
                Ok(p) => p,
                Err(e) => {
                    error!("deserialize ReadingSessionLogged error: {e:#}");
                    continue;
                }
            };

            if let Err(e) = handler
                .handle_reading_session_logged(payload.user_id, payload.minutes, payload.pages_read)
                .await
            {
                error!("streaks handle_reading_session_logged error: {e:#}");
            }
        }
    });
}

fn spawn_stats_consumer(container: Arc<Container>) {
    let pool = container.db.clone();
    let broker = container.config.kafka.brokers.join(",");

    tokio::spawn(async move {
        let consumer = match KafkaConsumer::new(&broker, "stats-service", &[READING_EVENT]) {
            Ok(c) => c,
            Err(e) => {
                error!("stats consumer failed to start: {e:#}");
                return;
            }
        };

        let handler = StatsEventConsumer {
            repository: PgStatsRepository::new(pool),
            redis: container.redis.clone(),
        };

        info!("stats consumer started, listening on {READING_EVENT}");

        loop {
            let msg = match consumer.next_message().await {
                Ok(m) => m,
                Err(e) => {
                    error!("kafka recv error: {e:#}");
                    continue;
                }
            };

            let envelope = match KafkaConsumer::decode::<serde_json::Value>(&msg) {
                Ok(e) => e,
                Err(e) => {
                    error!("decode error: {e:#}");
                    continue;
                }
            };

            if envelope.event_type != feat_reader::events::READING_SESSION_LOGGED {
                continue;
            }

            let payload: ReadingSessionLoggedPayload = match serde_json::from_value(
                serde_json::to_value(envelope.payload()).unwrap_or_default(),
            ) {
                Ok(p) => p,
                Err(e) => {
                    error!("deserialize ReadingSessionLogged error: {e:#}");
                    continue;
                }
            };

            if let Err(e) = handler
                .handle_reading_session_logged(payload.user_id, payload.minutes, payload.pages_read)
                .await
            {
                error!("stats handle_reading_session_logged error: {e:#}");
            }
        }
    });
}
