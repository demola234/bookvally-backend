//! What discover exposes, against a throwaway database (`sqlx::test`).

use feat_discover::adapters::repository::PgDiscoverRepository;
use feat_discover::application::ports::DiscoverRepository;
use sqlx::PgPool;
use uuid::Uuid;

async fn user(pool: &PgPool, handle: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO users (id, handle) VALUES (gen_random_uuid(), $1) RETURNING id")
        .bind(handle)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn book(pool: &PgPool, title: &str, public_domain: bool) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO books (id, title, is_public_domain) VALUES (gen_random_uuid(), $1, $2) RETURNING id",
    )
    .bind(title)
    .bind(public_domain)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Puts the book on the user's shelf; returns the library item.
async fn shelve(pool: &PgPool, user_id: Uuid, book_id: Uuid) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO library_items (id, user_id, book_id) VALUES (gen_random_uuid(), $1, $2) RETURNING id",
    )
    .bind(user_id)
    .bind(book_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn read_now(pool: &PgPool, user_id: Uuid, item: Uuid) {
    sqlx::query(
        "INSERT INTO reading_sessions (user_id, library_item_id, mode, started_at, ended_at, minutes)
         VALUES ($1, $2, 'read', now() - interval '5 minutes', now(), 5)",
    )
    .bind(user_id)
    .bind(item)
    .execute(pool)
    .await
    .unwrap();
}

async fn titles(repo: &PgDiscoverRepository, viewer: Uuid, q: &str) -> Vec<String> {
    repo.search_books(viewer, q, 50, 0)
        .await
        .unwrap()
        .into_iter()
        .map(|b| b.title)
        .collect()
}

#[sqlx::test(migrations = "../../../migrations")]
async fn search_shows_own_public_and_widely_shared_books_only(pool: PgPool) {
    let [alice, bob, carol, dave] = [
        user(&pool, "alice").await,
        user(&pool, "bob").await,
        user(&pool, "carol").await,
        user(&pool, "dave").await,
    ];
    let diary = book(&pool, "Alice Private Diary", false).await;
    shelve(&pool, alice, diary).await;
    let classic = book(&pool, "Pride and Prejudice", true).await;
    let shared = book(&pool, "Popular Novel", false).await;
    for u in [alice, bob, carol] {
        shelve(&pool, u, shared).await;
    }
    let two_readers = book(&pool, "Niche Novel", false).await;
    for u in [alice, bob] {
        shelve(&pool, u, two_readers).await;
    }
    let repo = PgDiscoverRepository::new(pool.clone());

    // The owner finds their own upload; nobody else does.
    assert_eq!(
        titles(&repo, alice, "diary").await,
        vec!["Alice Private Diary"]
    );
    assert!(titles(&repo, dave, "diary").await.is_empty());

    // Public domain and widely shared titles are discoverable by anyone.
    assert_eq!(
        titles(&repo, dave, "pride").await,
        vec!["Pride and Prejudice"]
    );
    assert_eq!(titles(&repo, dave, "popular").await, vec!["Popular Novel"]);

    // Two holders isn't enough for strangers; holders still see it.
    assert!(titles(&repo, dave, "niche").await.is_empty());
    assert_eq!(titles(&repo, bob, "niche").await, vec!["Niche Novel"]);
    let _ = classic;
}

#[sqlx::test(migrations = "../../../migrations")]
async fn wildcards_match_literally(pool: PgPool) {
    let viewer = user(&pool, "viewer").await;
    for title in ["100% Productive", "Plain Title", "snake_case Guide"] {
        book(&pool, title, true).await;
    }
    let repo = PgDiscoverRepository::new(pool.clone());

    assert_eq!(titles(&repo, viewer, "%").await, vec!["100% Productive"]);
    assert_eq!(titles(&repo, viewer, "_").await, vec!["snake_case Guide"]);
    assert_eq!(titles(&repo, viewer, "e_c").await, vec!["snake_case Guide"]);
    assert!(titles(&repo, viewer, "P%n").await.is_empty());
}

#[sqlx::test(migrations = "../../../migrations")]
async fn trending_needs_three_distinct_readers(pool: PgPool) {
    let users = [
        user(&pool, "u1").await,
        user(&pool, "u2").await,
        user(&pool, "u3").await,
    ];
    let solo = book(&pool, "Solo Read", false).await;
    let item = shelve(&pool, users[0], solo).await;
    for _ in 0..10 {
        read_now(&pool, users[0], item).await; // many sessions, one reader
    }
    let popular = book(&pool, "Group Read", false).await;
    for u in users {
        let item = shelve(&pool, u, popular).await;
        read_now(&pool, u, item).await;
    }
    let repo = PgDiscoverRepository::new(pool.clone());

    let trending: Vec<String> = repo
        .trending_books(24, 20)
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.title)
        .collect();
    assert_eq!(trending, vec!["Group Read"]);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn friends_now_respects_activity_sharing(pool: PgPool) {
    let me = user(&pool, "me").await;
    let sharer = user(&pool, "sharer").await;
    let private = user(&pool, "private").await;
    for f in [sharer, private] {
        sqlx::query("INSERT INTO friendships (requester_id, addressee_id, status) VALUES ($1, $2, 'accepted')")
            .bind(me)
            .bind(f)
            .execute(&pool)
            .await
            .unwrap();
    }
    sqlx::query("INSERT INTO user_settings (user_id, activity_sharing) VALUES ($1, false)")
        .bind(private)
        .execute(&pool)
        .await
        .unwrap();
    let b = book(&pool, "Shared Read", true).await;
    for f in [sharer, private] {
        let item = shelve(&pool, f, b).await;
        read_now(&pool, f, item).await;
    }
    let repo = PgDiscoverRepository::new(pool.clone());

    let who: Vec<Uuid> = repo
        .friends_reading_now(me, 30)
        .await
        .unwrap()
        .into_iter()
        .map(|f| f.user_id)
        .collect();
    assert_eq!(who, vec![sharer]);
}
