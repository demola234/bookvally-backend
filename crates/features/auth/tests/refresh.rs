//! Refresh-token rotation and its retry grace window (`sqlx::test`).

use auth_kit::JwtConfig;
use chrono::Utc;
use feat_auth::adapters::PgAuthRepository;
use feat_auth::application::ports::AuthRepository;
use feat_auth::application::refresh_token::RefreshToken;
use feat_auth::domain::{Session, TokenPair};
use kernel::{AppError, UserId};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

fn hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// A signed-in user; returns their refresh token.
async fn signed_in(pool: &PgPool) -> String {
    let user: Uuid = sqlx::query_scalar("INSERT INTO users (handle) VALUES ('ada') RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap();
    let token = format!("refresh-{}", Uuid::new_v4());
    PgAuthRepository::new(pool.clone())
        .create_session(&Session {
            id: Uuid::new_v4(),
            user_id: UserId::from(user),
            device_id: None,
            refresh_token_hash: hash(&token),
            ip_address: None,
            user_agent: None,
            expires_at: Utc::now() + chrono::Duration::days(30),
            handle: Some("ada".into()),
            revoked_at: None,
            replaced_by: None,
        })
        .await
        .unwrap();
    token
}

async fn refresh(pool: &PgPool, token: &str) -> Result<TokenPair, AppError> {
    let token = token.to_string();
    persistence::transaction(pool, |db| async move {
        RefreshToken {
            repository: PgAuthRepository::with_db(db),
            jwt: JwtConfig::new("test-secret".into(), 900, 86400),
            refresh_ttl_secs: 86400,
        }
        .execute(token)
        .await
    })
    .await
    .unwrap()
}

async fn sql(pool: &PgPool, q: &str) {
    sqlx::query(q).execute(pool).await.unwrap();
}

#[sqlx::test(migrations = "../../../migrations")]
async fn concurrent_refreshes_all_succeed(pool: PgPool) {
    let token = signed_in(&pool).await;
    let tasks: Vec<_> = (0..4)
        .map(|_| {
            let (pool, token) = (pool.clone(), token.clone());
            tokio::spawn(async move { refresh(&pool, &token).await })
        })
        .collect();
    let mut pairs = Vec::new();
    for t in tasks {
        pairs.push(t.await.unwrap().expect("no request is signed out"));
    }
    // Every returned refresh token works.
    for p in pairs {
        refresh(&pool, &p.refresh_token).await.unwrap();
    }
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_retry_after_the_grace_window_is_rejected(pool: PgPool) {
    let token = signed_in(&pool).await;
    refresh(&pool, &token).await.unwrap();
    refresh(&pool, &token).await.expect("retry within 30s");

    sql(&pool, "UPDATE sessions SET revoked_at = now() - interval '31 seconds' WHERE replaced_by IS NOT NULL").await;
    assert!(matches!(
        refresh(&pool, &token).await,
        Err(AppError::Unauthorized)
    ));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn logged_out_tokens_get_no_grace(pool: PgPool) {
    let repo = PgAuthRepository::new(pool.clone());
    let token = signed_in(&pool).await;
    let session = repo
        .find_session_by_token_hash(&hash(&token))
        .await
        .unwrap()
        .unwrap();
    repo.revoke_session(session.id).await.unwrap();
    assert!(matches!(
        refresh(&pool, &token).await,
        Err(AppError::Unauthorized)
    ));

    // Rotated, then the new token was logged out: the old one can't revive it.
    let token = signed_in_again(&pool).await;
    let next = refresh(&pool, &token).await.unwrap();
    let new = repo
        .find_session_by_token_hash(&hash(&next.refresh_token))
        .await
        .unwrap()
        .unwrap();
    repo.revoke_session(new.id).await.unwrap();
    assert!(matches!(
        refresh(&pool, &token).await,
        Err(AppError::Unauthorized)
    ));
}

async fn signed_in_again(pool: &PgPool) -> String {
    sql(pool, "DELETE FROM users").await;
    signed_in(pool).await
}

#[sqlx::test(migrations = "../../../migrations")]
async fn unknown_or_expired_tokens_are_rejected(pool: PgPool) {
    assert!(matches!(
        refresh(&pool, "nope").await,
        Err(AppError::Unauthorized)
    ));
    let token = signed_in(&pool).await;
    sql(
        &pool,
        "UPDATE sessions SET expires_at = now() - interval '1 second'",
    )
    .await;
    assert!(matches!(
        refresh(&pool, &token).await,
        Err(AppError::Unauthorized)
    ));
}
