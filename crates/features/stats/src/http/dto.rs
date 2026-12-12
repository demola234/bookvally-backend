use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::domain::{
    BookPaceProjection, Dashboard, GenreStat, MonthSummary, StreakInfo, WeekSummary,
};

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct HistoryQuery {
    /// Number of periods to return (default: 12 for months, 8 for weeks)
    pub limit: Option<i64>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct BookPaceQuery {
    pub library_item_id: Uuid,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WeekSummaryResponse {
    pub week_start: NaiveDate,
    pub minutes: Decimal,
    pub pages: i32,
    pub sessions: i32,
    pub books_finished: i32,
    pub xp_earned: i32,
}

impl From<WeekSummary> for WeekSummaryResponse {
    fn from(w: WeekSummary) -> Self {
        Self {
            week_start: w.week_start,
            minutes: w.minutes,
            pages: w.pages,
            sessions: w.sessions,
            books_finished: w.books_finished,
            xp_earned: w.xp_earned,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MonthSummaryResponse {
    pub year: i16,
    pub month: i16,
    pub minutes: Decimal,
    pub pages: i32,
    pub sessions: i32,
    pub books_finished: i32,
    pub xp_earned: i32,
}

impl From<MonthSummary> for MonthSummaryResponse {
    fn from(m: MonthSummary) -> Self {
        Self {
            year: m.year,
            month: m.month,
            minutes: m.minutes,
            pages: m.pages,
            sessions: m.sessions,
            books_finished: m.books_finished,
            xp_earned: m.xp_earned,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GenreStatResponse {
    pub genre: String,
    pub books_read: i32,
    pub minutes: Decimal,
}

impl From<GenreStat> for GenreStatResponse {
    fn from(g: GenreStat) -> Self {
        Self {
            genre: g.genre,
            books_read: g.books_read,
            minutes: g.minutes,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StreakInfoResponse {
    pub current_length: i32,
    pub longest_length: i32,
}

impl From<StreakInfo> for StreakInfoResponse {
    fn from(s: StreakInfo) -> Self {
        Self {
            current_length: s.current_length,
            longest_length: s.longest_length,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DashboardResponse {
    pub user_id: Uuid,
    pub xp_total: i64,
    pub level: i32,
    pub books_finished_all_time: i32,
    pub streak: Option<StreakInfoResponse>,
    pub current_week: Option<WeekSummaryResponse>,
    pub recent_months: Vec<MonthSummaryResponse>,
    pub genre_breakdown: Vec<GenreStatResponse>,
}

impl From<Dashboard> for DashboardResponse {
    fn from(d: Dashboard) -> Self {
        Self {
            user_id: d.user_id,
            xp_total: d.xp_total,
            level: d.level,
            books_finished_all_time: d.books_finished_all_time,
            streak: d.streak.map(StreakInfoResponse::from),
            current_week: d.current_week.map(WeekSummaryResponse::from),
            recent_months: d
                .recent_months
                .into_iter()
                .map(MonthSummaryResponse::from)
                .collect(),
            genre_breakdown: d
                .genre_breakdown
                .into_iter()
                .map(GenreStatResponse::from)
                .collect(),
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BookPaceResponse {
    pub library_item_id: Uuid,
    pub avg_pages_per_day: Option<Decimal>,
    pub avg_minutes_per_day: Option<Decimal>,
    pub projected_finish_on: Option<NaiveDate>,
}

impl From<BookPaceProjection> for BookPaceResponse {
    fn from(p: BookPaceProjection) -> Self {
        Self {
            library_item_id: p.library_item_id,
            avg_pages_per_day: p.avg_pages_per_day,
            avg_minutes_per_day: p.avg_minutes_per_day,
            projected_finish_on: p.projected_finish_on,
        }
    }
}
