use auth_kit::JwtAuthExtractor;
use axum::{
    extract::{Query, State},
    routing::get,
    Router,
};
use cache::cache::{get_json, set_json};
use http_kit::{v1, ApiResponse, ErrorResponse, HttpError};

use crate::application::{
    get_friends_now::GetFriendsNow, get_trending::GetTrending, search_books::SearchBooks,
};
use crate::domain::{BookSearchResult, TrendingEntry};
use crate::http::dto::*;
use crate::wiring::DiscoverState;

pub fn routes() -> Router<DiscoverState> {
    v1(Router::new()
        .route("/discover/search", get(search_books))
        .route("/discover/trending", get(trending))
        .route("/discover/friends-now", get(friends_now)))
}

#[utoipa::path(
    get,
    summary = "Search books",
    path = "/v1/discover/search",
    tag = "discover",
    params(SearchQuery),
    description = "Searches books you can discover: public-domain books, your own books, and titles held by at least 3 users. Other users' private uploads never appear.",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Book search results", body = inline(ApiResponse<Vec<BookSearchResponse>>)),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
        (status = 422, description = "Blank query", body = ErrorResponse, example = json!({ "error": { "code": "UNPROCESSABLE_ENTITY", "detail": "validation failed: check request body" }, "status": 422, "message": "Unprocessable entity" })),
    )
)]
pub async fn search_books(
    State(state): State<DiscoverState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Query(q): Query<SearchQuery>,
) -> Result<axum::Json<ApiResponse<Vec<BookSearchResponse>>>, HttpError> {
    let viewer = *user.id().as_uuid();
    // Results depend on the viewer (their own books), so the cache does too.
    let key = format!(
        "discover:search:{viewer}:{}:{}:{}",
        q.q,
        q.limit.unwrap_or(20),
        q.offset.unwrap_or(0)
    );
    let mut redis = state.redis.clone();
    if let Ok(Some(cached)) = get_json::<Vec<BookSearchResult>>(&mut redis, &key).await {
        return Ok(ApiResponse::ok(
            cached.into_iter().map(BookSearchResponse::from).collect(),
        ));
    }
    let uc = SearchBooks {
        repository: state.repo.clone(),
    };
    let results = uc
        .execute(viewer, q.q, q.limit, q.offset)
        .await
        .map_err(HttpError::from)?;
    let _ = set_json(&mut redis, &key, &results, 120).await;
    Ok(ApiResponse::ok(
        results.into_iter().map(BookSearchResponse::from).collect(),
    ))
}

#[utoipa::path(
    get,
    summary = "Get trending books",
    path = "/v1/discover/trending",
    tag = "discover",
    responses(
        (status = 200, description = "Books read by at least 3 different people in the last 24 hours", body = inline(ApiResponse<Vec<TrendingResponse>>)),
    )
)]
pub async fn trending(
    State(state): State<DiscoverState>,
) -> Result<axum::Json<ApiResponse<Vec<TrendingResponse>>>, HttpError> {
    let mut redis = state.redis.clone();
    if let Ok(Some(cached)) = get_json::<Vec<TrendingEntry>>(&mut redis, "discover:trending").await
    {
        return Ok(ApiResponse::ok(
            cached.into_iter().map(TrendingResponse::from).collect(),
        ));
    }
    let uc = GetTrending {
        repository: state.repo.clone(),
    };
    let results = uc.execute().await.map_err(HttpError::from)?;
    let _ = set_json(&mut redis, "discover:trending", &results, 300).await;
    Ok(ApiResponse::ok(
        results.into_iter().map(TrendingResponse::from).collect(),
    ))
}

#[utoipa::path(
    get,
    summary = "Get friends reading now",
    path = "/v1/discover/friends-now",
    tag = "discover",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Friends currently reading (active within 30 min)", body = inline(ApiResponse<Vec<FriendNowResponse>>)),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
    )
)]
pub async fn friends_now(
    State(state): State<DiscoverState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
) -> Result<axum::Json<ApiResponse<Vec<FriendNowResponse>>>, HttpError> {
    let user_id = *user.id().as_uuid();
    let uc = GetFriendsNow {
        repository: state.repo.clone(),
    };
    let results = uc.execute(user_id).await.map_err(HttpError::from)?;
    Ok(ApiResponse::ok(
        results.into_iter().map(FriendNowResponse::from).collect(),
    ))
}
