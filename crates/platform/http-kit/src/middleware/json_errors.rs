use axum::body::{to_bytes, Body};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::Response;

use crate::response::{ErrorDetail, ErrorResponse};

/// Longest framework error text kept as the `detail`.
const MAX_DETAIL_BYTES: usize = 2048;

/// Rewrites error responses that aren't JSON (axum's extractor rejections,
/// unknown routes, wrong methods, the rate limiter) into [`ErrorResponse`],
/// so every non-2xx body has the same shape. Status and headers such as
/// `Retry-After` are kept. Use with `axum::middleware::map_response`.
pub async fn json_errors(response: Response) -> Response {
    let status = response.status();
    if !(status.is_client_error() || status.is_server_error()) || is_json(&response) {
        return response;
    }

    let (mut parts, body) = response.into_parts();
    let text = to_bytes(body, MAX_DETAIL_BYTES)
        .await
        .map(|b| String::from_utf8_lossy(&b).trim().to_string())
        .unwrap_or_default();
    let retry_after = parts
        .headers
        .get(header::RETRY_AFTER)
        .or_else(|| parts.headers.get("x-ratelimit-after"))
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok())
        // The limiter rounds down; "retry after 0s" would invite a hot loop.
        .map(|secs| secs.max(1).to_string());

    let body = error_body(status, &text, retry_after.as_deref());
    if status == StatusCode::TOO_MANY_REQUESTS {
        if let Some(v) = retry_after.and_then(|s| HeaderValue::from_str(&s).ok()) {
            parts.headers.insert(header::RETRY_AFTER, v);
        }
    }
    parts.headers.remove(header::CONTENT_LENGTH);
    parts.headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    let bytes = serde_json::to_vec(&body).expect("error body serializes");
    Response::from_parts(parts, Body::from(bytes))
}

fn is_json(response: &Response) -> bool {
    response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| {
            ct.starts_with("application/json") || ct.starts_with("application/problem+json")
        })
}

pub(crate) fn error_body(
    status: StatusCode,
    text: &str,
    retry_after: Option<&str>,
) -> ErrorResponse {
    // Sentence case, like the errors handlers return ("Not found").
    let reason = sentence_case(status.canonical_reason().unwrap_or("Error"));
    let code = match status {
        StatusCode::INTERNAL_SERVER_ERROR => "INTERNAL_SERVER_ERROR".to_string(),
        s => s
            .canonical_reason()
            .unwrap_or("ERROR")
            .to_ascii_uppercase()
            .replace([' ', '-'], "_")
            .replace('\'', ""),
    };
    let detail = if status == StatusCode::TOO_MANY_REQUESTS {
        match retry_after {
            Some(secs) => format!("rate limit exceeded; retry after {secs}s"),
            None => "rate limit exceeded".to_string(),
        }
    } else if status.is_server_error() || text.is_empty() {
        // Framework text for 5xx may describe internals.
        default_detail(status).to_string()
    } else {
        text.to_string()
    };
    ErrorResponse {
        error: ErrorDetail { code, detail },
        status: status.as_u16() as i32,
        message: reason,
    }
}

fn sentence_case(s: &str) -> String {
    let lower = s.to_ascii_lowercase();
    let mut chars = lower.chars();
    chars
        .next()
        .map(|c| c.to_ascii_uppercase().to_string() + chars.as_str())
        .unwrap_or_default()
}

fn default_detail(status: StatusCode) -> &'static str {
    match status {
        StatusCode::NOT_FOUND => "no route matches this path",
        StatusCode::METHOD_NOT_ALLOWED => "this path does not support the request method",
        StatusCode::PAYLOAD_TOO_LARGE => "the request body is too large",
        StatusCode::INTERNAL_SERVER_ERROR => "an unexpected error occurred",
        s if s.is_server_error() => "the server could not handle the request",
        _ => "the request could not be processed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::response::IntoResponse;

    async fn rewrite(response: Response) -> (StatusCode, serde_json::Value, Option<String>) {
        let out = json_errors(response).await;
        let status = out.status();
        let retry = out
            .headers()
            .get(header::RETRY_AFTER)
            .map(|v| v.to_str().unwrap().to_owned());
        assert_eq!(out.headers()[header::CONTENT_TYPE], "application/json");
        let body = to_bytes(out.into_body(), 10_000).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap(), retry)
    }

    #[tokio::test]
    async fn plain_text_rejections_become_the_error_envelope() {
        let (status, body, _) = rewrite(
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                "Failed to deserialize the JSON body into the target type: missing field `title`",
            )
                .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["error"]["code"], "UNPROCESSABLE_ENTITY");
        assert!(body["error"]["detail"]
            .as_str()
            .unwrap()
            .contains("missing field `title`"));
        assert_eq!(body["status"], 422);
    }

    #[tokio::test]
    async fn empty_404_and_405_get_a_code_and_detail() {
        let (_, body, _) = rewrite(StatusCode::NOT_FOUND.into_response()).await;
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        assert_eq!(body["message"], "Not found");
        let (_, body, _) = rewrite(StatusCode::METHOD_NOT_ALLOWED.into_response()).await;
        assert_eq!(body["error"]["code"], "METHOD_NOT_ALLOWED");
    }

    #[tokio::test]
    async fn rate_limit_keeps_retry_after() {
        let mut r = (
            StatusCode::TOO_MANY_REQUESTS,
            "Too Many Requests! Wait for 3s",
        )
            .into_response();
        r.headers_mut()
            .insert("x-ratelimit-after", HeaderValue::from_static("3"));
        let (status, body, retry) = rewrite(r).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(body["error"]["code"], "TOO_MANY_REQUESTS");
        assert_eq!(
            body["error"]["detail"],
            "rate limit exceeded; retry after 3s"
        );
        assert_eq!(retry.as_deref(), Some("3"));
    }

    #[tokio::test]
    async fn server_error_text_is_not_leaked() {
        let (_, body, _) = rewrite(
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "panicked at src/db.rs:42",
            )
                .into_response(),
        )
        .await;
        assert_eq!(body["error"]["code"], "INTERNAL_SERVER_ERROR");
        assert_eq!(body["error"]["detail"], "an unexpected error occurred");
    }

    #[tokio::test]
    async fn json_and_success_responses_pass_through() {
        let ok = json_errors((StatusCode::OK, "fine").into_response()).await;
        assert_eq!(
            ok.headers()[header::CONTENT_TYPE],
            "text/plain; charset=utf-8"
        );
        let json = json_errors(
            (
                StatusCode::NOT_FOUND,
                axum::Json(serde_json::json!({"error": {"code": "NOT_FOUND"}})),
            )
                .into_response(),
        )
        .await;
        let body = to_bytes(json.into_body(), 1000).await.unwrap();
        assert_eq!(&body[..], br#"{"error":{"code":"NOT_FOUND"}}"#);
    }
}
