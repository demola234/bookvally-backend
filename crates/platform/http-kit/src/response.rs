use axum::Json;
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct ApiResponse<T: Serialize> {
    pub data: T,
    /// HTTP status code mirrored in the body for client convenience.
    #[schema(example = 200, minimum = 100, maximum = 599)]
    pub status: i32,
    /// Human-readable outcome description.
    #[schema(example = "success")]
    pub message: String,
}

impl<T: Serialize> ApiResponse<T> {
    pub fn ok(data: T) -> Json<Self> {
        Json(Self {
            data,
            status: 200,
            message: "success".to_string(),
        })
    }

    pub fn ok_with_message(data: T, message: impl Into<String>) -> Json<Self> {
        Json(Self {
            data,
            status: 200,
            message: message.into(),
        })
    }

    /// The enveloped body with an explicit status, e.g. 201 for a new record
    /// and 200 for a replayed request.
    pub fn with_status(
        status: axum::http::StatusCode,
        data: T,
    ) -> (axum::http::StatusCode, Json<Self>) {
        let message = if status == axum::http::StatusCode::CREATED {
            "created"
        } else {
            "success"
        };
        (
            status,
            Json(Self {
                data,
                status: status.as_u16() as i32,
                message: message.to_string(),
            }),
        )
    }

    /// A 201 response: the status code plus the enveloped body.
    pub fn created(data: T) -> (axum::http::StatusCode, Json<Self>) {
        (
            axum::http::StatusCode::CREATED,
            Json(Self {
                data,
                status: 201,
                message: "created".to_string(),
            }),
        )
    }
}

/// Inner error detail — machine-readable code + human-readable detail.
#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorDetail {
    /// Machine-readable error code, e.g. `NOT_FOUND`, `UNAUTHORIZED`.
    #[schema(example = "NOT_FOUND")]
    pub code: String,
    /// Human-readable description of what went wrong.
    #[schema(example = "the requested resource was not found")]
    pub detail: String,
}

/// Standard error envelope returned on all non-2xx responses.
#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorResponse {
    pub error: ErrorDetail,
    /// HTTP status code mirrored in the body.
    #[schema(example = 404, minimum = 100, maximum = 599)]
    pub status: i32,
    /// Human-readable outcome description.
    #[schema(example = "Not found")]
    pub message: String,
}
