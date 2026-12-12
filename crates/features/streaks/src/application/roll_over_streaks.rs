use uuid::Uuid;

use crate::application::ports::StreakRepository;
use crate::application::settle::settle_streak;

/// Settles a user whose streak may have missed a local day; returns whether
/// anything changed. Run in a transaction: the condition is re-checked on the
/// locked row, so it can't race a session being recorded.
pub async fn roll_over_user<R: StreakRepository + ?Sized>(
    repo: &R,
    user_id: Uuid,
) -> anyhow::Result<bool> {
    let mut streak = repo.get_or_create(user_id).await?;
    let today = repo.local_today(user_id).await?;

    let Some(yesterday) = today.pred_opt() else {
        return Ok(false);
    };
    if streak.missed_days_through(yesterday).is_empty() {
        return Ok(false); // read or settled since the sweep selected it
    }

    let before = streak.clone();
    settle_streak(repo, &mut streak, None, today).await?;
    if streak == before {
        return Ok(false);
    }
    repo.save_streak(&streak).await?;
    Ok(true)
}
