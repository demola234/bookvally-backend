pub mod dto;
pub mod routes;

use utoipa::OpenApi;

use crate::http::dto::*;

#[derive(OpenApi)]
#[openapi(
    paths(
        routes::list_friends,
        routes::add_friend,
        routes::list_pending,
        routes::respond_friend,
        routes::remove_friend,
        routes::create_invite,
        routes::list_invites,
        routes::accept_invite,
        routes::list_notifications,
        routes::mark_read,
        routes::mark_all_read,
    ),
    components(schemas(
        FriendResponse,
        InviteResponse,
        NotificationResponse,
        AddFriendRequest,
        RespondFriendRequest,
        CreateInviteRequest,
    ))
)]
pub struct SocialApiDoc;
