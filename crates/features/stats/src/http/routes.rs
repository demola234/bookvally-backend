use auth_kit::JwtAuthExtractor;
use axum::{
    extract::{Query, State},
    routing::get,
    Json, Router,
};
use cache::cache::{get_json, set_json};
use http_kit::{v1, ApiResponse, ErrorResponse, HttpError};

use crate::application::{
    get_dashboard::GetDashboard, ports::StatsRepository, project_analytics::ProjectAnalytics,
};
use crate::domain::Dashboard;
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
    summary = "Get stats dashboard",
    path = "/v1/stats/dashboard",
    tag = "stats",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "User stats dashboard", body = inline(ApiResponse<DashboardResponse>)),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
    )
)]
pub async fn dashboard(
    State(state): State<StatsState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
) -> Result<Json<ApiResponse<DashboardResponse>>, HttpError> {
    let user_id = *user.id().as_uuid();
    let key = format!("stats:dashboard:{user_id}");
    let mut redis = state.redis.clone();
    if let Ok(Some(cached)) = get_json::<Dashboard>(&mut redis, &key).await {
        return Ok(ApiResponse::ok(DashboardResponse::from(cached)));
    }
    let uc = GetDashboard {
        repository: state.repo.clone(),
    };
    let dash = uc.execute(user_id).await.map_err(HttpError::from)?;
    let _ = set_json(&mut redis, &key, &dash, 600).await;
    Ok(ApiResponse::ok(DashboardResponse::from(dash)))
}

#[utoipa::path(
    get,
    summary = "Get weekly reading history",
    path = "/v1/stats/weekly",
    tag = "stats",
    security(("bearer_auth" = [])),
    params(HistoryQuery),
    responses(
        (status = 200, description = "Weekly reading history", body = inline(ApiResponse<Vec<WeekSummaryResponse>>)),
    )
)]
pub async fn weekly_history(
    State(state): State<StatsState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Query(q): Query<HistoryQuery>,
) -> Result<Json<ApiResponse<Vec<WeekSummaryResponse>>>, HttpError> {
    let user_id = *user.id().as_uuid();
    let weeks = q.limit.unwrap_or(8).clamp(1, 52);
    let rows = state
        .repo
        .get_weekly_history(user_id, weeks)
        .await
        .map_err(kernel::AppError::internal)
        .map_err(HttpError::from)?;
    Ok(ApiResponse::ok(
        rows.into_iter().map(WeekSummaryResponse::from).collect(),
    ))
}

#[utoipa::path(
    get,
    summary = "Get monthly reading history",
    path = "/v1/stats/monthly",
    tag = "stats",
    security(("bearer_auth" = [])),
    params(HistoryQuery),
    responses(
        (status = 200, description = "Monthly reading history", body = inline(ApiResponse<Vec<MonthSummaryResponse>>)),
    )
)]
pub async fn monthly_history(
    State(state): State<StatsState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Query(q): Query<HistoryQuery>,
) -> Result<Json<ApiResponse<Vec<MonthSummaryResponse>>>, HttpError> {
    let user_id = *user.id().as_uuid();
    let months = q.limit.unwrap_or(12).clamp(1, 24);
    let rows = state
        .repo
        .get_monthly_history(user_id, months)
        .await
        .map_err(kernel::AppError::internal)
        .map_err(HttpError::from)?;
    Ok(ApiResponse::ok(
        rows.into_iter().map(MonthSummaryResponse::from).collect(),
    ))
}

#[utoipa::path(
    get,
    summary = "Get book pace projection",
    path = "/v1/stats/book-pace",
    tag = "stats",
    security(("bearer_auth" = [])),
    params(BookPaceQuery),
    responses(
        (status = 200, description = "Pace over the last 14 days (or since the first session) and projected finish date. Averages are null with no recent reading; the date is null when finished, the page count is unknown, or there is no pace", body = inline(ApiResponse<BookPaceResponse>)),
        (status = 404, description = "Not a book on your shelf", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "the requested resource was not found" }, "status": 404, "message": "Not found" })),
    )
)]
pub async fn book_pace(
    State(state): State<StatsState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Query(q): Query<BookPaceQuery>,
) -> Result<Json<ApiResponse<BookPaceResponse>>, HttpError> {
    let user_id = *user.id().as_uuid();
    let uc = ProjectAnalytics {
        repository: state.repo.clone(),
    };
    let projection = uc
        .book_pace(user_id, q.library_item_id)
        .await
        .map_err(HttpError::from)?
        .ok_or_else(|| HttpError::from(kernel::AppError::not_found("library item")))?;
    Ok(ApiResponse::ok(BookPaceResponse::from(projection)))
}
