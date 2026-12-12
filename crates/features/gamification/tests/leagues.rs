//! Weekly league placement and closing, against a throwaway database.

use chrono::{Days, NaiveDate};
use feat_gamification::adapters::repository::PgGamificationRepository;
use feat_gamification::domain::league_rules::{WeekResult, COHORT_SIZE};
use sqlx::PgPool;
use uuid::Uuid;

const WEEK: &str = "2026-12-06"; // a Sunday

fn week(offset_weeks: i64) -> NaiveDate {
    let base: NaiveDate = WEEK.parse().unwrap();
    if offset_weeks >= 0 {
        base.checked_add_days(Days::new(7 * offset_weeks as u64))
            .unwrap()
    } else {
        base.checked_sub_days(Days::new(7 * (-offset_weeks) as u64))
            .unwrap()
    }
}

async fn user(pool: &PgPool, n: usize) -> Uuid {
    sqlx::query_scalar("INSERT INTO users (id, handle) VALUES (gen_random_uuid(), $1) RETURNING id")
        .bind(format!("u{n}"))
        .fetch_one(pool)
        .await
        .unwrap()
}

/// (league name, weekly xp, cohort id) of the user's membership in `week_start`.
async fn membership(
    pool: &PgPool,
    user_id: Uuid,
    week_start: NaiveDate,
) -> Option<(String, i32, Uuid)> {
    sqlx::query_as(
        "SELECT l.name, lm.xp, c.id FROM league_memberships lm
         JOIN league_cohorts c ON c.id = lm.cohort_id JOIN leagues l ON l.id = c.league_id
         WHERE lm.user_id = $1 AND c.week_start = $2",
    )
    .bind(user_id)
    .bind(week_start)
    .fetch_optional(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrations = "../../../migrations")]
async fn newcomer_joins_bronze_and_xp_accumulates(pool: PgPool) {
    let repo = PgGamificationRepository::new(pool.clone());
    let u = user(&pool, 1).await;

    repo.record_league_xp(u, 20, week(0)).await.unwrap();
    repo.record_league_xp(u, 15, week(0)).await.unwrap();

    let (league, xp, _) = membership(&pool, u, week(0)).await.unwrap();
    assert_eq!((league.as_str(), xp), ("Bronze", 35));
    let pointer: Option<Uuid> = sqlx::query_scalar(
        "SELECT current_league_membership_id FROM user_game_state WHERE user_id = $1",
    )
    .bind(u)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(pointer.is_some(), "standing endpoint can find it");
}

#[sqlx::test(migrations = "../../../migrations")]
async fn full_cohort_overflows_into_a_new_one(pool: PgPool) {
    let repo = PgGamificationRepository::new(pool.clone());
    let mut cohorts = std::collections::HashMap::new();
    for n in 0..(COHORT_SIZE as usize + 1) {
        let u = user(&pool, n).await;
        repo.record_league_xp(u, 10, week(0)).await.unwrap();
        let (_, _, cohort) = membership(&pool, u, week(0)).await.unwrap();
        *cohorts.entry(cohort).or_insert(0) += 1;
    }
    let mut sizes: Vec<i32> = cohorts.into_values().collect();
    sizes.sort();
    assert_eq!(sizes, vec![1, COHORT_SIZE as i32]);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn closing_a_week_moves_people_next_week(pool: PgPool) {
    let repo = PgGamificationRepository::new(pool.clone());
    // Six Bronze players last week with distinct XP (60 .. 10).
    let mut users = Vec::new();
    for n in 0..6 {
        let u = user(&pool, n).await;
        repo.record_league_xp(u, 60 - 10 * n as i32, week(-1))
            .await
            .unwrap();
        users.push(u);
    }
    let cohort = membership(&pool, users[0], week(-1)).await.unwrap().2;

    // Only past weeks are due.
    assert_eq!(
        repo.cohorts_to_close(week(-1)).await.unwrap(),
        Vec::<Uuid>::new()
    );
    assert_eq!(repo.cohorts_to_close(week(0)).await.unwrap(), vec![cohort]);

    let closed = repo.close_cohort(cohort).await.unwrap();
    let result_of = |u: Uuid| closed.iter().find(|m| m.user_id == u).unwrap().result;
    // Bronze: top third (2) promote, nobody demotes.
    assert_eq!(result_of(users[0]), WeekResult::Promoted);
    assert_eq!(result_of(users[1]), WeekResult::Promoted);
    assert_eq!(result_of(users[5]), WeekResult::Stayed);
    assert_eq!(
        closed
            .iter()
            .find(|m| m.user_id == users[0])
            .unwrap()
            .next_league_name,
        "Silver"
    );

    // Closing again is a no-op.
    assert!(repo.close_cohort(cohort).await.unwrap().is_empty());
    assert!(repo.cohorts_to_close(week(0)).await.unwrap().is_empty());

    // This week, the promoted player lands in Silver, the others stay Bronze.
    repo.record_league_xp(users[0], 5, week(0)).await.unwrap();
    repo.record_league_xp(users[5], 5, week(0)).await.unwrap();
    assert_eq!(
        membership(&pool, users[0], week(0)).await.unwrap().0,
        "Silver"
    );
    assert_eq!(
        membership(&pool, users[5], week(0)).await.unwrap().0,
        "Bronze"
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn unclosed_last_week_counts_as_stayed(pool: PgPool) {
    let repo = PgGamificationRepository::new(pool.clone());
    let u = user(&pool, 1).await;
    // Put them in Gold last week, then don't close it.
    let gold: Uuid = sqlx::query_scalar("SELECT id FROM leagues WHERE name = 'Gold'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let cohort: Uuid = sqlx::query_scalar(
        "INSERT INTO league_cohorts (league_id, week_start) VALUES ($1, $2) RETURNING id",
    )
    .bind(gold)
    .bind(week(-1))
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO league_memberships (cohort_id, user_id, xp) VALUES ($1, $2, 100)")
        .bind(cohort)
        .bind(u)
        .execute(&pool)
        .await
        .unwrap();

    repo.record_league_xp(u, 10, week(0)).await.unwrap();
    assert_eq!(membership(&pool, u, week(0)).await.unwrap().0, "Gold");
}
