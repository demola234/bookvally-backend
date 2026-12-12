#![allow(dead_code)] // each test binary uses a different subset

use std::sync::Mutex;

use async_trait::async_trait;
use feat_notifications::application::ports::PushGateway;
use feat_notifications::commands::PushRequested;
use feat_notifications::domain::PushMessage;
use kernel::EventEnvelope;
use sqlx::PgPool;
use uuid::Uuid;

/// A push gateway that records what it would have sent.
#[derive(Default)]
pub struct Recorder(pub Mutex<Vec<(Uuid, PushMessage)>>);

#[async_trait]
impl PushGateway for Recorder {
    async fn send(&self, user_id: Uuid, message: &PushMessage) -> anyhow::Result<()> {
        self.0.lock().unwrap().push((user_id, message.clone()));
        Ok(())
    }
}

impl Recorder {
    pub fn sent(&self) -> Vec<(Uuid, PushMessage)> {
        self.0.lock().unwrap().clone()
    }
}

pub async fn user(pool: &PgPool, handle: &str) -> Uuid {
    user_in(pool, handle, "UTC").await
}

pub async fn user_in(pool: &PgPool, handle: &str, tz: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO users (id, handle, display_name, timezone)
         VALUES (gen_random_uuid(), $1, $1, $2) RETURNING id",
    )
    .bind(handle)
    .bind(tz)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Push commands waiting in the outbox for the relay, oldest first.
pub async fn queued_pushes(pool: &PgPool) -> Vec<EventEnvelope<PushRequested>> {
    let rows: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT payload FROM outbox_events WHERE topic = 'notification.command' ORDER BY created_at, id",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    rows.into_iter()
        .map(|v| serde_json::from_value(v).unwrap())
        .collect()
}

/// `(id, kind)` of a user's stored notifications, newest first.
pub async fn stored(pool: &PgPool, user_id: Uuid) -> Vec<(Uuid, String)> {
    sqlx::query_as(
        "SELECT id, type::text FROM notifications WHERE user_id = $1 ORDER BY created_at DESC, id DESC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
    .unwrap()
}
