//! Event consumer and `notify`: what gets stored and pushed, against a
//! throwaway database (`sqlx::test`).

mod common;

use feat_notifications::application::notify::{notify, NewNotification, Notified};
use feat_notifications::consumers::NotificationsConsumer;
use feat_notifications::domain::NotificationKind;
use persistence::Db;
use sqlx::PgPool;
use uuid::Uuid;

use common::{queued_pushes, stored, user};

fn consumer(pool: &PgPool) -> NotificationsConsumer {
    NotificationsConsumer { pool: pool.clone() }
}

async fn set_pref(pool: &PgPool, user_id: Uuid, category: &str, in_app: bool, push: bool) {
    sqlx::query(
        "INSERT INTO notification_preferences (user_id, category, in_app, push) VALUES ($1, $2, $3, $4)",
    )
    .bind(user_id)
    .bind(category)
    .bind(in_app)
    .bind(push)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrations = "../../../migrations")]
async fn push_carries_the_stored_notification(pool: PgPool) {
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);

    consumer(&pool)
        .friend_accepted(Uuid::new_v4(), ada, ben, true)
        .await
        .unwrap();

    let pushes = queued_pushes(&pool).await;
    assert_eq!(pushes.len(), 1);
    let cmd = &pushes[0].payload;
    assert_eq!(cmd.user_id, ada);
    assert_eq!(cmd.message.title, "Invite accepted");
    assert_eq!(cmd.message.data["kind"], "friend_accepted");
    assert_eq!(
        cmd.message.data["notificationId"],
        stored(&pool, ada).await[0].0.to_string()
    );
    assert_eq!(cmd.message.data["actorId"], ben.to_string());
    assert_eq!(cmd.message.data["viaInvite"], "true");
}

#[sqlx::test(migrations = "../../../migrations")]
async fn kind_matches_the_notifications_list(pool: PgPool) {
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);

    consumer(&pool)
        .friend_requested(Uuid::new_v4(), ada, ben)
        .await
        .unwrap();

    let cmd = &queued_pushes(&pool).await[0].payload;
    assert_eq!(
        cmd.message.data["kind"], "friend_request",
        "the stored type, not the event name"
    );
    assert_eq!(cmd.message.data["actorId"], ada.to_string());
    assert_eq!(stored(&pool, ben).await[0].1, "friend_request");
}

#[sqlx::test(migrations = "../../../migrations")]
async fn book_pushes_carry_the_book_id(pool: PgPool) {
    let ada = user(&pool, "ada").await;
    let book = Uuid::new_v4();
    sqlx::query("INSERT INTO books (id, title) VALUES ($1, 'Dune')")
        .bind(book)
        .execute(&pool)
        .await
        .unwrap();

    consumer(&pool)
        .import_completed(Uuid::new_v4(), ada, book, "Dune".into(), None)
        .await
        .unwrap();

    let cmd = &queued_pushes(&pool).await[0].payload;
    assert_eq!(cmd.message.data["kind"], "import_complete");
    assert_eq!(cmd.message.data["bookId"], book.to_string());
    assert!(!cmd.message.data.contains_key("actorId"));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_replayed_event_notifies_once(pool: PgPool) {
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);
    let c = consumer(&pool);
    let event = Uuid::new_v4();

    assert!(c.friend_requested(event, ada, ben).await.unwrap());
    assert!(!c.friend_requested(event, ada, ben).await.unwrap());

    assert_eq!(stored(&pool, ben).await.len(), 1);
    assert_eq!(queued_pushes(&pool).await.len(), 1);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn push_off_keeps_the_inbox_entry(pool: PgPool) {
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);
    set_pref(&pool, ben, "social", true, false).await;

    consumer(&pool)
        .friend_requested(Uuid::new_v4(), ada, ben)
        .await
        .unwrap();

    assert_eq!(stored(&pool, ben).await.len(), 1);
    assert!(queued_pushes(&pool).await.is_empty());
}

#[sqlx::test(migrations = "../../../migrations")]
async fn inbox_off_still_pushes_without_an_id(pool: PgPool) {
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);
    set_pref(&pool, ben, "social", false, true).await;

    consumer(&pool)
        .friend_requested(Uuid::new_v4(), ada, ben)
        .await
        .unwrap();

    assert!(stored(&pool, ben).await.is_empty());
    let cmd = &queued_pushes(&pool).await[0].payload;
    assert_eq!(cmd.message.data["kind"], "friend_request");
    assert!(!cmd.message.data.contains_key("notificationId"));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_muted_category_does_nothing_and_others_still_work(pool: PgPool) {
    let ada = user(&pool, "ada").await;
    set_pref(&pool, ada, "achievements", false, false).await;
    let db = Db::from(pool.clone());

    let muted = notify(
        &db,
        NewNotification::new(ada, NotificationKind::AchievementUnlocked, "t", "b"),
    )
    .await
    .unwrap();
    assert_eq!(muted, Notified::Muted);

    let library = notify(
        &db,
        NewNotification::new(ada, NotificationKind::ImportComplete, "t", "b"),
    )
    .await
    .unwrap();
    assert!(matches!(
        library,
        Notified::Delivered {
            stored: Some(_),
            push_queued: true
        }
    ));
    assert_eq!(stored(&pool, ada).await.len(), 1);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn dedupe_key_is_per_user(pool: PgPool) {
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);
    let db = Db::from(pool.clone());
    let n = |u| {
        NewNotification::new(u, NotificationKind::PlanDayDue, "t", "b").dedupe_key("plan:1:day:3")
    };

    assert!(matches!(
        notify(&db, n(ada)).await.unwrap(),
        Notified::Delivered { .. }
    ));
    assert_eq!(notify(&db, n(ada)).await.unwrap(), Notified::Duplicate);
    assert!(matches!(
        notify(&db, n(ben)).await.unwrap(),
        Notified::Delivered { .. }
    ));
    assert_eq!(queued_pushes(&pool).await.len(), 2);
}
