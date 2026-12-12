//! `can_view_user` against a throwaway database (`sqlx::test`).

use persistence::{can_view_user, Db};
use sqlx::PgPool;
use uuid::Uuid;

async fn user(pool: &PgPool, handle: &str, visibility: Option<&str>) -> Uuid {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (id, handle) VALUES (gen_random_uuid(), $1) RETURNING id",
    )
    .bind(handle)
    .fetch_one(pool)
    .await
    .unwrap();
    if let Some(v) = visibility {
        sqlx::query(
            "INSERT INTO user_profiles (user_id, visibility) VALUES ($1, $2::profile_visibility)",
        )
        .bind(id)
        .bind(v)
        .execute(pool)
        .await
        .unwrap();
    }
    id
}

async fn relate(pool: &PgPool, a: Uuid, b: Uuid, status: &str) {
    sqlx::query("INSERT INTO friendships (requester_id, addressee_id, status) VALUES ($1, $2, $3::friendship_status)")
        .bind(a)
        .bind(b)
        .bind(status)
        .execute(pool)
        .await
        .unwrap();
}

async fn sees(pool: &PgPool, viewer: Uuid, owner: Uuid) -> bool {
    can_view_user(&Db::from(pool.clone()), viewer, owner)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../../migrations")]
async fn visibility_matrix(pool: PgPool) {
    let public = user(&pool, "pub", Some("public")).await;
    let friends_only = user(&pool, "fri", Some("friends")).await;
    let private = user(&pool, "pri", Some("private")).await;
    let no_profile = user(&pool, "nop", None).await; // defaults to friends-only
    let friend = user(&pool, "friend", Some("public")).await;
    let stranger = user(&pool, "stranger", Some("public")).await;
    let pending = user(&pool, "pending", Some("public")).await;

    for owner in [friends_only, private, no_profile, public] {
        relate(&pool, friend, owner, "accepted").await;
    }
    relate(&pool, pending, friends_only, "pending").await;

    // Anyone sees public; strangers see nothing else.
    assert!(sees(&pool, stranger, public).await);
    assert!(!sees(&pool, stranger, friends_only).await);
    assert!(!sees(&pool, stranger, private).await);
    assert!(
        !sees(&pool, stranger, no_profile).await,
        "no profile row = friends-only default"
    );

    // Accepted friends see friends-only, not private.
    assert!(sees(&pool, friend, friends_only).await);
    assert!(sees(&pool, friend, no_profile).await);
    assert!(!sees(&pool, friend, private).await);

    // A pending request isn't a friendship.
    assert!(!sees(&pool, pending, friends_only).await);

    // Everyone sees themselves.
    assert!(sees(&pool, private, private).await);

    // Nonexistent users look the same as hidden ones.
    assert!(!sees(&pool, stranger, Uuid::new_v4()).await);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn blocking_hides_even_public_profiles_both_ways(pool: PgPool) {
    let a = user(&pool, "a", Some("public")).await;
    let b = user(&pool, "b", Some("public")).await;
    relate(&pool, a, b, "blocked").await;

    assert!(!sees(&pool, a, b).await);
    assert!(!sees(&pool, b, a).await);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn inactive_accounts_are_hidden(pool: PgPool) {
    let viewer = user(&pool, "v", Some("public")).await;
    let gone = user(&pool, "gone", Some("public")).await;
    sqlx::query("UPDATE users SET status = 'deactivated' WHERE id = $1")
        .bind(gone)
        .execute(&pool)
        .await
        .unwrap();

    assert!(!sees(&pool, viewer, gone).await);
}
