use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use kernel::AppError;

use crate::response::{ErrorDetail, ErrorResponse};

pub struct HttpError(pub AppError);

impl From<AppError> for HttpError {
    fn from(e: AppError) -> Self {
        Self(e)
    }
}

impl IntoResponse for HttpError {
    fn into_response(self) -> Response {
        let e = self.0;
        let (status, code, detail, message) = match &e {
            AppError::NotFound(m) => (StatusCode::NOT_FOUND, "NOT_FOUND", m.clone(), "Not found"),
            AppError::Unauthorized => (
                StatusCode::UNAUTHORIZED,
                "UNAUTHORIZED",
                "missing or invalid bearer token".to_string(),
                "Unauthorized",
            ),
            AppError::Forbidden => (
                StatusCode::FORBIDDEN,
                "FORBIDDEN",
                "you do not have permission to perform this action".to_string(),
                "Forbidden",
            ),
            AppError::UnprocessableEntity(m) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "UNPROCESSABLE_ENTITY",
                m.clone(),
                "Unprocessable entity",
            ),
            AppError::ServiceUnavailable(m) => (
                StatusCode::SERVICE_UNAVAILABLE,
                "SERVICE_UNAVAILABLE",
                m.clone(),
                "Service unavailable",
            ),
            AppError::Internal(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "INTERNAL_SERVER_ERROR",
                "an unexpected error occurred".to_string(),
                "Something went wrong",
            ),
        };

        match &e {
            AppError::Internal(err) => {
                tracing::error!(status = status.as_u16(), code, error = %err, "request failed")
            }
            AppError::Unauthorized | AppError::Forbidden => {
                tracing::warn!(status = status.as_u16(), code, detail = %detail, "request rejected")
            }
            AppError::ServiceUnavailable(_) => {
                tracing::warn!(status = status.as_u16(), code, detail = %detail, "request failed")
            }
            AppError::NotFound(_) | AppError::UnprocessableEntity(_) => {
                tracing::info!(status = status.as_u16(), code, detail = %detail, "request failed")
            }
        }

        let body = ErrorResponse {
            error: ErrorDetail {
                code: code.to_string(),
                detail,
            },
            status: status.as_u16() as i32,
            message: message.to_string(),
        };
        (status, Json(body)).into_response()
    }
}
