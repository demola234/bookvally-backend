pub mod cursor;
pub mod dto;
pub mod routes;

use http_kit::{ErrorDetail, ErrorResponse};
use utoipa::OpenApi;

use crate::domain::Category;
use crate::http::dto::*;

#[derive(OpenApi)]
#[openapi(
    paths(
        routes::list_notifications,
        routes::unread_count,
        routes::mark_seen,
        routes::mark_read,
        routes::mark_all_read,
        routes::delete_notification,
        routes::get_preferences,
        routes::update_preferences,
        routes::legacy_list_notifications,
        routes::legacy_mark_read,
        routes::legacy_mark_all_read,
    ),
    components(schemas(
        Category,
        NotificationResponse,
        NotificationPageResponse,
        UnreadCountResponse,
        CategoryPreferenceResponse,
        QuietHoursDto,
        PreferencesResponse,
        CategoryPreferenceUpdate,
        UpdatePreferencesRequest,
        ErrorResponse,
        ErrorDetail,
    ))
)]
pub struct NotificationsApiDoc;
