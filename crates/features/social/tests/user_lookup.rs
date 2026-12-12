//! Finding users by handle, against a throwaway database (`sqlx::test`).

use feat_social::adapters::repository::PgSocialRepository;
use feat_social::application::ports::SocialRepository;
use feat_social::domain::{FriendshipStatus, Relationship};
use sqlx::PgPool;
use uuid::Uuid;

async fn user(pool: &PgPool, handle: &str, visibility: &str) -> Uuid {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (id, handle) VALUES (gen_random_uuid(), $1) RETURNING id",
    )
    .bind(handle)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_profiles (user_id, visibility) VALUES ($1, $2::profile_visibility)",
    )
    .bind(id)
    .bind(visibility)
    .execute(pool)
    .await
    .unwrap();
    id
}

async fn relationship(pool: &PgPool, viewer: Uuid, handle: &str) -> Option<Relationship> {
    PgSocialRepository::new(pool.clone())
        .find_user_card(viewer, handle)
        .await
        .unwrap()
        .map(|c| c.relationship)
}

#[sqlx::test(migrations = "../../../migrations")]
async fn private_profiles_can_still_be_found(pool: PgPool) {
    let me = user(&pool, "me_000001", "public").await;
    let hidden = user(&pool, "ada_3f9a1c", "private").await;

    let card = PgSocialRepository::new(pool.clone())
        .find_user_card(me, "ada_3f9a1c")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(card.user_id, hidden);
    assert_eq!(card.relationship, Relationship::None);
    assert_eq!(card.friendship_id, None);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn exact_match_only_and_case_insensitive(pool: PgPool) {
    let me = user(&pool, "me_000001", "public").await;
    user(&pool, "ada_3f9a1c", "friends").await;

    assert_eq!(
        relationship(&pool, me, "ADA_3F9A1C").await,
        Some(Relationship::None)
    );
    assert_eq!(
        relationship(&pool, me, "ada").await,
        None,
        "no prefix matches"
    );
    assert_eq!(relationship(&pool, me, "ada%").await, None);
    assert_eq!(relationship(&pool, me, "nobody").await, None);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn relationship_reflects_the_friendship(pool: PgPool) {
    let repo = PgSocialRepository::new(pool.clone());
    let me = user(&pool, "me_000001", "public").await;
    let (out, inc, fri) = (
        user(&pool, "out_000001", "friends").await,
        user(&pool, "inc_000001", "friends").await,
        user(&pool, "fri_000001", "friends").await,
    );
    repo.send_friend_request(me, out, None).await.unwrap();
    repo.send_friend_request(inc, me, None).await.unwrap();
    let f = repo.send_friend_request(fri, me, None).await.unwrap();
    repo.respond_to_friend_request(f.id, me, FriendshipStatus::Accepted)
        .await
        .unwrap();

    assert_eq!(
        relationship(&pool, me, "me_000001").await,
        Some(Relationship::SelfUser)
    );
    assert_eq!(
        relationship(&pool, me, "out_000001").await,
        Some(Relationship::Outgoing)
    );
    assert_eq!(
        relationship(&pool, me, "inc_000001").await,
        Some(Relationship::Incoming)
    );
    assert_eq!(
        relationship(&pool, me, "fri_000001").await,
        Some(Relationship::Friends)
    );
    assert_eq!(
        relationship(&pool, out, "me_000001").await,
        Some(Relationship::Incoming)
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn blocked_and_inactive_users_are_hidden(pool: PgPool) {
    let repo = PgSocialRepository::new(pool.clone());
    let me = user(&pool, "me_000001", "public").await;
    let blocker = user(&pool, "blk_000001", "public").await;
    let gone = user(&pool, "gone_00001", "public").await;
    let f = repo.send_friend_request(me, blocker, None).await.unwrap();
    repo.respond_to_friend_request(f.id, blocker, FriendshipStatus::Blocked)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET status = 'deactivated' WHERE id = $1")
        .bind(gone)
        .execute(&pool)
        .await
        .unwrap();

    assert_eq!(
        relationship(&pool, me, "blk_000001").await,
        None,
        "they blocked me"
    );
    assert_eq!(
        relationship(&pool, blocker, "me_000001").await,
        None,
        "both directions"
    );
    assert_eq!(relationship(&pool, me, "gone_00001").await, None);
}
