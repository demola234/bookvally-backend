//! Publishes `outbox_events` rows to Kafka (claimed with `SKIP LOCKED`, marked
//! published after Kafka acks). A failed row stops the batch, so later events
//! don't overtake it, and is retried with backoff.

use std::sync::Arc;
use std::time::{Duration, Instant};

use messaging::KafkaProducer;
use persistence::PgPool;
use tracing::{error, info, warn};
use uuid::Uuid;

const BATCH_SIZE: i64 = 100;
const IDLE_POLL: Duration = Duration::from_millis(500);
const ERROR_PAUSE: Duration = Duration::from_secs(2);
/// Published rows are deleted after this many days.
const RETENTION_DAYS: i32 = 7;
const PRUNE_EVERY: Duration = Duration::from_secs(60 * 60);
/// Consumer dedup records only need to outlive redelivery.
const PROCESSED_EVENTS_RETENTION_DAYS: i32 = 30;

pub fn spawn_outbox_relay(pool: PgPool, kafka: Arc<KafkaProducer>) {
    tokio::spawn(async move {
        info!("outbox relay started");
        let mut last_prune: Option<Instant> = None;

        loop {
            let pause = match relay_batch(&pool, &kafka).await {
                // A full batch went out: there may be more.
                Ok(BatchOutcome {
                    published,
                    stalled: false,
                }) if published as i64 == BATCH_SIZE => None,
                Ok(BatchOutcome { stalled: true, .. }) => Some(ERROR_PAUSE),
                Ok(_) => Some(IDLE_POLL),
                Err(e) => {
                    error!("outbox relay: {e:#}");
                    Some(ERROR_PAUSE)
                }
            };

            if last_prune.is_none_or(|t| t.elapsed() >= PRUNE_EVERY) {
                if let Err(e) = prune(&pool).await {
                    warn!("outbox prune failed: {e:#}");
                }
                last_prune = Some(Instant::now());
            }

            if let Some(d) = pause {
                tokio::time::sleep(d).await;
            }
        }
    });
}

struct BatchOutcome {
    published: usize,
    /// Kafka rejected a row; the rest of the batch was left for later.
    stalled: bool,
}

#[derive(sqlx::FromRow)]
struct PendingRow {
    id: Uuid,
    topic: String,
    message_key: String,
    event_type: String,
    payload: serde_json::Value,
}

async fn relay_batch(pool: &PgPool, kafka: &KafkaProducer) -> anyhow::Result<BatchOutcome> {
    let mut tx = pool.begin().await?;

    let rows: Vec<PendingRow> = sqlx::query_as(
        "SELECT id, topic, message_key, event_type, payload
         FROM outbox_events
         WHERE published_at IS NULL AND next_attempt_at <= now()
         ORDER BY created_at
         LIMIT $1
         FOR UPDATE SKIP LOCKED",
    )
    .bind(BATCH_SIZE)
    .fetch_all(&mut *tx)
    .await?;

    let mut outcome = BatchOutcome {
        published: 0,
        stalled: false,
    };

    for row in rows {
        let bytes = serde_json::to_vec(&row.payload)?;
        match kafka
            .publish_raw(&row.topic, &row.message_key, &bytes)
            .await
        {
            Ok(()) => {
                sqlx::query(
                    "UPDATE outbox_events
                     SET published_at = now(), attempts = attempts + 1, last_error = NULL
                     WHERE id = $1",
                )
                .bind(row.id)
                .execute(&mut *tx)
                .await?;
                outcome.published += 1;
            }
            Err(e) => {
                warn!(event_id = %row.id, event_type = %row.event_type, "outbox publish failed, will retry: {e:#}");
                sqlx::query(
                    "UPDATE outbox_events
                     SET attempts = attempts + 1,
                         last_error = $2,
                         next_attempt_at = now() + make_interval(secs => LEAST(power(2, attempts), 300))
                     WHERE id = $1",
                )
                .bind(row.id)
                .bind(format!("{e:#}"))
                .execute(&mut *tx)
                .await?;
                outcome.stalled = true;
                break;
            }
        }
    }

    tx.commit().await?;
    Ok(outcome)
}

async fn prune(pool: &PgPool) -> anyhow::Result<()> {
    let outbox = sqlx::query(
        "DELETE FROM outbox_events
         WHERE published_at < now() - make_interval(days => $1)",
    )
    .bind(RETENTION_DAYS)
    .execute(pool)
    .await?
    .rows_affected();

    let processed = sqlx::query(
        "DELETE FROM processed_events
         WHERE processed_at < now() - make_interval(days => $1)",
    )
    .bind(PROCESSED_EVENTS_RETENTION_DAYS)
    .execute(pool)
    .await?
    .rows_affected();

    if outbox + processed > 0 {
        info!(outbox, processed, "pruned old event bookkeeping rows");
    }
    Ok(())
}
