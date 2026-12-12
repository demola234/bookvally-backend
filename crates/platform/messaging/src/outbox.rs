//! Transactional outbox: events are written to `outbox_events` with the same
//! [`Db`] as the writes they describe, so they're stored iff those commit. A
//! relay publishes them to Kafka (at-least-once).

use kernel::EventEnvelope;
use persistence::Db;
use serde::{de::DeserializeOwned, Serialize};

#[derive(Clone)]
pub struct Outbox {
    db: Db,
}

impl Outbox {
    /// Use the same handle as the writes the events describe.
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    pub async fn enqueue<T: Serialize + DeserializeOwned>(
        &self,
        topic: &str,
        key: &str,
        envelope: &EventEnvelope<T>,
    ) -> anyhow::Result<()> {
        let payload = serde_json::to_value(envelope)?;
        sqlx::query(
            "INSERT INTO outbox_events (id, topic, message_key, event_type, payload)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(envelope.id)
        .bind(topic)
        .bind(key)
        .bind(&envelope.event_type)
        .bind(payload)
        .execute(&mut *self.db.conn().await?)
        .await?;
        Ok(())
    }
}
