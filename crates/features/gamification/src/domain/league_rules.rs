//! Weekly league rules.

use chrono::{DateTime, Datelike, Days, NaiveDate, Utc};
use uuid::Uuid;

/// Members per cohort.
pub const COHORT_SIZE: i64 = 30;

/// Start (Sunday, UTC) of the league week containing `at`. Global, since a
/// cohort competes in the same week.
pub fn league_week_start(at: DateTime<Utc>) -> NaiveDate {
    let day = at.date_naive();
    let since_sunday = day.weekday().num_days_from_sunday();
    day.checked_sub_days(Days::new(since_sunday.into()))
        .unwrap_or(day)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeekResult {
    Promoted,
    Demoted,
    Stayed,
}

impl WeekResult {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Promoted => "promoted",
            Self::Demoted => "demoted",
            Self::Stayed => "stayed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "promoted" => Some(Self::Promoted),
            "demoted" => Some(Self::Demoted),
            "stayed" => Some(Self::Stayed),
            _ => None,
        }
    }
}

/// League settings that matter at the end of a week.
#[derive(Debug, Clone, Copy)]
pub struct LeagueRules {
    pub promote_count: i32,
    pub demote_count: i32,
    /// No promotion out of the top league.
    pub is_top: bool,
    /// No demotion out of the bottom league.
    pub is_bottom: bool,
}

/// A cohort member at the end of the week.
#[derive(Debug, Clone)]
pub struct Standing {
    pub membership_id: Uuid,
    pub xp: i32,
    pub joined_at: DateTime<Utc>,
}

pub fn close_week(rules: LeagueRules, mut members: Vec<Standing>) -> Vec<(Uuid, i16, WeekResult)> {
    members.sort_by(|a, b| b.xp.cmp(&a.xp).then(a.joined_at.cmp(&b.joined_at)));
    let n = members.len();
    let third = n / 3;
    let promote = if rules.is_top {
        0
    } else {
        (rules.promote_count.max(0) as usize).min(third)
    };
    let demote = if rules.is_bottom {
        0
    } else {
        (rules.demote_count.max(0) as usize).min(third)
    };

    members
        .into_iter()
        .enumerate()
        .map(|(i, m)| {
            let result = if i < promote && m.xp > 0 {
                WeekResult::Promoted
            } else if !rules.is_bottom && (i >= n - demote || m.xp <= 0) {
                WeekResult::Demoted
            } else {
                WeekResult::Stayed
            };
            (m.membership_id, (i + 1) as i16, result)
        })
        .collect()
}

/// League level for a new week, from the last finished one (`lowest` if none).
pub fn next_level(last: Option<(i16, WeekResult)>, lowest: i16, highest: i16) -> i16 {
    match last {
        None => lowest,
        Some((level, WeekResult::Promoted)) => (level + 1).min(highest),
        Some((level, WeekResult::Demoted)) => (level - 1).max(lowest),
        Some((level, WeekResult::Stayed)) => level.clamp(lowest, highest),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    fn members(xps: &[i32]) -> Vec<Standing> {
        let start = at("2026-12-06T00:00:00Z");
        xps.iter()
            .enumerate()
            .map(|(i, xp)| Standing {
                membership_id: Uuid::from_u128(i as u128 + 1),
                xp: *xp,
                joined_at: start + chrono::Duration::minutes(i as i64),
            })
            .collect()
    }

    fn results(rules: LeagueRules, xps: &[i32]) -> Vec<WeekResult> {
        let mut r = close_week(rules, members(xps));
        r.sort_by_key(|(_, rank, _)| *rank);
        r.into_iter().map(|(_, _, res)| res).collect()
    }

    const MIDDLE: LeagueRules = LeagueRules {
        promote_count: 10,
        demote_count: 5,
        is_top: false,
        is_bottom: false,
    };
    use WeekResult::*;

    #[test]
    fn week_starts_sunday_utc() {
        assert_eq!(
            league_week_start(at("2026-12-06T00:00:00Z")),
            "2026-12-06".parse().unwrap()
        ); // Sunday
        assert_eq!(
            league_week_start(at("2026-12-12T23:59:59Z")),
            "2026-12-06".parse().unwrap()
        ); // Saturday
        assert_eq!(
            league_week_start(at("2026-12-13T00:00:00Z")),
            "2026-12-13".parse().unwrap()
        );
    }

    #[test]
    fn full_cohort_uses_league_counts() {
        let xps: Vec<i32> = (1..=30).rev().map(|x| x * 10).collect();
        let r = results(MIDDLE, &xps);
        assert_eq!(r.iter().filter(|x| **x == Promoted).count(), 10);
        assert_eq!(r.iter().filter(|x| **x == Demoted).count(), 5);
        assert!(r[..10].iter().all(|x| *x == Promoted));
        assert!(r[25..].iter().all(|x| *x == Demoted));
    }

    #[test]
    fn small_cohort_moves_at_most_a_third_each_way() {
        assert_eq!(
            results(MIDDLE, &[60, 50, 40, 30, 20, 10]),
            vec![Promoted, Promoted, Stayed, Stayed, Demoted, Demoted]
        );
        assert_eq!(
            results(MIDDLE, &[10, 5]),
            vec![Stayed, Stayed],
            "2 people: a third rounds to 0"
        );
        assert_eq!(results(MIDDLE, &[10]), vec![Stayed]);
    }

    #[test]
    fn zero_xp_never_promotes_and_demotes() {
        assert_eq!(results(MIDDLE, &[0, 0, 0, 0, 0, 0]), vec![Demoted; 6]);
    }

    #[test]
    fn top_and_bottom_leagues() {
        let top = LeagueRules {
            is_top: true,
            ..MIDDLE
        };
        let bottom = LeagueRules {
            is_bottom: true,
            ..MIDDLE
        };
        assert_eq!(
            results(top, &[60, 50, 40, 30, 20, 10]),
            vec![Stayed, Stayed, Stayed, Stayed, Demoted, Demoted]
        );
        assert_eq!(
            results(bottom, &[60, 50, 40, 30, 20, 0]),
            vec![Promoted, Promoted, Stayed, Stayed, Stayed, Stayed]
        );
    }

    #[test]
    fn ties_go_to_whoever_joined_first() {
        let r = close_week(MIDDLE, members(&[50, 50, 50, 10, 10, 10]));
        let rank_of = |id: u128| {
            r.iter()
                .find(|(m, _, _)| *m == Uuid::from_u128(id))
                .unwrap()
                .1
        };
        assert_eq!((rank_of(1), rank_of(2), rank_of(3)), (1, 2, 3));
    }

    #[test]
    fn next_week_level() {
        assert_eq!(next_level(None, 1, 5), 1);
        assert_eq!(next_level(Some((2, Promoted)), 1, 5), 3);
        assert_eq!(next_level(Some((5, Promoted)), 1, 5), 5);
        assert_eq!(next_level(Some((2, Demoted)), 1, 5), 1);
        assert_eq!(next_level(Some((1, Demoted)), 1, 5), 1);
        assert_eq!(next_level(Some((3, Stayed)), 1, 5), 3);
    }
}
