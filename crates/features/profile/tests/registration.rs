//! The `auth.user_registered` handler, against a throwaway database.

use feat_profile::adapters::PgProfileRepository;
use feat_profile::consumers::ProfileEventConsumer;
use sqlx::PgPool;
use uuid::Uuid;

async fn user(pool: &PgPool) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO users (id, handle) VALUES (gen_random_uuid(), 'ada') RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

fn consumer(pool: &PgPool) -> ProfileEventConsumer {
    ProfileEventConsumer {
        repository: PgProfileRepository::new(pool.clone()),
    }
}

#[sqlx::test(migrations = "../../../migrations")]
async fn settings_changed_before_the_event_are_kept(pool: PgPool) {
    let ada = user(&pool).await;
    // The app saved settings before the registration event was handled.
    sqlx::query(
        "INSERT INTO user_settings (user_id, app_theme, reader_theme, daily_goal_minutes)
         VALUES ($1, 'dark', 'dark', 45)",
    )
    .bind(ada)
    .execute(&pool)
    .await
    .unwrap();

    consumer(&pool)
        .handle_user_registered(ada, "ada".into())
        .await
        .unwrap();
    consumer(&pool)
        .handle_user_registered(ada, "ada".into())
        .await
        .unwrap();

    let (theme, goal): (String, i16) = sqlx::query_as(
        "SELECT app_theme::text, daily_goal_minutes FROM user_settings WHERE user_id = $1",
    )
    .bind(ada)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((theme.as_str(), goal), ("dark", 45));
    let profiles: i64 = sqlx::query_scalar("SELECT count(*) FROM user_profiles")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(profiles, 1);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_new_user_gets_defaults(pool: PgPool) {
    let ada = user(&pool).await;
    consumer(&pool)
        .handle_user_registered(ada, "ada".into())
        .await
        .unwrap();

    let (theme, goal): (String, i16) = sqlx::query_as(
        "SELECT app_theme::text, daily_goal_minutes FROM user_settings WHERE user_id = $1",
    )
    .bind(ada)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((theme.as_str(), goal), ("light", 15));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn an_account_deleted_before_the_event_is_skipped(pool: PgPool) {
    consumer(&pool)
        .handle_user_registered(Uuid::new_v4(), "gone".into())
        .await
        .expect("no foreign-key failure, so nothing is dead-lettered");
}
