use auth_kit::JwtAuthExtractor;
use axum::{
    extract::{Path, State},
    routing::get,
    Json, Router,
};
use cache::cache::{get_json, set_json};
use http_kit::{v1, ApiResponse, ErrorResponse, HttpError};
use kernel::AppError;
use uuid::Uuid;

use crate::adapters::repository::PgGamificationRepository;
use crate::application::{
    get_league_standing::GetLeagueStanding, ports::GamificationRepository,
    refresh_achievements::refresh_achievements,
};
use crate::domain::LeaderboardEntry;
use crate::http::dto::*;
use crate::wiring::GamificationState;

pub fn routes() -> Router<GamificationState> {
    v1(Router::new()
        .route("/gamification/me", get(game_state))
        .route("/gamification/achievements", get(list_achievements))
        .route("/gamification/league", get(league_standing))
        .route(
            "/gamification/league/{cohort_id}/leaderboard",
            get(leaderboard),
        ))
}

#[utoipa::path(
    get,
    summary = "Get my game state (XP and level)",
    path = "/v1/gamification/me",
    tag = "gamification",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "User game state (XP, level, gems)", body = inline(ApiResponse<GameStateResponse>)),
        (status = 401, description = "Unauthorized", body = ErrorResponse, example = json!({ "error": { "code": "UNAUTHORIZED", "detail": "missing or invalid bearer token" }, "status": 401, "message": "Unauthorized" })),
    )
)]
pub async fn game_state(
    State(state): State<GamificationState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
) -> Result<Json<ApiResponse<GameStateResponse>>, HttpError> {
    let user_id = *user.id().as_uuid();
    let gs = state
        .repo
        .get_game_state(user_id)
        .await
        .map_err(AppError::internal)
        .map_err(HttpError::from)?
        .unwrap_or(crate::domain::GameState {
            user_id,
            xp_total: 0,
            level: 1,
            gems: 0,
        });
    Ok(ApiResponse::ok(GameStateResponse::from(gs)))
}

#[utoipa::path(
    get,
    summary = "List my achievements",
    path = "/v1/gamification/achievements",
    tag = "gamification",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Every achievement with the user's progress (0 if not started), unlocked first", body = inline(ApiResponse<Vec<UserAchievementResponse>>)),
    )
)]
pub async fn list_achievements(
    State(state): State<GamificationState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
) -> Result<Json<ApiResponse<Vec<UserAchievementResponse>>>, HttpError> {
    let user_id = *user.id().as_uuid();
    // Refresh first: highlights, plans and streaks have no events of their
    // own, so this is where their progress catches up.
    let achievements = persistence::transaction(&state.pool, |db| async move {
        refresh_achievements(&db, user_id)
            .await
            .map_err(AppError::internal)?;
        PgGamificationRepository::with_db(db)
            .list_achievements(user_id)
            .await
            .map_err(AppError::internal)
    })
    .await
    .map_err(AppError::internal)
    .map_err(HttpError::from)?
    .map_err(HttpError::from)?;
    Ok(ApiResponse::ok(
        achievements
            .into_iter()
            .map(UserAchievementResponse::from)
            .collect(),
    ))
}

#[utoipa::path(
    get,
    summary = "Get my league standing",
    path = "/v1/gamification/league",
    tag = "gamification",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Current league standing", body = inline(ApiResponse<LeagueStandingResponse>)),
        (status = 404, description = "Not in a league yet", body = ErrorResponse, example = json!({ "error": { "code": "NOT_FOUND", "detail": "the requested resource was not found" }, "status": 404, "message": "Not found" })),
    )
)]
pub async fn league_standing(
    State(state): State<GamificationState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
) -> Result<Json<ApiResponse<LeagueStandingResponse>>, HttpError> {
    let user_id = *user.id().as_uuid();
    let uc = GetLeagueStanding {
        repository: state.repo.clone(),
    };
    let standing = uc
        .execute(user_id)
        .await
        .map_err(HttpError::from)?
        .ok_or_else(|| HttpError::from(AppError::not_found("league standing")))?;
    Ok(ApiResponse::ok(LeagueStandingResponse::from(standing)))
}

#[utoipa::path(
    get,
    summary = "Get cohort leaderboard",
    path = "/v1/gamification/league/{cohort_id}/leaderboard",
    tag = "gamification",
    security(("bearer_auth" = [])),
    params(("cohort_id" = Uuid, Path, description = "League cohort ID")),
    description = "Only members of the cohort can view it (others get 404). Ranks are final once the week has closed and live until then.",
    responses(
        (status = 200, description = "Cohort leaderboard", body = inline(ApiResponse<Vec<LeaderboardEntryResponse>>)),
    )
)]
pub async fn leaderboard(
    State(state): State<GamificationState>,
    JwtAuthExtractor(user): JwtAuthExtractor,
    Path(cohort_id): Path<Uuid>,
) -> Result<Json<ApiResponse<Vec<LeaderboardEntryResponse>>>, HttpError> {
    // A cohort's names and XP are for the people competing in it.
    let member = state
        .repo
        .is_cohort_member(cohort_id, *user.id().as_uuid())
        .await
        .map_err(AppError::internal)
        .map_err(HttpError::from)?;
    if !member {
        return Err(HttpError::from(AppError::not_found("league cohort")));
    }

    let key = format!("leaderboard:{cohort_id}");
    let mut redis = state.redis.clone();
    if let Ok(Some(cached)) = get_json::<Vec<LeaderboardEntry>>(&mut redis, &key).await {
        return Ok(ApiResponse::ok(
            cached
                .into_iter()
                .map(LeaderboardEntryResponse::from)
                .collect(),
        ));
    }
    let uc = GetLeagueStanding {
        repository: state.repo.clone(),
    };
    let board = uc.leaderboard(cohort_id).await.map_err(HttpError::from)?;
    let _ = set_json(&mut redis, &key, &board, 60).await;
    Ok(ApiResponse::ok(
        board
            .into_iter()
            .map(LeaderboardEntryResponse::from)
            .collect(),
    ))
}
