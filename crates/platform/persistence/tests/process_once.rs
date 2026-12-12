//! `process_once` guarantees, against a throwaway database (`sqlx::test`).

use persistence::{process_once, Db};
use sqlx::PgPool;
use uuid::Uuid;

async fn setup(pool: &PgPool) {
    sqlx::query("CREATE TABLE counter (n int NOT NULL)")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO counter VALUES (0)")
        .execute(pool)
        .await
        .unwrap();
}

async fn bump(db: Db) -> anyhow::Result<()> {
    sqlx::query("UPDATE counter SET n = n + 1")
        .execute(&mut *db.conn().await?)
        .await?;
    Ok(())
}

async fn count(pool: &PgPool) -> i32 {
    sqlx::query_scalar("SELECT n FROM counter")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../../migrations")]
async fn redelivered_event_is_applied_once(pool: PgPool) {
    setup(&pool).await;
    let event = Uuid::new_v4();

    assert!(process_once(&pool, "test", event, bump).await.unwrap());
    assert!(!process_once(&pool, "test", event, bump).await.unwrap());
    assert!(!process_once(&pool, "test", event, bump).await.unwrap());

    assert_eq!(count(&pool).await, 1);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn each_consumer_applies_the_event_independently(pool: PgPool) {
    setup(&pool).await;
    let event = Uuid::new_v4();

    assert!(process_once(&pool, "streaks", event, bump).await.unwrap());
    assert!(process_once(&pool, "stats", event, bump).await.unwrap());

    assert_eq!(count(&pool).await, 2);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn failure_rolls_back_writes_and_claim_so_retry_succeeds(pool: PgPool) {
    setup(&pool).await;
    let event = Uuid::new_v4();

    let failed = process_once(&pool, "test", event, |db| async move {
        bump(db).await?; // written inside the tx...
        anyhow::bail!("database hiccup") // ...then the handler fails
    })
    .await;
    assert!(failed.is_err());
    assert_eq!(count(&pool).await, 0, "partial write must be rolled back");

    assert!(
        process_once(&pool, "test", event, bump).await.unwrap(),
        "retry must not be treated as a duplicate"
    );
    assert_eq!(count(&pool).await, 1);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn several_repositories_share_one_transaction(pool: PgPool) {
    setup(&pool).await;
    let event = Uuid::new_v4();

    let failed = process_once(&pool, "test", event, |db| async move {
        bump(db.clone()).await?; // "repository A"
        bump(db.clone()).await?; // "repository B"
        anyhow::bail!("fails after both wrote")
    })
    .await;
    assert!(failed.is_err());
    assert_eq!(count(&pool).await, 0);
}
