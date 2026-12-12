//! Account lifecycle against a throwaway database (`sqlx::test`): sign-up
//! handle collisions, push device ownership and account deletion.

use chrono::Utc;
use feat_auth::adapters::PgAuthRepository;
use feat_auth::application::delete_account::DeleteAccount;
use feat_auth::application::ports::AuthRepository;
use feat_auth::domain::Device;
use feat_auth::events::{UserDeleted, USER_DELETED};
use kernel::{AppError, UserId};
use messaging::Outbox;
use sqlx::PgPool;
use uuid::Uuid;

async fn user(pool: &PgPool, handle: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO users (id, handle) VALUES (gen_random_uuid(), $1) RETURNING id")
        .bind(handle)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn count(pool: &PgPool, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

fn device(user: Uuid, token: &str) -> Device {
    Device {
        id: Uuid::new_v4(),
        user_id: UserId::from(user),
        platform: "ios".into(),
        device_name: None,
        push_token: Some(token.into()),
        app_version: None,
        last_seen_at: Some(Utc::now()),
    }
}

async fn delete(pool: &PgPool, user: Uuid) -> Result<UserDeleted, AppError> {
    persistence::transaction(pool, |db| async move {
        DeleteAccount {
            repository: PgAuthRepository::with_db(db.clone()),
            outbox: Outbox::new(db),
        }
        .execute(UserId::from(user))
        .await
    })
    .await
    .unwrap()
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_taken_handle_never_links_to_the_existing_account(pool: PgPool) {
    let repo = PgAuthRepository::new(pool.clone());
    let ada = user(&pool, "ada_123456").await;

    let linked = repo
        .upsert_oauth_user("google", "sub-new", None, "ada_123456")
        .await
        .unwrap();
    assert_eq!(linked, None, "caller must retry with another handle");
    assert_eq!(count(&pool, "SELECT count(*) FROM oauth_accounts").await, 0);

    let fresh = repo
        .upsert_oauth_user("google", "sub-new", None, "ada_654321")
        .await
        .unwrap()
        .unwrap();
    assert_ne!(*fresh.as_uuid(), ada);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_push_token_follows_the_account_signed_in_on_the_phone(pool: PgPool) {
    let repo = PgAuthRepository::new(pool.clone());
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);

    repo.upsert_device(&device(ada, "phone-1")).await.unwrap();
    repo.upsert_device(&device(ada, "tablet-1")).await.unwrap();
    repo.upsert_device(&device(ben, "phone-1")).await.unwrap();

    let owners: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT user_id, push_token FROM devices ORDER BY push_token")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        owners,
        vec![(ben, "phone-1".into()), (ada, "tablet-1".into())]
    );

    // Unregistering only touches the caller's own devices.
    assert!(!repo
        .delete_device_by_token(UserId::from(ada), "phone-1")
        .await
        .unwrap());
    assert!(repo
        .delete_device_by_token(UserId::from(ben), "phone-1")
        .await
        .unwrap());
    assert_eq!(count(&pool, "SELECT count(*) FROM devices").await, 1);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn deleting_an_account_removes_its_data_and_private_books(pool: PgPool) {
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);
    let avatar = format!("https://cdn.test/bucket/uploads/{}.jpg", Uuid::new_v4());
    sqlx::query("UPDATE users SET avatar_url = $2 WHERE id = $1")
        .bind(ada)
        .bind(&avatar)
        .execute(&pool)
        .await
        .unwrap();
    // Ada imported a book; she and Ben both shelved a shared catalog book.
    let imported: Uuid =
        sqlx::query_scalar("INSERT INTO books (title) VALUES ('Mine') RETURNING id")
            .fetch_one(&pool)
            .await
            .unwrap();
    let shared: Uuid = sqlx::query_scalar("INSERT INTO books (title) VALUES ('Dune') RETURNING id")
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO book_files (user_id, book_id, source, file_name, format, storage_key)
         VALUES ($1, $2, 'device', 'mine.epub', 'epub', 'books/ada/mine.epub')",
    )
    .bind(ada)
    .bind(imported)
    .execute(&pool)
    .await
    .unwrap();
    for (u, b) in [(ada, imported), (ada, shared), (ben, shared)] {
        sqlx::query("INSERT INTO library_items (user_id, book_id) VALUES ($1, $2)")
            .bind(u)
            .bind(b)
            .execute(&pool)
            .await
            .unwrap();
    }
    sqlx::query(
        "INSERT INTO friendships (requester_id, addressee_id, status) VALUES ($1, $2, 'accepted')",
    )
    .bind(ada)
    .bind(ben)
    .execute(&pool)
    .await
    .unwrap();

    let event = delete(&pool, ada).await.unwrap();

    assert_eq!(event.user_id, ada);
    let mut keys = event.storage_keys.clone();
    keys.sort();
    assert_eq!(keys[0], "books/ada/mine.epub");
    assert!(keys[1].starts_with("uploads/") && avatar.ends_with(&keys[1]));
    assert_eq!(
        count(&pool, "SELECT count(*) FROM users").await,
        1,
        "only Ben is left"
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM library_items").await,
        1,
        "Ben's shelf"
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM book_files").await, 0);
    assert_eq!(count(&pool, "SELECT count(*) FROM friendships").await, 0);
    let books: Vec<String> = sqlx::query_scalar("SELECT title FROM books")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(
        books,
        vec!["Dune".to_string()],
        "the import goes, Ben's book stays"
    );
    assert_eq!(
        count(
            &pool,
            &format!("SELECT count(*) FROM outbox_events WHERE event_type = '{USER_DELETED}'")
        )
        .await,
        1
    );

    assert!(matches!(
        delete(&pool, ada).await,
        Err(AppError::NotFound(_))
    ));
}
