use chrono::{DateTime, Duration, Utc};

/// How far in the future a session may end (client clock skew).
pub const MAX_CLOCK_SKEW: Duration = Duration::minutes(5);
/// Oldest session end accepted (late offline syncs, but not rewriting history).
pub const MAX_SESSION_AGE: Duration = Duration::days(7);

/// Longest single session accepted.
pub const MAX_SESSION_DURATION: Duration = Duration::hours(24);
/// Allowed excess of `minutes` over the wall-clock duration (rounding).
pub const MINUTES_TOLERANCE: f64 = 1.0;

/// Checks that `minutes` (which earns XP and streaks) fits inside the session.
pub fn validate_session_time(
    started_at: DateTime<Utc>,
    ended_at: DateTime<Utc>,
    minutes: f64,
) -> Result<(), String> {
    if !minutes.is_finite() {
        return Err("minutes must be a number".into());
    }
    let span = ended_at - started_at;
    if span > MAX_SESSION_DURATION {
        return Err(format!(
            "a session can last at most {} hours",
            MAX_SESSION_DURATION.num_hours()
        ));
    }
    let span_minutes = span.num_seconds() as f64 / 60.0;
    if minutes > span_minutes + MINUTES_TOLERANCE {
        return Err(format!(
            "minutes ({minutes}) exceeds the time between startedAt and endedAt ({span_minutes:.1})"
        ));
    }
    Ok(())
}

/// Checks that a session's end time is plausible; it decides which day is credited.
pub fn validate_session_end(ended_at: DateTime<Utc>, now: DateTime<Utc>) -> Result<(), String> {
    if ended_at > now + MAX_CLOCK_SKEW {
        return Err("endedAt is in the future".into());
    }
    if ended_at < now - MAX_SESSION_AGE {
        return Err(format!(
            "endedAt is more than {} days ago",
            MAX_SESSION_AGE.num_days()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minutes_must_fit_in_the_session() {
        let start: DateTime<Utc> = "2026-12-10T10:00:00Z".parse().unwrap();
        let end = start + Duration::minutes(30);
        assert!(validate_session_time(start, end, 30.0).is_ok());
        assert!(
            validate_session_time(start, end, 30.9).is_ok(),
            "rounding tolerance"
        );
        assert!(validate_session_time(start, end, 45.0).is_err());
        assert!(validate_session_time(start, end, f64::INFINITY).is_err());
        assert!(validate_session_time(start, start + Duration::hours(25), 60.0).is_err());
        assert!(validate_session_time(start, start + Duration::hours(24), 600.0).is_ok());
    }

    #[test]
    fn window() {
        let now = Utc::now();
        assert!(validate_session_end(now, now).is_ok());
        assert!(validate_session_end(now + Duration::minutes(4), now).is_ok());
        assert!(validate_session_end(now + Duration::minutes(6), now).is_err());
        assert!(validate_session_end(now - Duration::days(6), now).is_ok());
        assert!(validate_session_end(now - Duration::days(8), now).is_err());
    }
}
