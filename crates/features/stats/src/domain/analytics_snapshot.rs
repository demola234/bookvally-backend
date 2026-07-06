use chrono::NaiveDate;
use rust_decimal::Decimal;
use uuid::Uuid;

pub struct BookPaceProjection {
    pub library_item_id: Uuid,
    pub avg_pages_per_day: Option<Decimal>,
    pub avg_minutes_per_day: Option<Decimal>,
    pub projected_finish_on: Option<NaiveDate>,
}
