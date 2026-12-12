//! Accepting invites, against a throwaway database (`sqlx::test`).

use feat_social::adapters::repository::PgSocialRepository;
use feat_social::application::accept_invite::AcceptInvite;
use feat_social::application::ports::SocialRepository;
use feat_social::domain::{Friendship, FriendshipStatus, Invite, InviteChannel};
use kernel::AppError;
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

async fn invite(pool: &PgPool, inviter: Uuid) -> String {
    PgSocialRepository::new(pool.clone())
        .create_invite(inviter, InviteChannel::Link, None)
        .await
        .unwrap()
        .code
}

async fn accept(
    pool: &PgPool,
    caller: Uuid,
    code: &str,
) -> Result<(Invite, Option<Friendship>), AppError> {
    let code = code.to_string();
    persistence::transaction(pool, |db| async move {
        AcceptInvite {
            repository: PgSocialRepository::with_db(db.clone()),
            outbox: Outbox::new(db),
        }
        .execute(caller, &code)
        .await
    })
    .await
    .unwrap()
}

async fn friendships(pool: &PgPool) -> Vec<(Uuid, Uuid, String)> {
    sqlx::query_as("SELECT requester_id, addressee_id, status::text FROM friendships")
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn invite_events(pool: &PgPool) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM outbox_events
         WHERE event_type = 'friend.accepted' AND (payload->'payload'->>'via_invite')::boolean",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrations = "../../../migrations")]
async fn accepting_makes_inviter_and_caller_friends(pool: PgPool) {
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);
    let code = invite(&pool, ada).await;

    let (inv, friendship) = accept(&pool, ben, &code).await.unwrap();

    assert_eq!(inv.inviter_id, ada);
    assert_eq!(inv.accepted_by, Some(ben));
    assert_eq!(friendship.unwrap().status, FriendshipStatus::Accepted);
    assert_eq!(
        friendships(&pool).await,
        vec![(ada, ben, "accepted".into())]
    );
    assert_eq!(invite_events(&pool).await, 1, "inviter is notified");
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_code_works_once(pool: PgPool) {
    let (ada, ben, cy) = (
        user(&pool, "ada").await,
        user(&pool, "ben").await,
        user(&pool, "cy").await,
    );
    let code = invite(&pool, ada).await;
    accept(&pool, ben, &code).await.unwrap();

    assert!(matches!(
        accept(&pool, cy, &code).await,
        Err(AppError::NotFound(_))
    ));
    assert!(matches!(
        accept(&pool, cy, "no-such-code").await,
        Err(AppError::NotFound(_))
    ));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn own_invite_is_rejected_and_stays_usable(pool: PgPool) {
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);
    let code = invite(&pool, ada).await;

    assert!(matches!(
        accept(&pool, ada, &code).await,
        Err(AppError::UnprocessableEntity(_))
    ));
    assert!(
        accept(&pool, ben, &code).await.is_ok(),
        "still pending for someone else"
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn pending_or_declined_request_becomes_accepted(pool: PgPool) {
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);
    let repo = PgSocialRepository::new(pool.clone());
    // Ben had asked Ada (reverse direction), and Ada declined.
    let request = repo.send_friend_request(ben, ada, None).await.unwrap();
    repo.respond_to_friend_request(request.id, ada, FriendshipStatus::Declined)
        .await
        .unwrap();

    let code = invite(&pool, ada).await;
    let (_, friendship) = accept(&pool, ben, &code).await.unwrap();

    assert_eq!(
        friendship.unwrap().id,
        request.id,
        "reuses the existing row"
    );
    assert_eq!(
        friendships(&pool).await,
        vec![(ben, ada, "accepted".into())]
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn block_is_respected(pool: PgPool) {
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);
    let repo = PgSocialRepository::new(pool.clone());
    let request = repo.send_friend_request(ada, ben, None).await.unwrap();
    repo.respond_to_friend_request(request.id, ben, FriendshipStatus::Blocked)
        .await
        .unwrap();

    let code = invite(&pool, ada).await;
    let (inv, friendship) = accept(&pool, ben, &code).await.unwrap();

    assert_eq!(inv.status, "accepted");
    assert!(friendship.is_none());
    assert_eq!(friendships(&pool).await, vec![(ada, ben, "blocked".into())]);
    assert_eq!(invite_events(&pool).await, 0);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn already_friends_is_a_no_op(pool: PgPool) {
    let (ada, ben) = (user(&pool, "ada").await, user(&pool, "ben").await);
    let first = invite(&pool, ada).await;
    accept(&pool, ben, &first).await.unwrap();

    let second = invite(&pool, ada).await;
    let (_, friendship) = accept(&pool, ben, &second).await.unwrap();

    assert_eq!(friendship.unwrap().status, FriendshipStatus::Accepted);
    assert_eq!(friendships(&pool).await.len(), 1);
    assert_eq!(invite_events(&pool).await, 1, "no second notification");
}
