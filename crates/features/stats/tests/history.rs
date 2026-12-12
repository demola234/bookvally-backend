//! Stats computed from source data, against a throwaway database (`sqlx::test`).

use feat_stats::adapters::repository::PgStatsRepository;
use feat_stats::application::ports::StatsRepository;
use rust_decimal::Decimal;
use sqlx::PgPool;
use uuid::Uuid;

async fn user(pool: &PgPool, tz: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO users (id, handle, timezone) VALUES (gen_random_uuid(), left(gen_random_uuid()::text, 12), $1) RETURNING id",
    )
    .bind(tz)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A book on the shelf; returns the library item.
async fn shelf(
    pool: &PgPool,
    user: Uuid,
    genre: &str,
    status: &str,
    total_pages: Option<i32>,
) -> Uuid {
    sqlx::query_scalar(
        "WITH b AS (INSERT INTO books (id, title, genre, total_pages)
                    VALUES (gen_random_uuid(), 'B', $2, $4) RETURNING id)
         INSERT INTO library_items (user_id, book_id, status, finished_at)
         SELECT $1, id, $3::library_status, CASE WHEN $3 = 'finished' THEN now() END FROM b
         RETURNING id",
    )
    .bind(user)
    .bind(genre)
    .bind(status)
    .bind(total_pages)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn session(pool: &PgPool, user: Uuid, item: Uuid, days_ago: i32, pages: i32, minutes: i32) {
    sqlx::query(
        "INSERT INTO reading_sessions (user_id, library_item_id, mode, started_at, ended_at, pages_read, minutes)
         VALUES ($1, $2, 'read', now() - make_interval(days => $3, mins => $5), now() - make_interval(days => $3), $4, $5)",
    )
    .bind(user)
    .bind(item)
    .bind(days_ago)
    .bind(pages)
    .bind(minutes)
    .execute(pool)
    .await
    .unwrap();
}

async fn xp(pool: &PgPool, user: Uuid, amount: i32, days_ago: i32) {
    sqlx::query(
        "INSERT INTO xp_events (user_id, amount, source, created_at)
         VALUES ($1, $2, 'reading_minutes', now() - make_interval(days => $3))",
    )
    .bind(user)
    .bind(amount)
    .bind(days_ago)
    .execute(pool)
    .await
    .unwrap();
}

fn repo(pool: &PgPool) -> PgStatsRepository {
    PgStatsRepository::new(pool.clone())
}

#[sqlx::test(migrations = "../../../migrations")]
async fn weeks_and_months_include_books_and_xp(pool: PgPool) {
    let u = user(&pool, "UTC").await;
    shelf(&pool, u, "Sci-Fi", "finished", None).await;
    shelf(&pool, u, "Sci-Fi", "finished", None).await;
    xp(&pool, u, 30, 0).await;
    xp(&pool, u, 12, 0).await;
    xp(&pool, u, 99, 400).await; // long ago

    let weeks = repo(&pool).get_weekly_history(u, 4).await.unwrap();
    assert_eq!(weeks.len(), 4, "a row per week, empty ones too");
    assert!(weeks[0].week_start > weeks[1].week_start, "newest first");
    assert_eq!((weeks[0].books_finished, weeks[0].xp_earned), (2, 42));
    assert!(weeks[1..]
        .iter()
        .all(|w| w.books_finished == 0 && w.xp_earned == 0));

    let months = repo(&pool).get_monthly_history(u, 3).await.unwrap();
    assert_eq!(months.len(), 3);
    assert_eq!((months[0].books_finished, months[0].xp_earned), (2, 42));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn weeks_follow_the_users_timezone(pool: PgPool) {
    // Same instant, different local weeks only if it's a different local date
    // across a week boundary; checking the current week starts on a local Monday.
    let u = user(&pool, "Pacific/Kiritimati").await; // UTC+14
    let week = repo(&pool)
        .get_weekly_history(u, 1)
        .await
        .unwrap()
        .remove(0);
    let local_monday: chrono::NaiveDate = sqlx::query_scalar(
        "SELECT date_trunc('week', (now() AT TIME ZONE 'Pacific/Kiritimati'))::date",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(week.week_start, local_monday);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn genre_breakdown_from_shelf_and_sessions(pool: PgPool) {
    let u = user(&pool, "UTC").await;
    let a = shelf(&pool, u, "Sci-Fi", "finished", None).await;
    shelf(&pool, u, " sci-fi ", "finished", None).await;
    let b = shelf(&pool, u, "History", "reading", None).await;
    shelf(&pool, u, "Poetry", "queued", None).await; // never read: left out
    shelf(&pool, u, "", "finished", None).await; // no genre: left out
    session(&pool, u, a, 1, 10, 30).await;
    session(&pool, u, b, 1, 10, 45).await;

    let genres = repo(&pool).get_dashboard(u).await.unwrap().genre_breakdown;
    let got: Vec<_> = genres
        .iter()
        .map(|g| (g.genre.to_lowercase(), g.books_read, g.minutes))
        .collect();
    assert_eq!(
        got,
        vec![
            ("history".into(), 0, Decimal::from(45)),
            ("sci-fi".into(), 2, Decimal::from(30)),
        ]
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn book_pace_from_sessions(pool: PgPool) {
    let u = user(&pool, "UTC").await;
    let item = shelf(&pool, u, "Sci-Fi", "reading", Some(300)).await;
    sqlx::query("UPDATE library_items SET current_page = 100 WHERE id = $1")
        .bind(item)
        .execute(&pool)
        .await
        .unwrap();
    session(&pool, u, item, 4, 60, 60).await;
    session(&pool, u, item, 1, 40, 40).await;

    let pace = repo(&pool).get_book_pace(u, item).await.unwrap().unwrap();
    assert_eq!(pace.avg_pages_per_day, Some(Decimal::from(20)));
    assert!(pace.projected_finish_on.is_some());

    let other = user(&pool, "UTC").await;
    assert!(
        repo(&pool)
            .get_book_pace(other, item)
            .await
            .unwrap()
            .is_none(),
        "not their book"
    );
}
