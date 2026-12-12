//! Achievement progress, against a throwaway database (`sqlx::test`).

use std::collections::HashMap;

use feat_gamification::adapters::repository::PgGamificationRepository;
use feat_gamification::application::ports::GamificationRepository;
use feat_gamification::application::refresh_achievements::refresh_achievements;
use sqlx::PgPool;
use uuid::Uuid;

async fn user(pool: &PgPool) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO users (id, handle) VALUES (gen_random_uuid(), left(gen_random_uuid()::text, 12)) RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn exec(pool: &PgPool, sql: &str, user: Uuid) {
    sqlx::query(sql).bind(user).execute(pool).await.unwrap();
}

/// Adds `n` books in `status`, each in its own genre `g0`, `g1`, ...
async fn books(pool: &PgPool, user: Uuid, n: i32, status: &str) {
    sqlx::query(
        "WITH b AS (
            INSERT INTO books (id, title, genre)
            SELECT gen_random_uuid(), 'Book ' || i, 'G' || i FROM generate_series(0, $2 - 1) i
            RETURNING id
        )
        INSERT INTO library_items (user_id, book_id, status, finished_at)
        SELECT $1, id, $3::library_status, CASE WHEN $3 = 'finished' THEN now() END FROM b",
    )
    .bind(user)
    .bind(n)
    .bind(status)
    .execute(pool)
    .await
    .unwrap();
}

/// Refreshes in a transaction, like the app does; returns unlocked codes.
async fn refresh(pool: &PgPool, user: Uuid) -> Vec<String> {
    persistence::transaction(
        pool,
        |db| async move { refresh_achievements(&db, user).await },
    )
    .await
    .unwrap()
    .unwrap()
    .into_iter()
    .map(|a| a.code)
    .collect()
}

/// code -> (progress, unlocked)
async fn progress(pool: &PgPool, user: Uuid) -> HashMap<String, (i32, bool)> {
    PgGamificationRepository::new(pool.clone())
        .list_achievements(user)
        .await
        .unwrap()
        .into_iter()
        .map(|a| (a.code, (a.progress, a.unlocked_at.is_some())))
        .collect()
}

async fn unlock_events(pool: &PgPool) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM outbox_events WHERE event_type = 'achievement.unlocked'",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrations = "../../../migrations")]
async fn list_shows_the_whole_catalog_at_zero(pool: PgPool) {
    let u = user(&pool).await;
    let all = PgGamificationRepository::new(pool.clone())
        .list_achievements(u)
        .await
        .unwrap();
    let catalog: i64 = sqlx::query_scalar("SELECT count(*) FROM achievements")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(all.len() as i64, catalog);
    assert!(all
        .iter()
        .all(|a| a.progress == 0 && a.unlocked_at.is_none() && a.threshold > 0));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn every_metric_is_counted(pool: PgPool) {
    let (u, friend) = (user(&pool).await, user(&pool).await);
    books(&pool, u, 5, "finished").await; // 5 genres too
    books(&pool, u, 1, "queued").await; // neither finished nor read
    sqlx::query(
        "INSERT INTO friendships (requester_id, addressee_id, status) VALUES ($1, $2, 'accepted')",
    )
    .bind(friend)
    .bind(u)
    .execute(&pool)
    .await
    .unwrap();
    exec(
        &pool,
        "INSERT INTO highlights (library_item_id, user_id, color, locator_start, locator_end)
         SELECT id, user_id, 'yellow', 'a', 'b' FROM library_items WHERE user_id = $1",
        u,
    )
    .await;
    exec(
        &pool,
        "WITH p AS (INSERT INTO reading_plans (title, duration_days) VALUES ('P', 7) RETURNING id),
              g AS (INSERT INTO plan_groups (plan_id, owner_id) SELECT id, $1 FROM p RETURNING id, plan_id)
         INSERT INTO plan_subscriptions (user_id, plan_id, group_id, started_on, status)
         SELECT $1, plan_id, id, current_date, 'completed' FROM g",
        u,
    )
    .await;
    exec(
        &pool,
        "INSERT INTO streaks (user_id, current_length, longest_length) VALUES ($1, 2, 8)",
        u,
    )
    .await;
    exec(
        &pool,
        "INSERT INTO reading_sessions (user_id, library_item_id, mode, started_at, ended_at, pages_read, minutes)
         SELECT $1, id, m::session_mode, now() - interval '1 hour', now(), 40, 30
         FROM (SELECT id FROM library_items WHERE user_id = $1 LIMIT 1) li, unnest(array['read', 'listen']) m",
        u,
    )
    .await;

    let unlocked = refresh(&pool, u).await;
    let p = progress(&pool, u).await;

    assert_eq!(p["books_5"], (5, true));
    assert_eq!(p["books_25"], (5, false));
    assert_eq!(p["genres_5"], (5, true));
    assert_eq!(p["friends_5"], (1, false));
    assert_eq!(p["highlights_50"].0, 6);
    assert_eq!(p["plan_first"], (1, true));
    assert_eq!(p["plan_group"], (1, true));
    assert_eq!(p["streak_7"], (8, true), "longest streak, not current");
    assert_eq!(p["pages_10000"].0, 80);
    assert_eq!(p["listen_10h"].0, 30, "tts minutes only");
    let mut unlocked = unlocked;
    unlocked.sort();
    assert_eq!(
        unlocked,
        [
            "books_5",
            "genres_5",
            "plan_first",
            "plan_group",
            "streak_7"
        ]
    );
    assert_eq!(unlock_events(&pool).await, 5);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn unlocks_are_reported_once_and_progress_never_drops(pool: PgPool) {
    let u = user(&pool).await;
    books(&pool, u, 5, "finished").await;

    assert!(refresh(&pool, u).await.contains(&"books_5".to_string()));
    assert!(refresh(&pool, u).await.is_empty(), "nothing new");

    exec(&pool, "DELETE FROM library_items WHERE user_id = $1", u).await;
    refresh(&pool, u).await;
    assert_eq!(
        progress(&pool, u).await["books_5"],
        (5, true),
        "removing books keeps it"
    );
    assert_eq!(
        unlock_events(&pool).await,
        2,
        "books_5 and genres_5, once each"
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn concurrent_refreshes_unlock_once(pool: PgPool) {
    let u = user(&pool).await;
    books(&pool, u, 5, "finished").await;

    let tasks: Vec<_> = (0..4)
        .map(|_| {
            let pool = pool.clone();
            tokio::spawn(async move { refresh(&pool, u).await.len() })
        })
        .collect();
    let mut total = 0;
    for t in tasks {
        total += t.await.unwrap();
    }

    assert_eq!(
        total, 2,
        "books_5 and genres_5 reported by exactly one refresh"
    );
    assert_eq!(unlock_events(&pool).await, 2);
}
