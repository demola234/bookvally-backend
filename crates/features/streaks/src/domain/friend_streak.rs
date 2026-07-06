use chrono::NaiveDate;
use uuid::Uuid;

pub struct FriendStreak {
    pub id: Uuid,
    pub user_low_id: Uuid,
    pub user_high_id: Uuid,
    pub current_length: i32,
    pub longest_length: i32,
    pub last_extended_on: Option<NaiveDate>,
}
