pub mod dto;
pub mod routes;

use utoipa::OpenApi;

use crate::http::dto::*;

#[derive(OpenApi)]
#[openapi(
    paths(
        routes::dashboard,
        routes::weekly_history,
        routes::monthly_history,
        routes::book_pace,
    ),
    components(schemas(
        DashboardResponse,
        WeekSummaryResponse,
        MonthSummaryResponse,
        GenreStatResponse,
        StreakInfoResponse,
        BookPaceResponse,
    ))
)]
pub struct StatsApiDoc;
