pub mod analytics_snapshot;
pub mod dashboard;

pub use analytics_snapshot::{project_pace, BookPaceProjection, PaceInput};
pub use dashboard::{Dashboard, GenreStat, MonthSummary, StreakInfo, WeekSummary};
