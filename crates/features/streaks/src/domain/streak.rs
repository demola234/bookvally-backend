use std::collections::BTreeSet;

use chrono::NaiveDate;
use uuid::Uuid;

/// A user's reading streak, derived from history (see [`Streak::recompute`])
/// rather than incremented, so sessions can arrive in any order and a late
/// session that fills a gap repairs the streak.
#[derive(Debug, Clone, PartialEq)]
pub struct Streak {
    pub user_id: Uuid,
    pub current_length: i32,
    pub longest_length: i32,
    pub started_on: Option<NaiveDate>,
    pub last_extended_on: Option<NaiveDate>,
    pub freezes_equipped: i16,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum StreakError {
    #[error("no freeze available to consume")]
    NoFreezeAvailable,
}

/// Upper bound on missed days examined at once, for long-dormant streaks.
const MAX_GAP_DAYS: usize = 366;

impl Streak {
    pub const MAX_EQUIPPED_FREEZES: i16 = 2;

    pub fn new(user_id: Uuid) -> Self {
        Self {
            user_id,
            current_length: 0,
            longest_length: 0,
            started_on: None,
            last_extended_on: None,
            freezes_equipped: 0,
        }
    }

    /// The run of consecutive covered days (goal `met` or `frozen`) ending at
    /// the latest one. Frozen days bridge the run but don't add to its length;
    /// `longest_length` never decreases.
    pub fn recompute(&mut self, met: &BTreeSet<NaiveDate>, frozen: &BTreeSet<NaiveDate>) {
        let latest = met.last().max(frozen.last()).copied();
        let Some(latest) = latest else {
            self.current_length = 0;
            self.started_on = None;
            self.last_extended_on = None;
            return;
        };

        let mut length = 0;
        let mut first = latest;
        let mut day = Some(latest);
        while let Some(d) = day.filter(|d| met.contains(d) || frozen.contains(d)) {
            if met.contains(&d) {
                length += 1;
            }
            first = d;
            day = d.pred_opt();
        }

        self.current_length = length;
        self.started_on = (length > 0).then_some(first);
        self.last_extended_on = Some(latest);
        self.longest_length = self.longest_length.max(length);
    }

    /// Days an active streak missed after its last covered day, up to and
    /// including `through`.
    pub fn missed_days_through(&self, through: NaiveDate) -> Vec<NaiveDate> {
        let Some(last) = self.last_extended_on.filter(|_| self.is_active()) else {
            return Vec::new();
        };
        last.iter_days()
            .skip(1)
            .take_while(|d| *d <= through)
            .take(MAX_GAP_DAYS + 1)
            .collect()
    }

    /// Spends an equipped freeze; the caller records it as used on `missed_day`.
    pub fn consume_freeze(&mut self, missed_day: NaiveDate) -> Result<(), StreakError> {
        if self.freezes_equipped == 0 {
            return Err(StreakError::NoFreezeAvailable);
        }
        self.freezes_equipped -= 1;
        self.last_extended_on = Some(missed_day);
        Ok(())
    }

    /// Break the streak — resets current, preserves longest.
    pub fn break_streak(&mut self) {
        self.current_length = 0;
        self.started_on = None;
        self.last_extended_on = None;
    }

    /// Equip a freeze (e.g. from earning a milestone or purchasing).
    /// Returns false if already at max capacity.
    pub fn equip_freeze(&mut self) -> bool {
        if self.freezes_equipped >= Self::MAX_EQUIPPED_FREEZES {
            return false;
        }
        self.freezes_equipped += 1;
        true
    }

    pub fn is_active(&self) -> bool {
        self.current_length > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn june(days: &[u32]) -> BTreeSet<NaiveDate> {
        days.iter().map(|d| date(2026, 6, *d)).collect()
    }

    fn none() -> BTreeSet<NaiveDate> {
        BTreeSet::new()
    }

    fn user() -> Uuid {
        Uuid::new_v4()
    }

    #[test]
    fn recompute_counts_consecutive_days_to_the_latest() {
        let mut s = Streak::new(user());
        s.recompute(&june(&[1, 2, 3]), &none());
        assert_eq!(s.current_length, 3);
        assert_eq!(s.longest_length, 3);
        assert_eq!(s.started_on, Some(date(2026, 6, 1)));
        assert_eq!(s.last_extended_on, Some(date(2026, 6, 3)));
    }

    #[test]
    fn gap_starts_a_new_run_and_keeps_longest() {
        let mut s = Streak::new(user());
        s.recompute(&june(&[1, 2, 3]), &none());
        s.recompute(&june(&[1, 2, 3, 6]), &none());
        assert_eq!(s.current_length, 1);
        assert_eq!(s.started_on, Some(date(2026, 6, 6)));
        assert_eq!(s.longest_length, 3);
    }

    #[test]
    fn late_day_that_fills_the_gap_repairs_the_streak() {
        // Read on the 1st, 2nd, 4th, 5th; the 3rd's session syncs late.
        let mut s = Streak::new(user());
        s.recompute(&june(&[1, 2, 4, 5]), &none());
        assert_eq!(s.current_length, 2);
        s.recompute(&june(&[1, 2, 3, 4, 5]), &none());
        assert_eq!(s.current_length, 5);
        assert_eq!(s.started_on, Some(date(2026, 6, 1)));
    }

    #[test]
    fn late_day_before_the_streak_does_not_move_it_backwards() {
        let mut s = Streak::new(user());
        s.recompute(&june(&[4, 5]), &none());
        s.recompute(&june(&[1, 4, 5]), &none());
        assert_eq!(s.current_length, 2);
        assert_eq!(s.last_extended_on, Some(date(2026, 6, 5)));
    }

    #[test]
    fn recompute_is_idempotent() {
        let mut s = Streak::new(user());
        s.recompute(&june(&[1, 2]), &none());
        let once = s.clone();
        s.recompute(&june(&[1, 2]), &none());
        assert_eq!(s, once);
    }

    #[test]
    fn recompute_with_no_history_is_empty() {
        let mut s = Streak::new(user());
        s.recompute(&BTreeSet::new(), &none());
        assert_eq!(s.current_length, 0);
        assert_eq!(s.last_extended_on, None);
    }

    #[test]
    fn longest_survives_a_break() {
        let mut s = Streak::new(user());
        s.recompute(&june(&[1, 2, 3]), &none());
        s.break_streak();
        s.recompute(&june(&[1, 2, 3, 10]), &none());
        assert_eq!(s.current_length, 1);
        assert_eq!(s.longest_length, 3);
    }

    #[test]
    fn missed_days_between_last_covered_and_through() {
        let mut s = Streak::new(user());
        s.recompute(&june(&[1, 2]), &none());
        assert_eq!(
            s.missed_days_through(date(2026, 6, 4)),
            vec![date(2026, 6, 3), date(2026, 6, 4)]
        );
        assert!(s.missed_days_through(date(2026, 6, 2)).is_empty());
        assert!(s.missed_days_through(date(2026, 6, 1)).is_empty());
    }

    #[test]
    fn inactive_streak_has_nothing_to_miss() {
        let mut s = Streak::new(user());
        assert!(s.missed_days_through(date(2026, 6, 9)).is_empty());
        s.recompute(&june(&[1]), &none());
        s.break_streak();
        assert!(s.missed_days_through(date(2026, 6, 9)).is_empty());
    }

    #[test]
    fn consume_freeze_decrements_count_and_marks_day() {
        let mut s = Streak::new(user());
        s.equip_freeze();
        s.recompute(&june(&[1]), &none());
        s.consume_freeze(date(2026, 6, 2)).unwrap();
        assert_eq!(s.freezes_equipped, 0);
        assert_eq!(s.last_extended_on, Some(date(2026, 6, 2)));
        assert_eq!(s.current_length, 1); // streak NOT reset
    }

    #[test]
    fn frozen_days_bridge_the_gap_without_adding_length() {
        let mut s = Streak::new(user());
        // Read 1st, freeze used on the 2nd, read 3rd.
        s.recompute(&june(&[1, 3]), &june(&[2]));
        assert_eq!(s.current_length, 2);
        assert_eq!(s.started_on, Some(date(2026, 6, 1)));
        assert_eq!(s.last_extended_on, Some(date(2026, 6, 3)));
    }

    #[test]
    fn trailing_frozen_day_keeps_streak_alive_until_today() {
        let mut s = Streak::new(user());
        // Read 1st and 2nd, freeze covered yesterday (3rd).
        s.recompute(&june(&[1, 2]), &june(&[3]));
        assert_eq!(s.current_length, 2);
        assert_eq!(s.last_extended_on, Some(date(2026, 6, 3)));
        assert!(s.missed_days_through(date(2026, 6, 3)).is_empty());
    }

    #[test]
    fn consume_freeze_with_none_available_is_err() {
        let mut s = Streak::new(user());
        let err = s.consume_freeze(date(2026, 6, 2)).unwrap_err();
        assert_eq!(err, StreakError::NoFreezeAvailable);
    }

    #[test]
    fn equip_freeze_caps_at_max() {
        let mut s = Streak::new(user());
        assert!(s.equip_freeze());
        assert!(s.equip_freeze());
        assert!(!s.equip_freeze()); // third rejected
        assert_eq!(s.freezes_equipped, Streak::MAX_EQUIPPED_FREEZES);
    }

    #[test]
    fn break_resets_current_and_clears_dates() {
        let mut s = Streak::new(user());
        s.recompute(&june(&[1, 2]), &none());
        s.break_streak();
        assert_eq!(s.current_length, 0);
        assert_eq!(s.started_on, None);
        assert_eq!(s.last_extended_on, None);
    }

    #[test]
    fn break_on_fresh_streak_is_noop() {
        let mut s = Streak::new(user());
        s.break_streak(); // must not panic
        assert_eq!(s.current_length, 0);
        assert_eq!(s.longest_length, 0);
    }

    #[test]
    fn is_active_false_before_first_day() {
        assert!(!Streak::new(user()).is_active());
    }

    #[test]
    fn is_active_false_after_break() {
        let mut s = Streak::new(user());
        s.recompute(&june(&[1]), &none());
        s.break_streak();
        assert!(!s.is_active());
    }
}
