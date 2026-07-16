pub mod dto;
pub mod routes;

use http_kit::{ErrorDetail, ErrorResponse};
use utoipa::OpenApi;

use crate::http::dto::StreakResponse;

#[derive(OpenApi)]
#[openapi(
    paths(routes::get_my_streak, routes::get_user_streak),
    components(schemas(StreakResponse, ErrorResponse, ErrorDetail))
)]
pub struct StreaksApiDoc;
