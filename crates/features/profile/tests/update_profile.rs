//! Editing the profile, against a throwaway database (`sqlx::test`).

use feat_profile::adapters::PgProfileRepository;
use feat_profile::application::ports::ProfileRepository;
use feat_profile::application::update_profile::{UpdateProfile, UpdateProfileInput};
use feat_profile::domain::profile::{Profile, ProfileVisibility};
use kernel::AppError;
use sqlx::PgPool;
use uuid::Uuid;

const BASE: &str = "https://cdn.test/bucket/uploads/";

async fn user(pool: &PgPool) -> Uuid {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (id, handle, display_name) VALUES (gen_random_uuid(), 'ada', 'Ada') RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    PgProfileRepository::new(pool.clone())
        .create_default_profile(id)
        .await
        .unwrap();
    id
}

fn input() -> UpdateProfileInput {
    UpdateProfileInput {
        display_name: None,
        avatar_url: None,
        bio: None,
        pronouns: None,
        location: None,
        banner_url: None,
        visibility: None,
        favorite_genres: None,
        reading_since: None,
    }
}

async fn update(pool: &PgPool, id: Uuid, i: UpdateProfileInput) -> Result<Profile, AppError> {
    UpdateProfile {
        repository: PgProfileRepository::new(pool.clone()),
        avatar_base: Some(BASE.into()),
    }
    .execute(id, i)
    .await
}

async fn stored(pool: &PgPool, id: Uuid) -> Profile {
    PgProfileRepository::new(pool.clone())
        .find_profile(id)
        .await
        .unwrap()
        .unwrap()
}

#[sqlx::test(migrations = "../../../migrations")]
async fn new_profiles_are_friends_only_and_edits_keep_it(pool: PgPool) {
    let id = user(&pool).await;
    assert_eq!(
        stored(&pool, id).await.visibility,
        ProfileVisibility::Friends
    );

    update(
        &pool,
        id,
        UpdateProfileInput {
            bio: Some("hi".into()),
            ..input()
        },
    )
    .await
    .unwrap();

    assert_eq!(
        stored(&pool, id).await.visibility,
        ProfileVisibility::Friends,
        "editing the bio no longer makes the profile public"
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn name_and_avatar_can_be_set_and_cleared(pool: PgPool) {
    let id = user(&pool).await;
    let avatar = format!("{BASE}{}.png", Uuid::new_v4());

    let p = update(
        &pool,
        id,
        UpdateProfileInput {
            display_name: Some("  Ada L. ".into()),
            avatar_url: Some(Some(avatar.clone())),
            ..input()
        },
    )
    .await
    .unwrap();
    assert_eq!(p.display_name.as_deref(), Some("Ada L."));
    assert_eq!(stored(&pool, id).await.avatar_url, Some(avatar));

    update(
        &pool,
        id,
        UpdateProfileInput {
            bio: Some("x".into()),
            ..input()
        },
    )
    .await
    .unwrap();
    assert!(
        stored(&pool, id).await.avatar_url.is_some(),
        "absent field is kept"
    );

    update(
        &pool,
        id,
        UpdateProfileInput {
            avatar_url: Some(None),
            ..input()
        },
    )
    .await
    .unwrap();
    let s = stored(&pool, id).await;
    assert_eq!(s.avatar_url, None);
    assert_eq!(s.display_name.as_deref(), Some("Ada L."));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn invalid_input_changes_nothing(pool: PgPool) {
    let id = user(&pool).await;

    let r = update(
        &pool,
        id,
        UpdateProfileInput {
            display_name: Some("New".into()),
            avatar_url: Some(Some("https://evil.test/x.png".into())),
            ..input()
        },
    )
    .await;
    assert!(matches!(r, Err(AppError::UnprocessableEntity(_))));
    assert_eq!(stored(&pool, id).await.display_name.as_deref(), Some("Ada"));

    let r = update(
        &pool,
        id,
        UpdateProfileInput {
            visibility: Some("everyone".into()),
            ..input()
        },
    )
    .await;
    assert!(matches!(r, Err(AppError::UnprocessableEntity(_))));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn avatar_needs_storage(pool: PgPool) {
    let id = user(&pool).await;
    let r = UpdateProfile {
        repository: PgProfileRepository::new(pool.clone()),
        avatar_base: None,
    }
    .execute(
        id,
        UpdateProfileInput {
            avatar_url: Some(Some(format!("{BASE}{}.png", Uuid::new_v4()))),
            ..input()
        },
    )
    .await;
    assert!(matches!(r, Err(AppError::ServiceUnavailable(_))));
}
