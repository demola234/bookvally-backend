//! Idempotent session logging, against a throwaway database (`sqlx::test`).

use chrono::{Duration, Utc};
use feat_library::adapters::repository::PgLibraryRepository;
use feat_library::application::log_session::{LogSession, LogSessionInput};
use feat_library::domain::SessionMode;
use kernel::AppError;
use messaging::Outbox;
use sqlx::PgPool;
use uuid::Uuid;

/// A user with one book on their shelf; returns (user, library item).
async fn reader(pool: &PgPool, handle: &str) -> (Uuid, Uuid) {
    let user: Uuid = sqlx::query_scalar(
        "INSERT INTO users (id, handle) VALUES (gen_random_uuid(), $1) RETURNING id",
    )
    .bind(handle)
    .fetch_one(pool)
    .await
    .unwrap();
    let book: Uuid = sqlx::query_scalar(
        "INSERT INTO books (id, title) VALUES (gen_random_uuid(), 'Dune') RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let item: Uuid = sqlx::query_scalar(
        "INSERT INTO library_items (id, user_id, book_id) VALUES (gen_random_uuid(), $1, $2) RETURNING id",
    )
    .bind(user)
    .bind(book)
    .fetch_one(pool)
    .await
    .unwrap();
    (user, item)
}

fn input(client_session_id: Option<Uuid>, ended_ago: Duration) -> LogSessionInput {
    let ended_at = Utc::now() - ended_ago;
    LogSessionInput {
        client_session_id,
        mode: SessionMode::Text,
        voice_id: None,
        started_at: ended_at - Duration::minutes(30),
        ended_at,
        pages_read: 12,
        minutes: 30.0,
    }
}

async fn log(
    pool: &PgPool,
    user: Uuid,
    item: Uuid,
    input: LogSessionInput,
) -> Result<(Uuid, bool), AppError> {
    persistence::transaction(pool, |db| async move {
        LogSession {
            repository: PgLibraryRepository::with_db(db.clone()),
            outbox: Outbox::new(db),
        }
        .execute(item, user, input)
        .await
    })
    .await
    .unwrap()
}

async fn count(pool: &PgPool, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

const SESSIONS: &str = "SELECT count(*) FROM reading_sessions";
const EVENTS: &str =
    "SELECT count(*) FROM outbox_events WHERE event_type = 'reading_session.logged'";

#[sqlx::test(migrations = "../../../migrations")]
async fn a_retry_returns_the_original_and_counts_once(pool: PgPool) {
    let (user, item) = reader(&pool, "ada").await;
    let client_id = Uuid::new_v4();

    let (first, created) = log(
        &pool,
        user,
        item,
        input(Some(client_id), Duration::minutes(5)),
    )
    .await
    .unwrap();
    assert!(created);
    let (again, created_again) = log(
        &pool,
        user,
        item,
        input(Some(client_id), Duration::minutes(5)),
    )
    .await
    .unwrap();

    assert_eq!(again, first);
    assert!(!created_again);
    assert_eq!(count(&pool, SESSIONS).await, 1);
    assert_eq!(
        count(&pool, EVENTS).await,
        1,
        "XP and streak are counted once"
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn concurrent_retries_record_one_session(pool: PgPool) {
    let (user, item) = reader(&pool, "ada").await;
    let client_id = Uuid::new_v4();

    let tasks: Vec<_> = (0..5)
        .map(|_| {
            let pool = pool.clone();
            tokio::spawn(async move {
                log(
                    &pool,
                    user,
                    item,
                    input(Some(client_id), Duration::minutes(5)),
                )
                .await
            })
        })
        .collect();
    let mut results = Vec::new();
    for t in tasks {
        results.push(t.await.unwrap().unwrap());
    }

    let ids: std::collections::HashSet<_> = results.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids.len(), 1, "every retry gets the same id");
    assert_eq!(results.iter().filter(|(_, created)| *created).count(), 1);
    assert_eq!(count(&pool, SESSIONS).await, 1);
    assert_eq!(count(&pool, EVENTS).await, 1);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_late_retry_still_resolves_after_the_upload_window(pool: PgPool) {
    let (user, item) = reader(&pool, "ada").await;
    let client_id = Uuid::new_v4();
    let (first, _) = log(&pool, user, item, input(Some(client_id), Duration::days(6)))
        .await
        .unwrap();

    // The same session, retried after it fell outside the 7-day window.
    let late = log(&pool, user, item, input(Some(client_id), Duration::days(8))).await;
    assert_eq!(late.unwrap(), (first, false));

    // A genuinely new session that old is still rejected.
    let fresh = log(
        &pool,
        user,
        item,
        input(Some(Uuid::new_v4()), Duration::days(8)),
    )
    .await;
    assert!(matches!(fresh, Err(AppError::UnprocessableEntity(_))));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn without_a_client_id_each_call_records_a_session(pool: PgPool) {
    let (user, item) = reader(&pool, "ada").await;

    log(&pool, user, item, input(None, Duration::minutes(5)))
        .await
        .unwrap();
    log(&pool, user, item, input(None, Duration::minutes(5)))
        .await
        .unwrap();

    assert_eq!(count(&pool, SESSIONS).await, 2);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn client_ids_are_scoped_per_user(pool: PgPool) {
    let (ada, ada_item) = reader(&pool, "ada").await;
    let (ben, ben_item) = reader(&pool, "ben").await;
    let shared = Uuid::new_v4();

    let (a, _) = log(
        &pool,
        ada,
        ada_item,
        input(Some(shared), Duration::minutes(5)),
    )
    .await
    .unwrap();
    let (b, created) = log(
        &pool,
        ben,
        ben_item,
        input(Some(shared), Duration::minutes(5)),
    )
    .await
    .unwrap();

    assert_ne!(a, b);
    assert!(
        created,
        "another user's id can't replay or reveal a session"
    );
    assert_eq!(count(&pool, SESSIONS).await, 2);
}
