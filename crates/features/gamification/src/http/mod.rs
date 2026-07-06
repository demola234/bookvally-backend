pub mod dto;
pub mod routes;

use http_kit::{ErrorDetail, ErrorResponse};
use utoipa::OpenApi;

use crate::http::dto::*;

#[derive(OpenApi)]
#[openapi(
    paths(
        routes::game_state,
        routes::list_achievements,
        routes::league_standing,
        routes::leaderboard,
    ),
    components(schemas(
        GameStateResponse,
        UserAchievementResponse,
        LeagueStandingResponse,
        LeaderboardEntryResponse,
        ErrorResponse,
        ErrorDetail,
    ))
)]
pub struct GamificationApiDoc;
