use chrono::NaiveTime;

/// A daily window, in the user's local time, with no pushes. It may wrap
/// midnight (22:00–07:00). Start is inclusive, end exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuietHours {
    pub start: NaiveTime,
    pub end: NaiveTime,
}

impl QuietHours {
    /// `None` when start equals end (an empty or full-day window is ambiguous).
    pub fn new(start: NaiveTime, end: NaiveTime) -> Option<Self> {
        (start != end).then_some(Self { start, end })
    }

    pub fn contains(&self, local: NaiveTime) -> bool {
        if self.start < self.end {
            self.start <= local && local < self.end
        } else {
            local >= self.start || local < self.end
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(h: u32, m: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(h, m, 0).unwrap()
    }

    #[test]
    fn same_day_window() {
        let q = QuietHours::new(t(13, 0), t(15, 0)).unwrap();
        assert!(!q.contains(t(12, 59)));
        assert!(q.contains(t(13, 0)));
        assert!(q.contains(t(14, 30)));
        assert!(!q.contains(t(15, 0)));
    }

    #[test]
    fn window_wrapping_midnight() {
        let q = QuietHours::new(t(22, 0), t(7, 0)).unwrap();
        assert!(q.contains(t(22, 0)));
        assert!(q.contains(t(23, 59)));
        assert!(q.contains(t(0, 0)));
        assert!(q.contains(t(6, 59)));
        assert!(!q.contains(t(7, 0)));
        assert!(!q.contains(t(12, 0)));
        assert!(!q.contains(t(21, 59)));
    }

    #[test]
    fn empty_window_is_rejected() {
        assert_eq!(QuietHours::new(t(9, 0), t(9, 0)), None);
    }
}
