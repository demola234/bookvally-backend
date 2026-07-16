use chrono::NaiveDate;
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::domain::Streak;

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StreakResponse {
    pub user_id: Uuid,
    pub current_length: i32,
    pub longest_length: i32,
    pub started_on: Option<NaiveDate>,
    pub last_extended_on: Option<NaiveDate>,
    pub freezes_equipped: i16,
    pub is_active: bool,
}

impl From<Streak> for StreakResponse {
    fn from(s: Streak) -> Self {
        let is_active = s.is_active();
        Self {
            user_id: s.user_id,
            current_length: s.current_length,
            longest_length: s.longest_length,
            started_on: s.started_on,
            last_extended_on: s.last_extended_on,
            freezes_equipped: s.freezes_equipped,
            is_active,
        }
    }
}
