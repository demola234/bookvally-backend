//! Reminder delivery, against a throwaway database (`sqlx::test`).

mod common;

use feat_notifications::jobs::{claim_due_reminders, send_due_reminders};
use persistence::Db;
use sqlx::PgPool;
use uuid::Uuid;

use common::{queued_pushes, stored};

async fn user(pool: &PgPool, tz: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO users (id, handle, timezone) VALUES (gen_random_uuid(), left(gen_random_uuid()::text, 12), $1) RETURNING id",
    )
    .bind(tz)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A reminder `offset_min` minutes relative to the user's local now, on the
/// given weekdays (bitmask, Monday = 1).
async fn reminder(pool: &PgPool, user: Uuid, offset_min: i32, days: i16) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO reminders (user_id, time_local, days_of_week)
         SELECT $1, ((now() AT TIME ZONE u.timezone) + make_interval(mins => $2))::time, $3
         FROM users u WHERE u.id = $1
         RETURNING id",
    )
    .bind(user)
    .bind(offset_min)
    .bind(days)
    .fetch_one(pool)
    .await
    .unwrap()
}

const EVERY_DAY: i16 = 127;

async fn due_ids(pool: &PgPool) -> Vec<Uuid> {
    claim_due_reminders(&Db::from(pool.clone()))
        .await
        .unwrap()
        .into_iter()
        .map(|r| r.reminder_id)
        .collect()
}

/// Skips the test around local midnight, where "a few minutes ago" is yesterday.
async fn near_midnight(pool: &PgPool, tz: &str) -> bool {
    let mins: f64 = sqlx::query_scalar(
        "SELECT (EXTRACT(EPOCH FROM (now() AT TIME ZONE $1)::time) / 60)::float8",
    )
    .bind(tz)
    .fetch_one(pool)
    .await
    .unwrap();
    !(90.0..1380.0).contains(&mins)
}

#[sqlx::test(migrations = "../../../migrations")]
async fn due_reminder_fires_once_per_day(pool: PgPool) {
    let tz = "Africa/Lagos";
    if near_midnight(&pool, tz).await {
        return;
    }
    let u = user(&pool, tz).await;
    let r = reminder(&pool, u, -5, EVERY_DAY).await;

    assert_eq!(due_ids(&pool).await, vec![r]);
    assert!(due_ids(&pool).await.is_empty(), "already sent today");
}

#[sqlx::test(migrations = "../../../migrations")]
async fn timing_window_and_weekdays(pool: PgPool) {
    let tz = "America/Los_Angeles";
    if near_midnight(&pool, tz).await {
        return;
    }
    let u = user(&pool, tz).await;
    let _future = reminder(&pool, u, 10, EVERY_DAY).await;
    let _too_late = reminder(&pool, u, -61, EVERY_DAY).await;
    let today_bit: i16 = sqlx::query_scalar(
        "SELECT (1 << (EXTRACT(ISODOW FROM now() AT TIME ZONE $1)::int - 1))::smallint",
    )
    .bind(tz)
    .fetch_one(&pool)
    .await
    .unwrap();
    let _other_days = reminder(&pool, u, -5, EVERY_DAY & !today_bit).await;
    let today_only = reminder(&pool, u, -5, today_bit).await;

    assert_eq!(due_ids(&pool).await, vec![today_only]);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn skipped_when_disabled_inactive_or_already_read(pool: PgPool) {
    let tz = "UTC";
    if near_midnight(&pool, tz).await {
        return;
    }
    let (off, gone, read) = (
        user(&pool, tz).await,
        user(&pool, tz).await,
        user(&pool, tz).await,
    );
    let r = reminder(&pool, off, -5, EVERY_DAY).await;
    sqlx::query("UPDATE reminders SET enabled = false WHERE id = $1")
        .bind(r)
        .execute(&pool)
        .await
        .unwrap();
    reminder(&pool, gone, -5, EVERY_DAY).await;
    sqlx::query("UPDATE users SET status = 'deactivated' WHERE id = $1")
        .bind(gone)
        .execute(&pool)
        .await
        .unwrap();
    reminder(&pool, read, -5, EVERY_DAY).await;
    sqlx::query(
        "INSERT INTO streaks (user_id, current_length, last_extended_on)
         VALUES ($1, 3, (now() AT TIME ZONE 'UTC')::date)",
    )
    .bind(read)
    .execute(&pool)
    .await
    .unwrap();

    assert!(due_ids(&pool).await.is_empty());
}

#[sqlx::test(migrations = "../../../migrations")]
async fn push_mentions_the_streak_and_carries_the_reminder(pool: PgPool) {
    let tz = "Europe/London";
    if near_midnight(&pool, tz).await {
        return;
    }
    let u = user(&pool, tz).await;
    let r = reminder(&pool, u, -1, EVERY_DAY).await;
    sqlx::query(
        "INSERT INTO streaks (user_id, current_length, last_extended_on)
         VALUES ($1, 12, (now() AT TIME ZONE $2)::date - 1)",
    )
    .bind(u)
    .bind(tz)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(send_due_reminders(&pool).await.unwrap(), 1);

    let rows = stored(&pool, u).await;
    assert_eq!(rows.len(), 1, "reminders now land in the inbox");
    assert_eq!(rows[0].1, "reading_reminder");

    let pushes = queued_pushes(&pool).await;
    assert_eq!(pushes.len(), 1);
    let cmd = &pushes[0].payload;
    assert_eq!(cmd.user_id, u);
    assert!(
        cmd.message.body.contains("12-day streak"),
        "{}",
        cmd.message.body
    );
    assert_eq!(cmd.message.data["kind"], "reading_reminder");
    assert_eq!(cmd.message.data["reminderId"], r.to_string());
    assert_eq!(cmd.message.data["notificationId"], rows[0].0.to_string());
}

#[sqlx::test(migrations = "../../../migrations")]
async fn concurrent_sweeps_send_once(pool: PgPool) {
    let tz = "Asia/Tokyo";
    if near_midnight(&pool, tz).await {
        return;
    }
    for _ in 0..5 {
        let u = user(&pool, tz).await;
        reminder(&pool, u, -2, EVERY_DAY).await;
    }
    let tasks: Vec<_> = (0..4)
        .map(|_| {
            let pool = pool.clone();
            tokio::spawn(async move { claim_due_reminders(&Db::from(pool)).await.unwrap().len() })
        })
        .collect();
    let mut total = 0;
    for t in tasks {
        total += t.await.unwrap();
    }
    assert_eq!(total, 5);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_reminder_resent_the_same_day_is_not_duplicated(pool: PgPool) {
    let tz = "UTC";
    if near_midnight(&pool, tz).await {
        return;
    }
    let u = user(&pool, tz).await;
    reminder(&pool, u, -5, EVERY_DAY).await;
    assert_eq!(send_due_reminders(&pool).await.unwrap(), 1);

    // e.g. a reminder edited after it fired, so it's claimable again today.
    sqlx::query("UPDATE reminders SET last_sent_on = NULL")
        .execute(&pool)
        .await
        .unwrap();
    send_due_reminders(&pool).await.unwrap();

    assert_eq!(stored(&pool, u).await.len(), 1);
    assert_eq!(queued_pushes(&pool).await.len(), 1);
}
