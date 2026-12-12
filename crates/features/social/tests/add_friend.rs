//! Sending friend requests, against a throwaway database (`sqlx::test`).

use feat_social::adapters::repository::PgSocialRepository;
use feat_social::application::add_friend::AddFriend;
use feat_social::application::ports::SocialRepository;
use feat_social::domain::{Friendship, FriendshipStatus};
use kernel::AppError;
use sqlx::PgPool;
use uuid::Uuid;

async fn user(pool: &PgPool, handle: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO users (id, handle) VALUES (gen_random_uuid(), $1) RETURNING id")
        .bind(handle)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn add(pool: &PgPool, from: Uuid, to: Uuid) -> Result<Friendship, AppError> {
    AddFriend {
        repository: PgSocialRepository::new(pool.clone()),
    }
    .execute(from, to, None)
    .await
}

async fn respond(pool: &PgPool, f: &Friendship, status: FriendshipStatus) {
    PgSocialRepository::new(pool.clone())
        .respond_to_friend_request(f.id, f.addressee_id, status)
        .await
        .unwrap()
        .unwrap();
}

async fn rows(pool: &PgPool) -> Vec<(Uuid, Uuid, String)> {
    sqlx::query_as("SELECT requester_id, addressee_id, status::text FROM friendships")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../../migrations")]
async fn declined_request_can_be_sent_again(pool: PgPool) {
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);
    let first = add(&pool, ada, ben).await.unwrap();
    respond(&pool, &first, FriendshipStatus::Declined).await;

    let again = add(&pool, ada, ben).await.unwrap();

    assert_eq!(again.id, first.id, "the pair keeps one row");
    assert_eq!(again.status, FriendshipStatus::Pending);
    assert_eq!(again.responded_at, None);
    assert_eq!(rows(&pool).await, vec![(ada, ben, "pending".into())]);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn the_decliner_can_ask_the_other_way(pool: PgPool) {
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);
    let first = add(&pool, ada, ben).await.unwrap();
    respond(&pool, &first, FriendshipStatus::Declined).await;

    let reverse = add(&pool, ben, ada).await.unwrap();

    assert_eq!(reverse.id, first.id);
    assert_eq!((reverse.requester_id, reverse.addressee_id), (ben, ada));
    assert_eq!(rows(&pool).await, vec![(ben, ada, "pending".into())]);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn blocks_stop_requests_in_both_directions(pool: PgPool) {
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);
    let first = add(&pool, ada, ben).await.unwrap();
    respond(&pool, &first, FriendshipStatus::Blocked).await;

    assert!(matches!(
        add(&pool, ada, ben).await,
        Err(AppError::NotFound(_))
    ));
    assert!(matches!(
        add(&pool, ben, ada).await,
        Err(AppError::NotFound(_))
    ));
    assert_eq!(
        rows(&pool).await,
        vec![(ada, ben, "blocked".into())],
        "no second row"
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn pending_or_accepted_is_rejected(pool: PgPool) {
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);
    let first = add(&pool, ada, ben).await.unwrap();

    assert!(matches!(
        add(&pool, ada, ben).await,
        Err(AppError::UnprocessableEntity(_))
    ));
    assert!(matches!(
        add(&pool, ben, ada).await,
        Err(AppError::UnprocessableEntity(_))
    ));

    respond(&pool, &first, FriendshipStatus::Accepted).await;
    assert!(matches!(
        add(&pool, ben, ada).await,
        Err(AppError::UnprocessableEntity(_))
    ));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn unknown_or_inactive_users_are_not_found(pool: PgPool) {
    let (ada, gone) = (user(&pool, "ada").await, user(&pool, "gone").await);
    sqlx::query("UPDATE users SET status = 'deactivated' WHERE id = $1")
        .bind(gone)
        .execute(&pool)
        .await
        .unwrap();

    assert!(matches!(
        add(&pool, ada, Uuid::new_v4()).await,
        Err(AppError::NotFound(_))
    ));
    assert!(matches!(
        add(&pool, ada, gone).await,
        Err(AppError::NotFound(_))
    ));
    assert!(matches!(
        add(&pool, ada, ada).await,
        Err(AppError::UnprocessableEntity(_))
    ));
}
