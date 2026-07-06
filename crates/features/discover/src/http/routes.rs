use auth_kit::JwtAuthExtractor;
use axum::{
    extract::{Query, State},
    routing::get,
    Json, Router,
};
use http_kit::{v1, HttpError};

use crate::application::{
    get_friends_now::GetFriendsNow,
    get_trending::GetTrending,
    search_books::SearchBooks,
};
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
    path = "/v1/discover/search",
    tag = "discover",
    params(SearchQuery),
    responses(
        (status = 200, description = "Book search results", body = Vec<BookSearchResponse>),
        (status = 422, description = "Blank query"),
    )
)]
pub async fn search_books(
    State(state): State<DiscoverState>,
    Query(q): Query<SearchQuery>,
) -> Result<Json<Vec<BookSearchResponse>>, HttpError> {
    let uc = SearchBooks { repository: state.repo.clone() };
    let results = uc.execute(q.q, q.limit, q.offset).await.map_err(HttpError::from)?;
    Ok(Json(results.into_iter().map(BookSearchResponse::from).collect()))
}

#[utoipa::path(
    get,
    path = "/v1/discover/trending",
    tag = "discover",
    responses(
        (status = 200, description = "Trending books in the last 24 hours", body = Vec<TrendingResponse>),
    )
)]
pub async fn trending(
    State(state): State<DiscoverState>,
) -> Result<Json<Vec<TrendingResponse>>, HttpError> {
    let uc = GetTrending { repository: state.repo.clone() };
    let results = uc.execute().await.map_err(HttpError::from)?;
    Ok(Json(results.into_iter().map(TrendingResponse::from).collect()))
}

#[utoipa::path(
    get,
    path = "/v1/discover/friends-now",
    tag = "discover",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Friends currently reading (active within 30 min)", body = Vec<FriendNowResponse>),
        (status = 401, description = "Unauthorized"),
    )
)]
pub async fn friends_now(
    State(state): State<DiscoverState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
) -> Result<Json<Vec<FriendNowResponse>>, HttpError> {
    let user_id = *user.id().as_uuid();
    let uc = GetFriendsNow { repository: state.repo.clone() };
    let results = uc.execute(user_id).await.map_err(HttpError::from)?;
    Ok(Json(results.into_iter().map(FriendNowResponse::from).collect()))
}
