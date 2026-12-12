//! Inbox paging, badges and preferences, against a throwaway database
//! (`sqlx::test`).

mod common;

use chrono::{DateTime, Duration, NaiveTime, Utc};
use feat_notifications::adapters::repository::PgNotificationRepository;
use feat_notifications::application::ports::{ListQuery, NotificationRepository, PreferenceChange};
use feat_notifications::domain::{Category, QuietHours};
use sqlx::PgPool;
use uuid::Uuid;

use common::user;

/// Inserts a notification `mins_ago` minutes old; returns its id.
async fn add(pool: &PgPool, user_id: Uuid, kind: &str, mins_ago: i64) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO notifications (user_id, type, created_at)
         VALUES ($1, $2::text::notification_type, now() - make_interval(mins => $3::int))
         RETURNING id",
    )
    .bind(user_id)
    .bind(kind)
    .bind(mins_ago as i32)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn page(limit: i64) -> ListQuery {
    ListQuery {
        limit,
        ..ListQuery::default()
    }
}

#[sqlx::test(migrations = "../../../migrations")]
async fn pages_cover_everything_once_even_as_new_ones_arrive(pool: PgPool) {
    let ada = user(&pool, "ada").await;
    let other = user(&pool, "other").await;
    let mut ids = Vec::new();
    for m in 0..7 {
        ids.push(add(&pool, ada, "friend_request", m).await);
    }
    add(&pool, other, "friend_request", 0).await;
    let repo = PgNotificationRepository::new(pool.clone());

    let first = repo.list(ada, &page(3)).await.unwrap();
    assert_eq!(first.iter().map(|n| n.id).collect::<Vec<_>>(), ids[..3]);

    // Arrives while the user scrolls: must not shift later pages.
    add(&pool, ada, "friend_request", 0).await;

    let mut seen: Vec<Uuid> = first.iter().map(|n| n.id).collect();
    let mut last = first.last().unwrap().clone();
    loop {
        let next = repo
            .list(
                ada,
                &ListQuery {
                    before: Some((last.created_at, last.id)),
                    ..page(3)
                },
            )
            .await
            .unwrap();
        let Some(l) = next.last() else { break };
        last = l.clone();
        seen.extend(next.iter().map(|n| n.id));
    }
    assert_eq!(seen, ids, "newest first, no gaps or repeats");
}

#[sqlx::test(migrations = "../../../migrations")]
async fn same_timestamp_ties_break_on_id(pool: PgPool) {
    let ada = user(&pool, "ada").await;
    let at: DateTime<Utc> = Utc::now();
    for _ in 0..4 {
        sqlx::query(
            "INSERT INTO notifications (user_id, type, created_at) VALUES ($1, 'friend_request', $2)",
        )
        .bind(ada)
        .bind(at)
        .execute(&pool)
        .await
        .unwrap();
    }
    let repo = PgNotificationRepository::new(pool.clone());

    let a = repo.list(ada, &page(2)).await.unwrap();
    let l = a.last().unwrap();
    let b = repo
        .list(
            ada,
            &ListQuery {
                before: Some((l.created_at, l.id)),
                ..page(2)
            },
        )
        .await
        .unwrap();
    let mut all: Vec<Uuid> = a.iter().chain(&b).map(|n| n.id).collect();
    assert_eq!(all.len(), 4);
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 4);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn filters_by_category_and_unread(pool: PgPool) {
    let ada = user(&pool, "ada").await;
    let social = add(&pool, ada, "friend_request", 3).await;
    let read_social = add(&pool, ada, "friend_accepted", 2).await;
    add(&pool, ada, "achievement_unlocked", 1).await;
    let repo = PgNotificationRepository::new(pool.clone());
    repo.mark_read(read_social, ada).await.unwrap();

    let q = ListQuery {
        category: Some(Category::Social),
        ..page(10)
    };
    let ids: Vec<Uuid> = repo
        .list(ada, &q)
        .await
        .unwrap()
        .iter()
        .map(|n| n.id)
        .collect();
    assert_eq!(ids, vec![read_social, social]);

    let unread = ListQuery {
        unread_only: true,
        ..q
    };
    let ids: Vec<Uuid> = repo
        .list(ada, &unread)
        .await
        .unwrap()
        .iter()
        .map(|n| n.id)
        .collect();
    assert_eq!(ids, vec![social]);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn seen_clears_the_badge_but_not_unread(pool: PgPool) {
    let ada = user(&pool, "ada").await;
    let a = add(&pool, ada, "friend_request", 5).await;
    add(&pool, ada, "friend_request", 4).await;
    let repo = PgNotificationRepository::new(pool.clone());
    assert_eq!(repo.counts(ada).await.unwrap(), (2, 2));

    repo.mark_seen(ada, Utc::now()).await.unwrap();
    assert_eq!(repo.counts(ada).await.unwrap(), (2, 0));

    // Arrives after the inbox was opened.
    add(&pool, ada, "friend_request", 0).await;
    assert_eq!(repo.counts(ada).await.unwrap(), (3, 1));

    assert!(repo.mark_read(a, ada).await.unwrap());
    assert!(repo.mark_read(a, ada).await.unwrap(), "idempotent");
    assert_eq!(repo.counts(ada).await.unwrap(), (2, 1));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn read_all_leaves_newer_ones_unread(pool: PgPool) {
    let ada = user(&pool, "ada").await;
    add(&pool, ada, "friend_request", 10).await;
    add(&pool, ada, "friend_request", 5).await;
    add(&pool, ada, "friend_request", 0).await;
    let repo = PgNotificationRepository::new(pool.clone());

    let n = repo
        .mark_all_read(ada, Utc::now() - Duration::minutes(2))
        .await
        .unwrap();
    assert_eq!(n, 2);
    assert_eq!(repo.counts(ada).await.unwrap(), (1, 1));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn users_only_touch_their_own(pool: PgPool) {
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);
    let theirs = add(&pool, ben, "friend_request", 0).await;
    let repo = PgNotificationRepository::new(pool.clone());

    assert!(!repo.mark_read(theirs, ada).await.unwrap());
    assert!(!repo.delete(theirs, ada).await.unwrap());
    assert_eq!(repo.counts(ben).await.unwrap(), (1, 1));

    assert!(repo.delete(theirs, ben).await.unwrap());
    assert_eq!(repo.counts(ben).await.unwrap(), (0, 0));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn settings_default_on_and_update_partially(pool: PgPool) {
    let ada = user(&pool, "ada").await;
    let repo = PgNotificationRepository::new(pool.clone());

    let s = repo.settings(ada).await.unwrap();
    assert_eq!(s.categories.len(), Category::ALL.len());
    assert!(s.categories.iter().all(|c| c.in_app && c.push));
    assert_eq!(s.quiet_hours, None);

    let t = |h| NaiveTime::from_hms_opt(h, 0, 0).unwrap();
    let quiet = QuietHours::new(t(22), t(7)).unwrap();
    repo.update_settings(
        ada,
        &[PreferenceChange {
            category: Category::Social,
            in_app: None,
            push: Some(false),
        }],
        Some(Some(quiet)),
    )
    .await
    .unwrap();
    // A second change to the same category keeps the first one's flag.
    let s = repo
        .update_settings(
            ada,
            &[PreferenceChange {
                category: Category::Social,
                in_app: Some(false),
                push: None,
            }],
            None,
        )
        .await
        .unwrap();

    let social = s
        .categories
        .iter()
        .find(|c| c.category == Category::Social)
        .unwrap();
    assert!(!social.in_app && !social.push);
    assert_eq!(s.quiet_hours, Some(quiet), "left unchanged");

    let s = repo.update_settings(ada, &[], Some(None)).await.unwrap();
    assert_eq!(s.quiet_hours, None, "cleared");
}
