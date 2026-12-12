pub mod dto;
pub mod routes;

use dto::*;
use http_kit::{ErrorDetail, ErrorResponse};
use routes::*;
use utoipa::OpenApi;

#[derive(OpenApi)]
#[openapi(
    paths(
        login_oauth,
        refresh_token,
        revoke_session,
        register_device,
        unregister_device,
        delete_account
    ),
    components(schemas(
        OAuthLoginRequest,
        RefreshRequest,
        RevokeRequest,
        RegisterDeviceRequest,
        UnregisterDeviceRequest,
        TokenResponse,
        ErrorResponse,
        ErrorDetail,
    ))
)]
pub struct AuthApiDoc;
