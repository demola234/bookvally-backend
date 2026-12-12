use chrono::NaiveDate;
use rust_decimal::Decimal;
use uuid::Uuid;

pub struct BookPaceProjection {
    pub library_item_id: Uuid,
    pub avg_pages_per_day: Option<Decimal>,
    pub avg_minutes_per_day: Option<Decimal>,
    pub projected_finish_on: Option<NaiveDate>,
}

/// Days of recent reading the pace averages over.
pub const PACE_WINDOW_DAYS: i64 = 14;

/// What the pace projection needs about one book on the shelf.
pub struct PaceInput {
    pub library_item_id: Uuid,
    pub finished: bool,
    pub current_page: i32,
    pub progress_pct: Decimal,
    pub total_pages: Option<i32>,
    /// The user's local today.
    pub today: NaiveDate,
    /// Per local day of reading: (day, pages, minutes).
    pub days: Vec<(NaiveDate, i64, Decimal)>,
}

/// Average pages and minutes per calendar day over the last 14 days (or since
/// the first session, if more recent), and the finish date at that pace.
/// Averages are `None` with no reading in the window; the date is `None` when
/// finished, the length is unknown, or the pace is zero.
pub fn project_pace(input: &PaceInput) -> BookPaceProjection {
    let first_day = input.days.iter().map(|(d, _, _)| *d).min();
    let averages = first_day.and_then(|first| {
        let span = ((input.today - first).num_days() + 1).clamp(1, PACE_WINDOW_DAYS);
        let window_start = input.today - chrono::Duration::days(span - 1);
        let (pages, minutes) = input
            .days
            .iter()
            .filter(|(d, _, _)| *d >= window_start && *d <= input.today)
            .fold((0i64, Decimal::ZERO), |(p, m), (_, dp, dm)| {
                (p + dp, m + dm)
            });
        if pages == 0 && minutes.is_zero() {
            return None;
        }
        let span = Decimal::from(span);
        Some((
            (Decimal::from(pages) / span).round_dp(2),
            (minutes / span).round_dp(2),
        ))
    });

    let remaining = input.total_pages.filter(|t| *t > 0).map(|total| {
        let by_pct = (input.progress_pct * Decimal::from(total) / Decimal::from(100))
            .round()
            .try_into()
            .unwrap_or(0i64);
        let read = (input.current_page as i64).max(by_pct);
        (total as i64 - read).max(0)
    });

    let projected_finish_on = match (input.finished, remaining, averages) {
        (false, Some(left), Some((pages_per_day, _)))
            if left > 0 && pages_per_day > Decimal::ZERO =>
        {
            let days = (Decimal::from(left) / pages_per_day).ceil();
            i64::try_from(days)
                .ok()
                .map(|d| input.today + chrono::Duration::days(d))
        }
        _ => None,
    };

    BookPaceProjection {
        library_item_id: input.library_item_id,
        avg_pages_per_day: averages.map(|(p, _)| p),
        avg_minutes_per_day: averages.map(|(_, m)| m),
        projected_finish_on,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn input(days: Vec<(&str, i64, i64)>) -> PaceInput {
        PaceInput {
            library_item_id: Uuid::nil(),
            finished: false,
            current_page: 100,
            progress_pct: Decimal::ZERO,
            total_pages: Some(300),
            today: d("2026-12-11"),
            days: days
                .into_iter()
                .map(|(day, p, m)| (d(day), p, Decimal::from(m)))
                .collect(),
        }
    }

    #[test]
    fn averages_since_the_first_session_and_projects() {
        // Started 4 days ago (span 5 days), 100 pages read: 20/day, 200 left.
        let p = project_pace(&input(vec![("2026-12-07", 60, 60), ("2026-12-10", 40, 40)]));
        assert_eq!(p.avg_pages_per_day, Some(Decimal::from(20)));
        assert_eq!(p.avg_minutes_per_day, Some(Decimal::from(20)));
        assert_eq!(p.projected_finish_on, Some(d("2026-12-21")));
    }

    #[test]
    fn only_the_last_14_days_count() {
        let p = project_pace(&input(vec![
            ("2026-11-01", 500, 500),
            ("2026-12-11", 28, 28),
        ]));
        assert_eq!(p.avg_pages_per_day, Some(Decimal::from(2)));
    }

    #[test]
    fn nothing_recent_means_no_pace() {
        let p = project_pace(&input(vec![("2026-11-01", 50, 50)]));
        assert_eq!(p.avg_pages_per_day, None);
        assert_eq!(p.projected_finish_on, None);
        assert_eq!(project_pace(&input(vec![])).avg_pages_per_day, None);
    }

    #[test]
    fn progress_percent_counts_when_ahead_of_the_page() {
        let mut i = input(vec![("2026-12-11", 10, 10)]);
        i.current_page = 0;
        i.progress_pct = Decimal::from(90); // 270 of 300 read, 30 left at 10/day
        assert_eq!(project_pace(&i).projected_finish_on, Some(d("2026-12-14")));
    }

    #[test]
    fn no_date_when_finished_or_length_unknown() {
        let mut i = input(vec![("2026-12-11", 10, 10)]);
        i.finished = true;
        assert_eq!(project_pace(&i).projected_finish_on, None);
        let mut i = input(vec![("2026-12-11", 10, 10)]);
        i.total_pages = None;
        assert_eq!(project_pace(&i).projected_finish_on, None);
        assert!(project_pace(&i).avg_pages_per_day.is_some());
    }
}
