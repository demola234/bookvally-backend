//! A database handle that is either the pool or a shared transaction, so
//! several repositories can write in one transaction without knowing it.

use std::future::Future;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use sqlx::pool::PoolConnection;
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use tokio::sync::{Mutex, MutexGuard};
use uuid::Uuid;

type SharedTx = Arc<Mutex<Transaction<'static, Postgres>>>;

#[derive(Clone)]
pub enum Db {
    Pool(PgPool),
    Tx(SharedTx),
}

impl From<PgPool> for Db {
    fn from(pool: PgPool) -> Self {
        Db::Pool(pool)
    }
}

/// A live connection: pooled, or the shared transaction (locked while held).
pub enum DbConn<'a> {
    Pooled(PoolConnection<Postgres>),
    Tx(MutexGuard<'a, Transaction<'static, Postgres>>),
}

impl Deref for DbConn<'_> {
    type Target = PgConnection;
    fn deref(&self) -> &PgConnection {
        match self {
            DbConn::Pooled(c) => c,
            DbConn::Tx(t) => t,
        }
    }
}

impl DerefMut for DbConn<'_> {
    fn deref_mut(&mut self) -> &mut PgConnection {
        match self {
            DbConn::Pooled(c) => c,
            DbConn::Tx(t) => t,
        }
    }
}

impl Db {
    pub async fn conn(&self) -> Result<DbConn<'_>, sqlx::Error> {
        Ok(match self {
            Db::Pool(p) => DbConn::Pooled(p.acquire().await?),
            Db::Tx(t) => DbConn::Tx(t.lock().await),
        })
    }
}

/// Runs `work` in one transaction, committed on `Ok` and rolled back on `Err`.
/// The outer `Result` is a begin/commit failure; the inner one is `work`'s.
pub async fn transaction<T, E, F, Fut>(pool: &PgPool, work: F) -> anyhow::Result<Result<T, E>>
where
    F: FnOnce(Db) -> Fut,
    Fut: Future<Output = Result<T, E>>,
{
    let shared: SharedTx = Arc::new(Mutex::new(pool.begin().await?));
    let result = work(Db::Tx(shared.clone())).await;

    let tx = Arc::try_unwrap(shared)
        .map_err(|_| anyhow::anyhow!("transaction handle still in use after work completed"))?
        .into_inner();
    match result {
        Ok(v) => {
            tx.commit().await?;
            Ok(Ok(v))
        }
        Err(e) => {
            tx.rollback().await?;
            Ok(Err(e))
        }
    }
}

/// Runs `work` at most once per `(consumer, event_id)`: the
/// `processed_events` row commits in the same transaction as `work`'s writes.
/// Returns `Ok(false)` for an already-processed event.
pub async fn process_once<F, Fut>(
    pool: &PgPool,
    consumer: &str,
    event_id: Uuid,
    work: F,
) -> anyhow::Result<bool>
where
    F: FnOnce(Db) -> Fut,
    Fut: Future<Output = anyhow::Result<()>>,
{
    let mut tx = pool.begin().await?;

    let claimed = sqlx::query(
        "INSERT INTO processed_events (consumer, event_id) VALUES ($1, $2)
         ON CONFLICT DO NOTHING",
    )
    .bind(consumer)
    .bind(event_id)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;

    if !claimed {
        tx.rollback().await?;
        return Ok(false);
    }

    let shared: SharedTx = Arc::new(Mutex::new(tx));
    work(Db::Tx(shared.clone())).await?;

    let tx = Arc::try_unwrap(shared)
        .map_err(|_| anyhow::anyhow!("transaction handle still in use after work completed"))?
        .into_inner();
    tx.commit().await?;
    Ok(true)
}

/// The date of `at` in the user's timezone (UTC if the user is missing).
pub async fn user_local_date(
    db: &Db,
    user_id: Uuid,
    at: chrono::DateTime<chrono::Utc>,
) -> anyhow::Result<chrono::NaiveDate> {
    let date: Option<chrono::NaiveDate> = sqlx::query_scalar(
        "SELECT ($2::timestamptz AT TIME ZONE timezone)::date FROM users WHERE id = $1",
    )
    .bind(user_id)
    .bind(at)
    .fetch_optional(&mut *db.conn().await?)
    .await?;
    Ok(date.unwrap_or_else(|| at.date_naive()))
}
