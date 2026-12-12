//! Grouped notifications and retention, against a throwaway database
//! (`sqlx::test`).

mod common;

use feat_notifications::adapters::repository::PgNotificationRepository;
use feat_notifications::application::ports::{ListQuery, NotificationRepository};
use feat_notifications::consumers::NotificationsConsumer;
use feat_notifications::jobs::prune_notifications;
use sqlx::PgPool;
use uuid::Uuid;

use common::{queued_pushes, stored, user};

async fn book(pool: &PgPool, title: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO books (id, title) VALUES (gen_random_uuid(), $1) RETURNING id")
        .bind(title)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn befriend(pool: &PgPool, a: Uuid, b: Uuid) {
    sqlx::query(
        "INSERT INTO friendships (requester_id, addressee_id, status) VALUES ($1, $2, 'accepted')",
    )
    .bind(a)
    .bind(b)
    .execute(pool)
    .await
    .unwrap();
}

/// `reader` finishes `book_id`, as the `book.finished` consumer sees it.
async fn finish(pool: &PgPool, reader: Uuid, book_id: Uuid) {
    let item: Uuid = sqlx::query_scalar(
        "INSERT INTO library_items (user_id, book_id) VALUES ($1, $2) RETURNING id",
    )
    .bind(reader)
    .bind(book_id)
    .fetch_one(pool)
    .await
    .unwrap();
    NotificationsConsumer { pool: pool.clone() }
        .book_finished(Uuid::new_v4(), reader, item)
        .await
        .unwrap();
}

async fn inbox(pool: &PgPool, user_id: Uuid) -> Vec<feat_notifications::domain::Notification> {
    PgNotificationRepository::new(pool.clone())
        .list(
            user_id,
            &ListQuery {
                limit: 50,
                ..ListQuery::default()
            },
        )
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../../migrations")]
async fn friends_finishing_the_same_book_merge_into_one(pool: PgPool) {
    let me = user(&pool, "me").await;
    let (ada, ben, cy) = (
        user(&pool, "ada").await,
        user(&pool, "ben").await,
        user(&pool, "cy").await,
    );
    for f in [ada, ben, cy] {
        befriend(&pool, me, f).await;
    }
    let dune = book(&pool, "Dune").await;

    finish(&pool, ada, dune).await;
    finish(&pool, ben, dune).await;
    finish(&pool, cy, dune).await;

    let rows = inbox(&pool, me).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].actor_ids, vec![cy, ben, ada], "newest first");
    assert_eq!(rows[0].actor_id, Some(cy));

    let pushes: Vec<_> = queued_pushes(&pool)
        .await
        .into_iter()
        .filter(|p| p.payload.user_id == me)
        .map(|p| p.payload.message)
        .collect();
    assert_eq!(pushes.len(), 3, "each one still pushes");
    let id = rows[0].id.to_string();
    assert!(
        pushes
            .iter()
            .all(|m| m.collapse_key.as_deref() == Some(&id)),
        "and replaces the previous banner"
    );
    assert_eq!(pushes[0].title, "ada finished a book");
    let titles: Vec<&str> = pushes.iter().map(|m| m.title.as_str()).collect();
    assert!(
        titles.contains(&"ben and 1 other finished a book"),
        "{titles:?}"
    );
    assert!(
        titles.contains(&"cy and 2 others finished a book"),
        "{titles:?}"
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_merge_moves_it_to_the_top_and_badges_again(pool: PgPool) {
    let me = user(&pool, "me").await;
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);
    befriend(&pool, me, ada).await;
    befriend(&pool, ben, me).await;
    let (dune, emma) = (book(&pool, "Dune").await, book(&pool, "Emma").await);
    let repo = PgNotificationRepository::new(pool.clone());

    finish(&pool, ada, dune).await;
    finish(&pool, ada, emma).await;
    assert_eq!(
        inbox(&pool, me).await.len(),
        2,
        "different books don't merge"
    );

    repo.mark_seen(me, chrono::Utc::now()).await.unwrap();
    finish(&pool, ben, dune).await;

    let rows = inbox(&pool, me).await;
    assert_eq!(rows[0].book_id, Some(dune), "merged one is newest again");
    assert_eq!(rows[0].actor_ids.len(), 2);
    assert_eq!(repo.counts(me).await.unwrap(), (2, 1));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn once_read_the_next_one_starts_fresh(pool: PgPool) {
    let me = user(&pool, "me").await;
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);
    befriend(&pool, me, ada).await;
    befriend(&pool, me, ben).await;
    let dune = book(&pool, "Dune").await;
    let repo = PgNotificationRepository::new(pool.clone());

    finish(&pool, ada, dune).await;
    let first = stored(&pool, me).await[0].0;
    repo.mark_read(first, me).await.unwrap();
    finish(&pool, ben, dune).await;

    let rows = inbox(&pool, me).await;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].actor_ids, vec![ben]);
    assert_eq!(rows[1].id, first, "the read one is left as it was");
    assert_eq!(rows[1].actor_ids, vec![ada]);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn concurrent_merges_leave_one_notification(pool: PgPool) {
    let me = user(&pool, "me").await;
    let dune = book(&pool, "Dune").await;
    let mut friends = Vec::new();
    for i in 0..6 {
        let f = user(&pool, &format!("f{i}")).await;
        befriend(&pool, me, f).await;
        friends.push(f);
    }

    let tasks: Vec<_> = friends
        .iter()
        .map(|&f| {
            let pool = pool.clone();
            tokio::spawn(async move { finish(&pool, f, dune).await })
        })
        .collect();
    for t in tasks {
        t.await.unwrap();
    }

    let rows = inbox(&pool, me).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].actor_ids.len(), 6);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn retention_deletes_old_read_and_very_old_unread(pool: PgPool) {
    let ada = user(&pool, "ada").await;
    // (age in days, read?) -> kept?
    let cases = [
        (10, true, true),
        (89, true, true),
        (91, true, false),
        (91, false, true),
        (179, false, true),
        (181, false, false),
        (181, true, false),
    ];
    let mut ids = Vec::new();
    for (days, read, _) in cases {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO notifications (user_id, type, created_at, read_at)
             VALUES ($1, 'friend_request', now() - make_interval(days => $2),
                     CASE WHEN $3 THEN now() END)
             RETURNING id",
        )
        .bind(ada)
        .bind(days)
        .bind(read)
        .fetch_one(&pool)
        .await
        .unwrap();
        ids.push(id);
    }

    assert_eq!(prune_notifications(&pool).await.unwrap(), 3);

    let left: Vec<Uuid> = stored(&pool, ada).await.into_iter().map(|r| r.0).collect();
    for ((days, read, kept), id) in cases.iter().zip(&ids) {
        assert_eq!(left.contains(id), *kept, "{days} days, read {read}");
    }
    assert_eq!(prune_notifications(&pool).await.unwrap(), 0);
}
