//! The one place streak state changes, shared by the consumer and the rollover.

use std::collections::BTreeSet;

use chrono::{Days, NaiveDate};

use crate::application::ports::StreakRepository;
use crate::domain::Streak;

/// How far back history is read when re-deriving a streak, beyond its start.
const HISTORY_LOOKBACK_DAYS: u64 = 400;

/// Brings `streak` up to date as of the user's local `today`:
/// 1. bridge a gap before `newly_met` with freezes, if there are enough;
/// 2. re-derive it from history;
/// 3. bridge or break days missed up to yesterday.
///
/// The caller must hold the streak row locked (`get_or_create` in the same
/// transaction) and save it afterwards.
pub async fn settle_streak<R: StreakRepository + ?Sized>(
    repo: &R,
    streak: &mut Streak,
    newly_met: Option<NaiveDate>,
    today: NaiveDate,
) -> anyhow::Result<()> {
    if let Some(prev) = newly_met.and_then(|d| d.pred_opt()) {
        bridge_with_freezes(repo, streak, prev).await?;
    }

    recompute_from_history(repo, streak, today).await?;

    let Some(yesterday) = today.pred_opt() else {
        return Ok(());
    };
    if !streak.missed_days_through(yesterday).is_empty() {
        if bridge_with_freezes(repo, streak, yesterday).await? {
            recompute_from_history(repo, streak, today).await?;
        } else {
            streak.break_streak();
        }
    }
    Ok(())
}

/// Spends a freeze on each missed day through `through`, all or nothing
/// (a partial bridge would waste freezes). A freeze must be both equipped
/// and available in `streak_freezes`. Returns whether the gap is covered.
async fn bridge_with_freezes<R: StreakRepository + ?Sized>(
    repo: &R,
    streak: &mut Streak,
    through: NaiveDate,
) -> anyhow::Result<bool> {
    let missed = streak.missed_days_through(through);
    if missed.is_empty() {
        return Ok(true);
    }
    let available = repo.count_available_freezes(streak.user_id).await?;
    let usable = i64::from(streak.freezes_equipped).min(available);
    if usable < missed.len() as i64 {
        return Ok(false);
    }
    for day in missed {
        streak.consume_freeze(day)?;
        repo.consume_one_freeze(streak.user_id, day).await?;
    }
    Ok(true)
}

async fn recompute_from_history<R: StreakRepository + ?Sized>(
    repo: &R,
    streak: &mut Streak,
    today: NaiveDate,
) -> anyhow::Result<()> {
    let anchor = streak.started_on.unwrap_or(today).min(today);
    let since = anchor
        .checked_sub_days(Days::new(HISTORY_LOOKBACK_DAYS))
        .unwrap_or(NaiveDate::MIN);
    let met: BTreeSet<_> = repo
        .met_days(streak.user_id, since)
        .await?
        .into_iter()
        .collect();
    let frozen: BTreeSet<_> = repo
        .frozen_days(streak.user_id, since)
        .await?
        .into_iter()
        .collect();
    streak.recompute(&met, &frozen);
    Ok(())
}
