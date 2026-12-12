use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeekSummary {
    pub week_start: NaiveDate,
    pub minutes: Decimal,
    pub pages: i32,
    pub sessions: i32,
    pub books_finished: i32,
    pub xp_earned: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonthSummary {
    pub year: i16,
    pub month: i16,
    pub minutes: Decimal,
    pub pages: i32,
    pub sessions: i32,
    pub books_finished: i32,
    pub xp_earned: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenreStat {
    pub genre: String,
    pub books_read: i32,
    pub minutes: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreakInfo {
    pub current_length: i32,
    pub longest_length: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Dashboard {
    pub user_id: Uuid,
    pub streak: Option<StreakInfo>,
    pub current_week: Option<WeekSummary>,
    pub recent_months: Vec<MonthSummary>,
    pub genre_breakdown: Vec<GenreStat>,
    pub xp_total: i64,
    pub level: i32,
    pub books_finished_all_time: i32,
}
