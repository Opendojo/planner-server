//! Typed API error with JSON:API + RFC 9457 response mapping (G4).

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

use super::jsonapi::error_body;

/// A typed API error that maps to a JSON:API `errors` array with a
/// deterministic `type` URI, human `title`, `status`, and safe `detail`.
#[derive(Debug, Clone, Copy)]
pub enum ApiError {
    /// `401` — missing or invalid Bearer key.
    Unauthorized,
    /// `403` — the key is valid but lacks the scope for this method.
    Forbidden,
    /// `400` — invalid request body or missing required header.
    BadRequest,
    /// `404` — the requested resource was not found.
    NotFound,
    /// `409` — illegal status transition or domain-level conflict.
    Conflict,
    /// `412` — ETag / `If-Match` version mismatch.
    PreconditionFailed,
    /// `429` — rate limit exceeded.
    TooManyRequests,
    /// `415` — request body media type is not `application/vnd.api+json`.
    UnsupportedMediaType,
    /// `501` — route scaffolded but handler not yet implemented.
    NotImplemented,
    /// `500` — unexpected internal error (details go to logs, not client).
    Internal,
}

impl ApiError {
    /// The HTTP status code for this error variant.
    pub fn status(&self) -> StatusCode {
        match self {
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::Forbidden => StatusCode::FORBIDDEN,
            Self::BadRequest => StatusCode::BAD_REQUEST,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Conflict => StatusCode::CONFLICT,
            Self::PreconditionFailed => StatusCode::PRECONDITION_FAILED,
            Self::TooManyRequests => StatusCode::TOO_MANY_REQUESTS,
            Self::UnsupportedMediaType => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Self::NotImplemented => StatusCode::NOT_IMPLEMENTED,
            Self::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    /// The machine-readable `type` URI segment (kebab-case).
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Unauthorized => "unauthorized",
            Self::Forbidden => "forbidden",
            Self::BadRequest => "bad-request",
            Self::NotFound => "not-found",
            Self::Conflict => "conflict",
            Self::PreconditionFailed => "precondition-failed",
            Self::TooManyRequests => "too-many-requests",
            Self::UnsupportedMediaType => "unsupported-media-type",
            Self::NotImplemented => "not-implemented",
            Self::Internal => "internal-error",
        }
    }

    /// Human-readable short `title` (RFC 9457).
    pub fn title(&self) -> &'static str {
        match self {
            Self::Unauthorized => "Unauthorized",
            Self::Forbidden => "Forbidden",
            Self::BadRequest => "Bad Request",
            Self::NotFound => "Not Found",
            Self::Conflict => "Conflict",
            Self::PreconditionFailed => "Precondition Failed",
            Self::TooManyRequests => "Too Many Requests",
            Self::UnsupportedMediaType => "Unsupported Media Type",
            Self::NotImplemented => "Not Implemented",
            Self::Internal => "Internal Error",
        }
    }

    /// Safe, client-facing `detail` message.
    pub fn detail(&self) -> &'static str {
        match self {
            Self::Unauthorized => "Missing or invalid Bearer key",
            Self::Forbidden => "This API key lacks the required scope for this method",
            Self::BadRequest => "Request is invalid or malformed",
            Self::NotFound => "The requested task was not found",
            Self::Conflict => "Illegal status transition",
            Self::PreconditionFailed => "Version mismatch (If-Match)",
            Self::TooManyRequests => "Rate limit exceeded",
            Self::UnsupportedMediaType => "Expected application/vnd.api+json",
            Self::NotImplemented => "Not implemented yet",
            Self::Internal => "Internal error",
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.status();
        let body = error_body(
            status.as_u16(),
            self.type_name(),
            self.title(),
            self.detail(),
            "about:blank",
        );
        (status, Json(body)).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unauthorized_maps_to_401() {
        assert_eq!(ApiError::Unauthorized.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(ApiError::Unauthorized.type_name(), "unauthorized");
    }

    #[test]
    fn forbidden_maps_to_403() {
        assert_eq!(ApiError::Forbidden.status(), StatusCode::FORBIDDEN);
        assert_eq!(ApiError::Forbidden.type_name(), "forbidden");
        assert_eq!(ApiError::Forbidden.title(), "Forbidden");
    }

    #[test]
    fn bad_request_maps_to_400() {
        assert_eq!(ApiError::BadRequest.status(), StatusCode::BAD_REQUEST);
        assert_eq!(ApiError::BadRequest.type_name(), "bad-request");
    }

    #[test]
    fn not_found_maps_to_404() {
        assert_eq!(ApiError::NotFound.status(), StatusCode::NOT_FOUND);
        assert_eq!(ApiError::NotFound.type_name(), "not-found");
    }

    #[test]
    fn precondition_failed_maps_to_412() {
        assert_eq!(
            ApiError::PreconditionFailed.status(),
            StatusCode::PRECONDITION_FAILED
        );
        assert_eq!(
            ApiError::PreconditionFailed.type_name(),
            "precondition-failed"
        );
    }

    #[test]
    fn unsupported_media_type_maps_to_415() {
        assert_eq!(
            ApiError::UnsupportedMediaType.status(),
            StatusCode::UNSUPPORTED_MEDIA_TYPE
        );
        assert_eq!(
            ApiError::UnsupportedMediaType.type_name(),
            "unsupported-media-type"
        );
    }

    #[test]
    fn not_implemented_maps_to_501() {
        assert_eq!(
            ApiError::NotImplemented.status(),
            StatusCode::NOT_IMPLEMENTED
        );
        assert_eq!(ApiError::NotImplemented.type_name(), "not-implemented");
    }

    #[test]
    fn internal_maps_to_500() {
        assert_eq!(
            ApiError::Internal.status(),
            StatusCode::INTERNAL_SERVER_ERROR
        );
        assert_eq!(ApiError::Internal.type_name(), "internal-error");
    }

    #[tokio::test]
    async fn into_response_produces_jsonapi_body() {
        use axum::body::to_bytes;

        let response = ApiError::Unauthorized.into_response();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["errors"][0]["status"], 401);
        assert_eq!(value["errors"][0]["title"], "Unauthorized");
        assert!(
            value["errors"][0]["type"]
                .as_str()
                .unwrap()
                .starts_with("https://planner.example/errors/")
        );
    }
}
