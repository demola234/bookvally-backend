//! Push dispatch: quiet hours, staleness, inactive users, against a throwaway
//! database (`sqlx::test`).

mod common;

use std::sync::Arc;

use chrono::{Duration, Utc};
use feat_notifications::application::dispatch::{Dispatch, PushDispatcher};
use feat_notifications::commands::PushRequested;
use feat_notifications::domain::PushMessage;
use sqlx::PgPool;
use uuid::Uuid;

use common::{user_in, Recorder};

fn command(user_id: Uuid) -> PushRequested {
    PushRequested {
        user_id,
        message: PushMessage {
            title: "Hi".into(),
            body: "there".into(),
            data: [("kind".to_string(), "friend_request".to_string())].into(),
            collapse_key: None,
        },
    }
}

fn dispatcher(pool: &PgPool) -> (PushDispatcher, Arc<Recorder>) {
    let rec = Arc::new(Recorder::default());
    (
        PushDispatcher {
            pool: pool.clone(),
            push: rec.clone(),
        },
        rec,
    )
}

/// Quiet hours from `from_h` to `to_h` hours relative to the user's local now.
async fn quiet_hours_around_now(pool: &PgPool, user_id: Uuid, from_h: i32, to_h: i32) {
    sqlx::query(
        "INSERT INTO notification_settings (user_id, quiet_hours_start, quiet_hours_end)
         SELECT $1,
                ((now() AT TIME ZONE u.timezone) + make_interval(hours => $2))::time,
                ((now() AT TIME ZONE u.timezone) + make_interval(hours => $3))::time
         FROM users u WHERE u.id = $1",
    )
    .bind(user_id)
    .bind(from_h)
    .bind(to_h)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrations = "../../../migrations")]
async fn sends_to_the_user(pool: PgPool) {
    let ada = user_in(&pool, "ada", "Africa/Lagos").await;
    let (d, rec) = dispatcher(&pool);

    let out = d.dispatch(Utc::now(), &command(ada)).await.unwrap();

    assert_eq!(out, Dispatch::Sent);
    assert_eq!(rec.sent(), vec![(ada, command(ada).message)]);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn drops_pushes_inside_quiet_hours_in_the_users_timezone(pool: PgPool) {
    let quiet = user_in(&pool, "quiet", "Asia/Tokyo").await;
    quiet_hours_around_now(&pool, quiet, -1, 1).await;
    let loud = user_in(&pool, "loud", "Asia/Tokyo").await;
    quiet_hours_around_now(&pool, loud, 2, 4).await;
    let (d, rec) = dispatcher(&pool);

    assert_eq!(
        d.dispatch(Utc::now(), &command(quiet)).await.unwrap(),
        Dispatch::QuietHours
    );
    assert_eq!(
        d.dispatch(Utc::now(), &command(loud)).await.unwrap(),
        Dispatch::Sent
    );
    assert_eq!(rec.sent().len(), 1);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn drops_stale_pushes(pool: PgPool) {
    let ada = user_in(&pool, "ada", "UTC").await;
    let (d, rec) = dispatcher(&pool);

    let out = d
        .dispatch(Utc::now() - Duration::hours(2), &command(ada))
        .await
        .unwrap();

    assert_eq!(out, Dispatch::Stale);
    assert!(rec.sent().is_empty());
}

#[sqlx::test(migrations = "../../../migrations")]
async fn skips_inactive_and_missing_users(pool: PgPool) {
    let gone = user_in(&pool, "gone", "UTC").await;
    sqlx::query("UPDATE users SET status = 'deactivated' WHERE id = $1")
        .bind(gone)
        .execute(&pool)
        .await
        .unwrap();
    let (d, rec) = dispatcher(&pool);

    assert_eq!(
        d.dispatch(Utc::now(), &command(gone)).await.unwrap(),
        Dispatch::Skipped
    );
    assert_eq!(
        d.dispatch(Utc::now(), &command(Uuid::new_v4()))
            .await
            .unwrap(),
        Dispatch::Skipped
    );
    assert!(rec.sent().is_empty());
}
