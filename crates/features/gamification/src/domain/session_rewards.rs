pub const MAX_PAGES_PER_MINUTE: i32 = 10;

#[derive(Debug, PartialEq, Eq)]
pub struct SessionRewards {
    pub xp: i32,
    pub pages: i32,
    pub listening_minutes: i32,
}

pub fn session_rewards(minutes: f64, pages_read: i32, mode: &str) -> SessionRewards {
    let whole_minutes = if minutes.is_finite() && minutes > 0.0 {
        minutes.floor().min(i32::MAX as f64) as i32
    } else {
        0
    };
    let page_cap = (minutes.max(0.0).ceil() as i32).saturating_mul(MAX_PAGES_PER_MINUTE);

    SessionRewards {
        xp: whole_minutes,
        pages: pages_read.clamp(0, page_cap),
        listening_minutes: if mode == "tts" { whole_minutes } else { 0 },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_session_earns_nothing() {
        assert_eq!(
            session_rewards(0.0, 0, "text"),
            SessionRewards {
                xp: 0,
                pages: 0,
                listening_minutes: 0
            }
        );
        assert_eq!(session_rewards(0.5, 0, "text").xp, 0, "under a minute");
    }

    #[test]
    fn one_xp_per_full_minute_without_a_floor() {
        assert_eq!(session_rewards(1.0, 0, "text").xp, 1);
        assert_eq!(session_rewards(30.9, 0, "text").xp, 30);
    }

    #[test]
    fn pages_count_pages_not_minutes_and_are_capped() {
        assert_eq!(session_rewards(30.0, 12, "text").pages, 12);
        assert_eq!(
            session_rewards(2.0, 300, "text").pages,
            20,
            "flipping through 300 pages in 2 min"
        );
        assert_eq!(session_rewards(0.0, 50, "text").pages, 0);
        assert_eq!(session_rewards(5.0, -3, "text").pages, 0);
    }

    #[test]
    fn only_tts_counts_as_listening() {
        assert_eq!(session_rewards(45.0, 0, "tts").listening_minutes, 45);
        assert_eq!(session_rewards(45.0, 0, "text").listening_minutes, 0);
    }

    #[test]
    fn garbage_minutes_earn_nothing() {
        assert_eq!(session_rewards(f64::NAN, 5, "text").xp, 0);
        assert_eq!(session_rewards(-10.0, 5, "text").xp, 0);
    }
}
