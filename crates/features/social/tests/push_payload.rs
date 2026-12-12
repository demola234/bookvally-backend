//! What notification pushes carry, against a throwaway database (`sqlx::test`).

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use feat_social::application::ports::PushGateway;
use feat_social::consumers::NotificationsConsumer;
use feat_social::domain::PushMessage;
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Default)]
struct Recorder(Mutex<Vec<(Uuid, PushMessage)>>);

#[async_trait]
impl PushGateway for Recorder {
    async fn send(&self, user_id: Uuid, message: &PushMessage) -> anyhow::Result<()> {
        self.0.lock().unwrap().push((user_id, message.clone()));
        Ok(())
    }
}

async fn user(pool: &PgPool, handle: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO users (id, handle, display_name) VALUES (gen_random_uuid(), $1, $1) RETURNING id",
    )
    .bind(handle)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn consumer(pool: &PgPool) -> (NotificationsConsumer, Arc<Recorder>) {
    let rec = Arc::new(Recorder::default());
    let c = NotificationsConsumer {
        pool: pool.clone(),
        push: rec.clone(),
    };
    (c, rec)
}

async fn stored_id(pool: &PgPool, user_id: Uuid) -> Uuid {
    sqlx::query_scalar("SELECT id FROM notifications WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../../migrations")]
async fn push_carries_the_stored_notification(pool: PgPool) {
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);
    let (c, rec) = consumer(&pool);

    c.friend_accepted(Uuid::new_v4(), ada, ben, true)
        .await
        .unwrap();

    let sent = rec.0.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    let (to, msg) = &sent[0];
    assert_eq!(*to, ada);
    assert_eq!(msg.title, "Invite accepted");
    assert_eq!(msg.data["kind"], "friend_accepted");
    assert_eq!(
        msg.data["notificationId"],
        stored_id(&pool, ada).await.to_string()
    );
    assert_eq!(msg.data["actorId"], ben.to_string());
    assert_eq!(msg.data["viaInvite"], "true");
}

#[sqlx::test(migrations = "../../../migrations")]
async fn kind_matches_the_notifications_list(pool: PgPool) {
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);
    let (c, rec) = consumer(&pool);

    c.friend_requested(Uuid::new_v4(), ada, ben).await.unwrap();

    let (_, msg) = rec.0.lock().unwrap()[0].clone();
    assert_eq!(
        msg.data["kind"], "friend_request",
        "the stored type, not the event name"
    );
    assert_eq!(msg.data["actorId"], ada.to_string());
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
    let (c, rec) = consumer(&pool);

    c.import_completed(Uuid::new_v4(), ada, book, "Dune".into(), None)
        .await
        .unwrap();

    let (_, msg) = rec.0.lock().unwrap()[0].clone();
    assert_eq!(msg.data["kind"], "import_complete");
    assert_eq!(msg.data["bookId"], book.to_string());
    assert!(!msg.data.contains_key("actorId"));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_replayed_event_sends_nothing(pool: PgPool) {
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);
    let (c, rec) = consumer(&pool);
    let event = Uuid::new_v4();

    c.friend_requested(event, ada, ben).await.unwrap();
    c.friend_requested(event, ada, ben).await.unwrap();

    assert_eq!(rec.0.lock().unwrap().len(), 1);
}
