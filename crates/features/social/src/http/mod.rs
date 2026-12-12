pub mod dto;
pub mod routes;

use http_kit::{ErrorDetail, ErrorResponse};
use utoipa::OpenApi;

use crate::http::dto::*;

#[derive(OpenApi)]
#[openapi(
    paths(
        routes::list_friends,
        routes::add_friend,
        routes::list_pending,
        routes::find_user,
        routes::respond_friend,
        routes::remove_friend,
        routes::create_invite,
        routes::list_invites,
        routes::accept_invite,
    ),
    components(schemas(
        FriendResponse,
        InviteResponse,
        AcceptInviteResponse,
        UserCardResponse,
        AddFriendRequest,
        RespondFriendRequest,
        CreateInviteRequest,
        ErrorResponse,
        ErrorDetail,
    ))
)]
pub struct SocialApiDoc;
