//! JSON:API envelopes, media type and error-object helpers (G4/G4.5).

use axum::Json;
use axum::body::{Body, to_bytes};
use axum::extract::{FromRequest, OriginalUri, Request};
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::api::error::ApiError;
use crate::domain::Task;
use crate::domain::time::to_rfc3339_z;
use crate::store::backend::TaskPage;

/// The JSON:API v1.1 media type — the only body type accepted on task routes
/// and the type returned by task responses (ADR-0011).
pub const JSONAPI_MEDIA_TYPE: &str = "application/vnd.api+json";

/// Upper bound for a request body: 20 000-char description plus envelope.
const MAX_BODY_BYTES: usize = 64 * 1024;

/// Build a JSON:API error response body for a failed request.
///
/// The body uses the JSON:API error object shape: a top-level `errors` array
/// whose first entry carries the machine-readable `type` URI, a human `title`,
/// the `status` code as a **number** (ADR-0010), a safe `detail` message, and
/// an RFC 9457 `instance` URI. The `error_instance` middleware replaces the
/// default `about:blank` with the request path.
pub fn error_body(
    status: u16,
    type_name: &str,
    title: &str,
    detail: &str,
    instance: &str,
) -> Value {
    serde_json::json!({
        "errors": [{
            "status": status,
            "title": title,
            "detail": detail,
            "type": format!("https://planner.example/errors/{type_name}"),
            "instance": instance,
        }],
    })
}

/// Wrap a JSON value in a response carrying the JSON:API media type.
pub fn jsonapi_response(status: StatusCode, value: Value) -> Response {
    (
        status,
        [(
            header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static(JSONAPI_MEDIA_TYPE),
        )],
        Json(value),
    )
        .into_response()
}

/// Extract a JSON:API request body: `Content-Type` must be exactly
/// `application/vnd.api+json` (parameters are forbidden by JSON:API), the body
/// is size-limited, and deserialization uses the strict request envelopes.
#[derive(Debug, Clone, Copy)]
pub struct JsonApi<T>(pub T);

impl<S, T> FromRequest<S, ApiError> for JsonApi<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    /// Rejections are typed JSON:API errors (`415` / `400`).
    type Rejection = ApiError;

    async fn from_request(req: Request, _state: &S) -> Result<Self, Self::Rejection> {
        let content_type = req
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        if content_type != JSONAPI_MEDIA_TYPE {
            return Err(ApiError::UnsupportedMediaType);
        }
        let bytes = to_bytes(req.into_body(), MAX_BODY_BYTES)
            .await
            .map_err(|_| ApiError::BadRequest)?;
        serde_json::from_slice(&bytes)
            .map(Self)
            .map_err(|_| ApiError::BadRequest)
    }
}

/// Middleware: stamp the request path into the `instance` member of every
/// JSON:API error body, so a client can identify the failing request.
///
/// Non-error responses and bodies that are not JSON:API `errors` envelopes are
/// passed through untouched.
pub async fn error_instance(req: Request, next: Next) -> Response {
    // `Nest` strips `/api/v1` from the inner router's URI; `OriginalUri`
    // keeps the client-visible path for the `instance` member.
    let instance = req
        .extensions()
        .get::<OriginalUri>()
        .map(|uri| uri.0.path().to_string())
        .unwrap_or_else(|| req.uri().path().to_string());
    let response = next.run(req).await;
    if !response.status().is_client_error() && !response.status().is_server_error() {
        return response;
    }

    let (mut parts, body) = response.into_parts();
    let bytes = match to_bytes(body, MAX_BODY_BYTES).await {
        Ok(bytes) => bytes,
        Err(_) => return Response::from_parts(parts, Body::empty()),
    };
    let Ok(mut value) = serde_json::from_slice::<Value>(&bytes) else {
        return Response::from_parts(parts, Body::from(bytes));
    };
    let is_errors = value
        .get("errors")
        .and_then(Value::as_array)
        .is_some_and(|errors| !errors.is_empty());
    if !is_errors {
        return Response::from_parts(parts, Body::from(bytes));
    }

    value["errors"][0]["instance"] = Value::String(instance);
    let body = match serde_json::to_vec(&value) {
        Ok(body) => body,
        Err(_) => return Response::from_parts(parts, Body::from(bytes)),
    };
    parts.headers.remove(header::CONTENT_LENGTH);
    parts.headers.insert(
        header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static(JSONAPI_MEDIA_TYPE),
    );
    Response::from_parts(parts, Body::from(body))
}

/// The task resource object — the bare JSON:API resource member for a single
/// task: `{ "type": …, "id": …, "attributes": { … } }`.
///
/// Single-task responses wrap it in the top-level `data` member via
/// [`resource_envelope`]; collections place bare objects directly in the
/// `data` array via [`task_collection`].
pub fn task_resource(task: &Task) -> Value {
    serde_json::json!({
        "type": "tasks",
        "id": task.id.as_uuid().to_string(),
        "attributes": {
            "title": task.title,
            "description": task.description,
            "assignee": task.assignee,
            "status": task.status.as_token(),
            "substate": task.substate.as_token(),
            "reason": task.reason,
            "priority": task.priority,
            "due": task.due.map(|due| to_rfc3339_z(due.0)),
            "estimated_duration": task.estimated_duration,
            "created_at": to_rfc3339_z(task.created_at.0),
            "updated_at": to_rfc3339_z(task.updated_at.0),
            "completed_at": task.completed_at.map(|c| to_rfc3339_z(c.0)),
        },
    })
}

/// The JSON:API response envelope for a single task:
/// `{ "data": <resource> }` around the [`task_resource`] object.
pub fn resource_envelope(task: &Task) -> Value {
    serde_json::json!({
        "data": task_resource(task),
    })
}

/// The task collection envelope: `{ "data": [ … ], "meta": { … } }` with the
/// JSON:API `page[number]` / `page[size]` pagination metadata.
pub fn task_collection(task_page: &TaskPage, page: u32, page_size: u32) -> Value {
    serde_json::json!({
        "data": task_page
            .items
            .iter()
            .map(task_resource)
            .collect::<Vec<Value>>(),
        "meta": {
            "total": task_page.total,
            "page": page,
            "page_size": page_size,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_body_wraps_the_error_object() {
        let body = error_body(
            401,
            "unauthorized",
            "Unauthorized",
            "Missing or invalid Bearer key",
            "about:blank",
        );
        let errors = body["errors"].as_array().expect("errors array");
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0]["status"], 401);
        assert_eq!(errors[0]["title"], "Unauthorized");
        assert_eq!(errors[0]["detail"], "Missing or invalid Bearer key");
        assert_eq!(errors[0]["instance"], "about:blank");
        assert!(
            errors[0]["type"]
                .as_str()
                .expect("type uri")
                .starts_with("https://")
        );
    }

    #[test]
    fn jsonapi_response_uses_the_vendor_media_type() {
        let response = jsonapi_response(StatusCode::OK, serde_json::json!({ "data": [] }));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some(JSONAPI_MEDIA_TYPE)
        );
    }
}
