pub mod dto;
pub mod routes;

use http_kit::{ErrorDetail, ErrorResponse};
use utoipa::OpenApi;

use crate::http::dto::*;

#[derive(OpenApi)]
#[openapi(
    paths(
        routes::search_books,
        routes::trending,
        routes::friends_now,
    ),
    components(schemas(
        BookSearchResponse,
        TrendingResponse,
        FriendNowResponse,
        ErrorResponse,
        ErrorDetail,
    ))
)]
pub struct DiscoverApiDoc;
