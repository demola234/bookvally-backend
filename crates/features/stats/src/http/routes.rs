use auth_kit::JwtAuthExtractor;
use axum::{
    extract::{Query, State},
    routing::get,
    Json, Router,
};
use http_kit::{v1, HttpError};

use crate::application::{
    get_dashboard::GetDashboard,
    ports::StatsRepository,
    project_analytics::ProjectAnalytics,
};
use crate::http::dto::*;
use crate::wiring::StatsState;

pub fn routes() -> Router<StatsState> {
    v1(Router::new()
        .route("/stats/dashboard", get(dashboard))
        .route("/stats/weekly", get(weekly_history))
        .route("/stats/monthly", get(monthly_history))
        .route("/stats/book-pace", get(book_pace)))
}

#[utoipa::path(
    get,
    path = "/v1/stats/dashboard",
    tag = "stats",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "User stats dashboard", body = DashboardResponse),
        (status = 401, description = "Unauthorized"),
    )
)]
pub async fn dashboard(
    State(state): State<StatsState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
) -> Result<Json<DashboardResponse>, HttpError> {
    let user_id = *user.id().as_uuid();
    let uc = GetDashboard { repository: state.repo.clone() };
    let dash = uc.execute(user_id).await.map_err(HttpError::from)?;
    Ok(Json(DashboardResponse::from(dash)))
}

#[utoipa::path(
    get,
    path = "/v1/stats/weekly",
    tag = "stats",
    security(("bearer_auth" = [])),
    params(HistoryQuery),
    responses(
        (status = 200, description = "Weekly reading history", body = Vec<WeekSummaryResponse>),
    )
)]
pub async fn weekly_history(
    State(state): State<StatsState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Query(q): Query<HistoryQuery>,
) -> Result<Json<Vec<WeekSummaryResponse>>, HttpError> {
    let user_id = *user.id().as_uuid();
    let weeks = q.limit.unwrap_or(8).clamp(1, 52);
    let rows = state
        .repo
        .get_weekly_history(user_id, weeks)
        .await
        .map_err(kernel::AppError::internal)
        .map_err(HttpError::from)?;
    Ok(Json(rows.into_iter().map(WeekSummaryResponse::from).collect()))
}

#[utoipa::path(
    get,
    path = "/v1/stats/monthly",
    tag = "stats",
    security(("bearer_auth" = [])),
    params(HistoryQuery),
    responses(
        (status = 200, description = "Monthly reading history", body = Vec<MonthSummaryResponse>),
    )
)]
pub async fn monthly_history(
    State(state): State<StatsState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Query(q): Query<HistoryQuery>,
) -> Result<Json<Vec<MonthSummaryResponse>>, HttpError> {
    let user_id = *user.id().as_uuid();
    let months = q.limit.unwrap_or(12).clamp(1, 24);
    let rows = state
        .repo
        .get_monthly_history(user_id, months)
        .await
        .map_err(kernel::AppError::internal)
        .map_err(HttpError::from)?;
    Ok(Json(rows.into_iter().map(MonthSummaryResponse::from).collect()))
}

#[utoipa::path(
    get,
    path = "/v1/stats/book-pace",
    tag = "stats",
    security(("bearer_auth" = [])),
    params(BookPaceQuery),
    responses(
        (status = 200, description = "Reading pace projection for a book", body = BookPaceResponse),
        (status = 404, description = "No projection data for this book yet"),
    )
)]
pub async fn book_pace(
    State(state): State<StatsState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Query(q): Query<BookPaceQuery>,
) -> Result<Json<BookPaceResponse>, HttpError> {
    let user_id = *user.id().as_uuid();
    let uc = ProjectAnalytics { repository: state.repo.clone() };
    let projection = uc
        .book_pace(user_id, q.library_item_id)
        .await
        .map_err(HttpError::from)?
        .ok_or_else(|| HttpError::from(kernel::AppError::not_found("book pace projection")))?;
    Ok(Json(BookPaceResponse::from(projection)))
}
