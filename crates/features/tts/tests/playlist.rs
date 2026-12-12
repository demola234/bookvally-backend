mod common;

use common::{book, make_due, usage, user, voice, Behaviour, Env};
use feat_tts::jobs::MAX_ATTEMPTS;
use kernel::AppError;
use sqlx::PgPool;

#[sqlx::test(migrations = "../../../migrations")]
async fn queues_the_window_then_serves_audio_once_synthesized(pool: PgPool) {
    let env = Env::new(pool.clone());
    let u = user(&pool).await;
    let v = voice(&pool, "neural", Some("fake")).await;
    let f = book(&pool, u, &[&["One.", "Two."], &["Three.", "Four."]]).await;

    // Window of 3 from the start crosses into chapter 1.
    let p = env.playlist(u, f, v, (0, 0), 3).await.unwrap();
    assert_eq!(Env::statuses(&p), ["pending", "pending", "pending"]);
    let pos: Vec<_> = p.items.iter().map(|i| (i.chapter, i.sequence)).collect();
    assert_eq!(pos, [(0, 0), (0, 1), (1, 0)]);
    assert_eq!(p.quota_used, 4 + 4 + 6);
    assert_eq!(usage(&pool, u).await, 14);

    assert_eq!(env.drain().await, 3);
    assert_eq!(env.synth.calls(), 3);

    let p = env.playlist(u, f, v, (0, 0), 3).await.unwrap();
    assert_eq!(Env::statuses(&p), ["ready", "ready", "ready"]);
    let url = p.items[0].url.as_deref().unwrap();
    assert!(
        url.starts_with(&format!("https://s3.test/tts/{v}/")),
        "{url}"
    );
    assert!(url.contains(".mp3"));
    // Asking again charges nothing more.
    assert_eq!(usage(&pool, u).await, 14);
    assert_eq!(env.storage.0.lock().unwrap().len(), 3);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn same_text_in_another_users_book_reuses_the_audio(pool: PgPool) {
    let env = Env::new(pool.clone());
    let v = voice(&pool, "pro", Some("fake")).await;
    let (a, b) = (user(&pool).await, user(&pool).await);
    let fa = book(&pool, a, &[&["It was a dark and stormy night."]]).await;
    // Same passage, wrapped differently by another edition's parser.
    let fb = book(&pool, b, &[&["It was a dark\nand  stormy night."]]).await;

    env.playlist(a, fa, v, (0, 0), 5).await.unwrap();
    env.drain().await;

    let p = env.playlist(b, fb, v, (0, 0), 5).await.unwrap();
    assert_eq!(Env::statuses(&p), ["ready"]);
    assert_eq!(env.synth.calls(), 1, "synthesized once for both readers");
    assert_eq!(
        usage(&pool, b).await,
        0,
        "a cache hit costs the listener nothing"
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn duplicate_text_within_the_window_is_one_job(pool: PgPool) {
    let env = Env::new(pool.clone());
    let u = user(&pool).await;
    let v = voice(&pool, "neural", Some("fake")).await;
    let f = book(&pool, u, &[&["Chorus.", "Verse.", "Chorus."]]).await;

    let p = env.playlist(u, f, v, (0, 0), 3).await.unwrap();
    assert_eq!(p.quota_used, 7 + 6);
    assert_eq!(env.drain().await, 2);
    let p = env.playlist(u, f, v, (0, 0), 3).await.unwrap();
    assert_eq!(Env::statuses(&p), ["ready", "ready", "ready"]);
    assert_eq!(p.items[0].url, p.items[2].url);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn quota_stops_queueing_in_reading_order(pool: PgPool) {
    let mut env = Env::new(pool.clone());
    env.quotas.pro = 10;
    let u = user(&pool).await;
    let v = voice(&pool, "pro", Some("fake")).await;
    // 4 + 9 + 3 chars: the second doesn't fit, so the third isn't queued
    // either, even though it would fit on its own.
    let f = book(&pool, u, &[&["Aaa.", "Bbbbbbbb.", "Cc."]]).await;

    let p = env.playlist(u, f, v, (0, 0), 5).await.unwrap();
    assert_eq!(
        Env::statuses(&p),
        ["pending", "quota_exceeded", "quota_exceeded"]
    );
    assert_eq!((p.quota_used, p.quota_limit), (4, 10));

    // Audio someone else already paid for still plays.
    let other = user(&pool).await;
    let fo = book(&pool, other, &[&["Bbbbbbbb."]]).await;
    env.quotas.pro = 1_000;
    env.playlist(other, fo, v, (0, 0), 1).await.unwrap();
    env.drain().await;
    env.quotas.pro = 10;
    let p = env.playlist(u, f, v, (0, 0), 5).await.unwrap();
    // ...and frees the queue to move on to the third.
    assert_eq!(Env::statuses(&p), ["ready", "ready", "pending"]);
    assert_eq!(p.quota_used, 4 + 3);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn tiers_have_separate_quotas(pool: PgPool) {
    let mut env = Env::new(pool.clone());
    env.quotas.pro = 0;
    let u = user(&pool).await;
    let pro = voice(&pool, "pro", Some("fake")).await;
    let neural = voice(&pool, "neural", Some("fake")).await;
    let f = book(&pool, u, &[&["Hello."]]).await;

    let p = env.playlist(u, f, pro, (0, 0), 1).await.unwrap();
    assert_eq!(Env::statuses(&p), ["quota_exceeded"]);
    let p = env.playlist(u, f, neural, (0, 0), 1).await.unwrap();
    assert_eq!(Env::statuses(&p), ["pending"]);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn concurrent_requests_cannot_overspend_the_quota(pool: PgPool) {
    let mut env = Env::new(pool.clone());
    env.quotas.pro = 20;
    let u = user(&pool).await;
    let v = voice(&pool, "pro", Some("fake")).await;
    // Two different windows of the same book, 10 chars per chunk.
    let f = book(
        &pool,
        u,
        &[&["Aaaaaaaaa.", "Bbbbbbbbb.", "Ccccccccc.", "Ddddddddd."]],
    )
    .await;

    let (r1, r2) = tokio::join!(
        env.playlist(u, f, v, (0, 0), 2),
        env.playlist(u, f, v, (0, 2), 2),
    );
    let queued = [r1.unwrap(), r2.unwrap()]
        .iter()
        .flat_map(|p| p.items.iter())
        .filter(|i| i.status.as_str() == "pending")
        .count();
    assert_eq!(queued, 2);
    assert_eq!(usage(&pool, u).await, 20);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn ornaments_are_skipped_and_text_is_normalized(pool: PgPool) {
    let env = Env::new(pool.clone());
    let u = user(&pool).await;
    let v = voice(&pool, "neural", Some("fake")).await;
    let f = book(&pool, u, &[&["* * *", "An exam-\nple\n12\nhere."]]).await;

    let p = env.playlist(u, f, v, (0, 0), 5).await.unwrap();
    assert_eq!(Env::statuses(&p), ["skipped", "pending"]);
    env.drain().await;
    assert_eq!(*env.synth.texts.lock().unwrap(), ["An example here."]);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn transient_failures_retry_then_give_up(pool: PgPool) {
    let env = Env::new(pool.clone());
    let u = user(&pool).await;
    let v = voice(&pool, "neural", Some("fake")).await;
    let f = book(&pool, u, &[&["Hello."]]).await;
    env.playlist(u, f, v, (0, 0), 1).await.unwrap();

    env.synth.set(Behaviour::Transient);
    for _ in 0..MAX_ATTEMPTS {
        assert_eq!(env.drain().await, 1);
        let p = env.playlist(u, f, v, (0, 0), 1).await.unwrap();
        make_due(&pool).await;
        if env.synth.calls() < MAX_ATTEMPTS as usize {
            assert_eq!(Env::statuses(&p), ["pending"]);
        } else {
            assert_eq!(Env::statuses(&p), ["failed"]);
        }
    }
    assert_eq!(env.drain().await, 0, "failed jobs aren't claimed");

    // An hour later a listener asking again re-queues it, at no charge.
    sqlx::query("UPDATE tts_audio SET started_at = now() - interval '2 hours'")
        .execute(&pool)
        .await
        .unwrap();
    env.synth.set(Behaviour::Ok);
    let before = usage(&pool, u).await;
    let p = env.playlist(u, f, v, (0, 0), 1).await.unwrap();
    assert_eq!(Env::statuses(&p), ["pending"]);
    env.drain().await;
    let p = env.playlist(u, f, v, (0, 0), 1).await.unwrap();
    assert_eq!(Env::statuses(&p), ["ready"]);
    assert_eq!(usage(&pool, u).await, before);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn permanent_failure_fails_at_once(pool: PgPool) {
    let env = Env::new(pool.clone());
    let u = user(&pool).await;
    let v = voice(&pool, "neural", Some("fake")).await;
    let f = book(&pool, u, &[&["Hello."]]).await;
    env.playlist(u, f, v, (0, 0), 1).await.unwrap();

    env.synth.set(Behaviour::Permanent);
    env.drain().await;
    let p = env.playlist(u, f, v, (0, 0), 1).await.unwrap();
    assert_eq!(Env::statuses(&p), ["failed"]);
    assert_eq!(env.synth.calls(), 1);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn expired_lease_is_reclaimed(pool: PgPool) {
    let env = Env::new(pool.clone());
    let u = user(&pool).await;
    let v = voice(&pool, "neural", Some("fake")).await;
    let f = book(&pool, u, &[&["Hello."]]).await;
    env.playlist(u, f, v, (0, 0), 1).await.unwrap();

    // A worker claimed it and died.
    sqlx::query("UPDATE tts_audio SET status = 'synthesizing', attempts = 1, started_at = now()")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(env.drain().await, 0);
    sqlx::query("UPDATE tts_audio SET started_at = now() - interval '10 minutes'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(env.drain().await, 1);
    let p = env.playlist(u, f, v, (0, 0), 1).await.unwrap();
    assert_eq!(Env::statuses(&p), ["ready"]);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn rejects_other_users_files_device_voices_and_unconfigured_engines(pool: PgPool) {
    let env = Env::new(pool.clone());
    let (owner, stranger) = (user(&pool).await, user(&pool).await);
    let f = book(&pool, owner, &[&["Hello."]]).await;
    let v = voice(&pool, "neural", Some("fake")).await;

    let err = env.playlist(stranger, f, v, (0, 0), 1).await.unwrap_err();
    assert!(
        matches!(err, AppError::NotFound(ref r) if r == "book file"),
        "{err:?}"
    );

    let device = voice(&pool, "standard", None).await;
    let err = env.playlist(owner, f, device, (0, 0), 1).await.unwrap_err();
    assert!(matches!(err, AppError::UnprocessableEntity(_)), "{err:?}");

    let unconfigured = voice(&pool, "pro", Some("elevenlabs")).await;
    let err = env
        .playlist(owner, f, unconfigured, (0, 0), 1)
        .await
        .unwrap_err();
    assert!(matches!(err, AppError::ServiceUnavailable(_)), "{err:?}");

    let err = env
        .playlist(owner, f, uuid::Uuid::new_v4(), (0, 0), 1)
        .await
        .unwrap_err();
    assert!(
        matches!(err, AppError::NotFound(ref r) if r == "voice"),
        "{err:?}"
    );
    assert_eq!(usage(&pool, stranger).await, 0);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn server_voices_need_a_provider(pool: PgPool) {
    let res = sqlx::query("INSERT INTO voices (name, locale, tier) VALUES ('x', 'en', 'pro')")
        .execute(&pool)
        .await;
    assert!(res.is_err());
}
