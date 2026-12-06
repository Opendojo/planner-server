//! Task CRUD handlers + conditional-write handling (G4).
//!
//! Routes (mounted under the `/api/v1` prefix by [`crate::api::router`]):
//!
//! - `GET    /tasks` — list with JSON:API pagination
//! - `POST   /tasks` — create → `201` + `Location` + `ETag`
//! - `GET    /tasks/{id}` — fetch → `200` + `ETag`
//! - `PATCH  /tasks/{id}` — partial update → `If-Match` required, `412` on mismatch
//! - `DELETE /tasks/{id}` — delete → `If-Match` required → `204`
//!
//! Every error maps to the typed [`ApiError`] (JSON:API + RFC 9457); storage
//! driver details never reach the client.

use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use crate::api::audit::StatusChange;
use crate::api::error::ApiError;
use crate::api::jsonapi::{self, JsonApi};
use crate::api::openapi::{ErrorDoc, TaskCollectionDoc, TaskDoc, TaskDraftDoc, TaskPatchDoc};
use crate::api::state::TaskApiState;
use crate::domain::error::DomainError;
use crate::domain::status::TaskStatus;
use crate::domain::{Task, TaskDraft, TaskId, TaskPatch};
use crate::store::backend::{MAX_PAGE_SIZE, TaskQuery, TaskSort};
use crate::store::error::StoreError;

/// The only task resource type accepted by the envelopes (JSON:API `type`).
const TASK_TYPE: &str = "tasks";

/// The `If-Match` conditional-write header value for a task — the ETag
/// (`"v{n}"`) the client last observed, compared for optimistic concurrency
/// (AGENTS.md §8: HTTP `ETag` / `If-Match`).
#[derive(Debug, Clone)]
pub struct IfMatch(pub String);

impl<S> axum::extract::FromRequestParts<S> for IfMatch
where
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        _state: &S,
    ) -> Result<Self, Self::Rejection> {
        let value = parts
            .headers
            .get(axum::http::header::IF_MATCH)
            .and_then(|value| value.to_str().ok())
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        Ok(Self(value.unwrap_or_default()))
    }
}

/// Maps a storage error onto the typed API error (JSON:API + RFC 9457).
///
/// Driver details stay in logs only (AGENTS.md §11): this mapping renders the
/// generic, client-safe variants.
fn api_error(err: StoreError) -> ApiError {
    match err {
        StoreError::Domain(DomainError::IllegalTransition { .. }) => ApiError::Conflict,
        StoreError::Domain(_) => ApiError::BadRequest,
        StoreError::NotFound { .. } => ApiError::NotFound,
        StoreError::VersionConflict { .. } => ApiError::PreconditionFailed,
        StoreError::Driver { .. } | StoreError::Sql(_) => ApiError::Internal,
        StoreError::PostgresUnimplemented => ApiError::NotImplemented,
    }
}

/// The ETag of a task version: `"v{n}"` (deterministic from `version`).
fn task_etag(task: &Task) -> String {
    format!("\"v{}\"", task.version)
}

/// The task self link — the resource identifier this task answers to.
fn task_self_link(task: &Task) -> String {
    format!("/api/v1/tasks/{}", task.id)
}

/// The strict query string of `GET /tasks` — unknown keys are rejected with
/// `400` (AGENTS.md §9: unknown parameters are never silently ignored).
#[derive(Debug, Clone, Default)]
struct TaskListQuery {
    status: Option<TaskStatus>,
    assignee: Option<String>,
    page: u32,
    page_size: u32,
    sort: TaskSort,
}

impl TaskListQuery {
    /// Parse a raw query string (`key=value&…`) into the filter set.
    fn parse(raw: Option<&str>) -> Result<Self, ApiError> {
        let mut query = TaskListQuery::default();
        if let Some(raw) = raw {
            for pair in raw.split('&') {
                let (key, value) = match pair.split_once('=') {
                    Some((key, value)) => (key, value),
                    None => (pair, ""),
                };
                let value = value.trim().to_string();
                match key {
                    "status" => {
                        let status = TaskStatus::parse(&value).ok_or(ApiError::BadRequest)?;
                        query.status = Some(status);
                    }
                    "assignee" => {
                        query.assignee = if value.is_empty() { None } else { Some(value) };
                    }
                    "sort" => {
                        let sort = TaskSort::parse(&value).ok_or(ApiError::BadRequest)?;
                        query.sort = sort;
                    }
                    "page[size]" => {
                        let page_size = value.parse::<u32>().map_err(|_| ApiError::BadRequest)?;
                        query.page_size = page_size.clamp(1, MAX_PAGE_SIZE);
                    }
                    "page[number]" => {
                        let page = value.parse::<u32>().map_err(|_| ApiError::BadRequest)?;
                        query.page = if page == 0 { 1 } else { page };
                    }
                    _ => return Err(ApiError::BadRequest),
                }
            }
        }
        Ok(query)
    }
}

/// JSON:API create envelope: `{ "data": { "type": "tasks", "attributes": { … } } }`.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct CreateRequest {
    #[serde(default)]
    data: CreateData,
}

/// The `data` member of a create envelope — the task attributes.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct CreateData {
    #[serde(rename = "type", default)]
    r#type: String,
    #[serde(default)]
    attributes: TaskDraft,
}

/// JSON:API patch envelope: `{ "data": { "type": "tasks", "id": "…", "attributes": { … } } }`.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PatchRequest {
    #[serde(default)]
    data: PatchData,
}

/// The `data` member of a patch envelope — the optional task attributes.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PatchData {
    #[serde(rename = "type", default)]
    r#type: String,
    #[serde(rename = "id", default)]
    id: Option<String>,
    #[serde(default)]
    attributes: Option<TaskPatch>,
}

/// Create a task: `POST /api/v1/tasks` → `201` + `Location` + `ETag`.
#[utoipa::path(
    post,
    path = "/api/v1/tasks",
    tag = "tasks",
    request_body(
        content = TaskDraftDoc,
        content_type = "application/vnd.api+json",
        description = "JSON:API create envelope (`data.attributes`)"
    ),
    responses(
        (status = 201, description = "Created", body = TaskDoc, content_type = "application/vnd.api+json"),
        (status = 400, description = "Invalid request", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 401, description = "Missing or invalid Bearer key", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 403, description = "Key lacks write scope", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 415, description = "Unsupported media type", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 429, description = "Rate limited", body = ErrorDoc, content_type = "application/vnd.api+json")
    ),
    security(("bearer_auth" = []))
)]
pub async fn create_task(
    State(state): State<TaskApiState>,
    JsonApi(req): JsonApi<CreateRequest>,
) -> Result<Response, ApiError> {
    if req.data.r#type != TASK_TYPE {
        return Err(ApiError::BadRequest);
    }
    // The `attributes` member maps one-to-one onto the draft (AGENTS.md §7):
    // every client-supplied field reaches the domain — `title` is required,
    // the rest are filled by the server with defaults when absent.
    let draft = req.data.attributes;
    let task = state.store.create(&draft).await.map_err(api_error)?;
    let body = jsonapi::resource_envelope(&task);
    let mut response = jsonapi::jsonapi_response(StatusCode::CREATED, body);
    response = with_headers(response, header::LOCATION, &task_self_link(&task))?;
    response = with_headers(response, header::ETAG, &task_etag(&task))?;
    response.extensions_mut().insert(StatusChange {
        from: None,
        to: Some(task.status.as_token().to_string()),
    });
    Ok(response)
}

/// List tasks: `GET /api/v1/tasks` → `200` + a JSON:API collection envelope.
#[utoipa::path(
    get,
    path = "/api/v1/tasks",
    tag = "tasks",
    params(
        ("status" = Option<String>, Query, description = "Filter by canonical status token"),
        ("assignee" = Option<String>, Query, description = "Filter by assignee"),
        ("sort" = Option<String>, Query, description = "Ordering token"),
        ("page[number]" = Option<u32>, Query, description = "1-based page number"),
        ("page[size]" = Option<u32>, Query, description = "Page size (clamped)")
    ),
    responses(
        (status = 200, description = "Task collection", body = TaskCollectionDoc, content_type = "application/vnd.api+json"),
        (status = 400, description = "Invalid query", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 401, description = "Missing or invalid Bearer key", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 403, description = "Key lacks read scope", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 429, description = "Rate limited", body = ErrorDoc, content_type = "application/vnd.api+json")
    ),
    security(("bearer_auth" = []))
)]
pub async fn list_task(
    State(task_state): State<TaskApiState>,
    RawQuery(query): RawQuery,
) -> Result<Response, ApiError> {
    let task_list_query = TaskListQuery::parse(query.as_deref())?;
    let task_query = TaskQuery {
        status: task_list_query.status,
        assignee: task_list_query.assignee,
        page: task_list_query.page,
        page_size: task_list_query.page_size,
        sort: task_list_query.sort,
    };
    let task_page = task_state
        .store
        .list(&task_query)
        .await
        .map_err(api_error)?;
    let body = jsonapi::task_collection(&task_page, task_query.page, task_query.page_size);
    Ok(jsonapi::jsonapi_response(StatusCode::OK, body))
}

/// Fetch one task: `GET /api/v1/tasks/{id}` → `200` + the resource envelope
/// with the `ETag` (AGENTS.md §8).
#[utoipa::path(
    get,
    path = "/api/v1/tasks/{id}",
    tag = "tasks",
    params(("id" = String, Path, description = "Server-generated UUIDv7 task id")),
    responses(
        (status = 200, description = "Task resource", body = TaskDoc, content_type = "application/vnd.api+json"),
        (status = 401, description = "Missing or invalid Bearer key", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 403, description = "Key lacks read scope", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 404, description = "Unknown task", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 429, description = "Rate limited", body = ErrorDoc, content_type = "application/vnd.api+json")
    ),
    security(("bearer_auth" = []))
)]
pub async fn get_task(
    State(state): State<TaskApiState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let task_id = task_id_from_path(&id)?;
    let task = state
        .store
        .get(&task_id)
        .await
        .map_err(api_error)?
        .ok_or(ApiError::NotFound)?;
    let body = jsonapi::resource_envelope(&task);
    let mut response = jsonapi::jsonapi_response(StatusCode::OK, body);
    response = with_headers(response, header::ETAG, &task_etag(&task))?;
    Ok(response)
}

/// Partial update: `PATCH /api/v1/tasks/{id}` → `200` + the updated envelope.
///
/// `If-Match` is required (absent → `400`, mismatch → `412`), version conflicts
/// surface as [`ApiError::PreconditionFailed`] (AGENTS.md §8).
#[utoipa::path(
    patch,
    path = "/api/v1/tasks/{id}",
    tag = "tasks",
    params(
        ("id" = String, Path, description = "Server-generated UUIDv7 task id"),
        ("If-Match" = String, Header, description = "ETag of the version being replaced")
    ),
    request_body(
        content = TaskPatchDoc,
        content_type = "application/vnd.api+json",
        description = "JSON:API patch envelope (`data.attributes`)"
    ),
    responses(
        (status = 200, description = "Updated task", body = TaskDoc, content_type = "application/vnd.api+json"),
        (status = 400, description = "Invalid request or missing If-Match", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 401, description = "Missing or invalid Bearer key", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 403, description = "Key lacks write scope", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 404, description = "Unknown task", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 409, description = "Illegal status transition", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 412, description = "ETag mismatch", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 415, description = "Unsupported media type", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 429, description = "Rate limited", body = ErrorDoc, content_type = "application/vnd.api+json")
    ),
    security(("bearer_auth" = []))
)]
pub async fn update_task(
    State(state): State<TaskApiState>,
    Path(id): Path<String>,
    headers: IfMatch,
    JsonApi(req): JsonApi<PatchRequest>,
) -> Result<Response, ApiError> {
    if req.data.r#type != TASK_TYPE {
        return Err(ApiError::BadRequest);
    }
    if req.data.id.as_deref() != Some(id.as_str()) {
        return Err(ApiError::BadRequest);
    }
    let task_id = task_id_from_path(&id)?;
    let expected = parse_etag(&headers.0).ok_or(ApiError::BadRequest)?;
    let task = state
        .store
        .get(&task_id)
        .await
        .map_err(api_error)?
        .ok_or(ApiError::NotFound)?;
    if task.version != expected {
        return Err(ApiError::PreconditionFailed);
    }
    let status_from = task.status.as_token().to_string();
    let attributes = req.data.attributes.unwrap_or_default();
    let patch = TaskPatch {
        title: attributes.title,
        description: attributes.description,
        assignee: attributes.assignee,
        status: attributes.status,
        substate: attributes.substate,
        reason: attributes.reason,
        priority: attributes.priority,
        due: attributes.due,
        estimated_duration: attributes.estimated_duration,
    };
    let task = state
        .store
        .update(&task_id, task.version, &patch)
        .await
        .map_err(api_error)?;
    let body = jsonapi::resource_envelope(&task);
    let mut response = jsonapi::jsonapi_response(StatusCode::OK, body);
    response = with_headers(response, header::ETAG, &task_etag(&task))?;
    response.extensions_mut().insert(StatusChange {
        from: Some(status_from),
        to: Some(task.status.as_token().to_string()),
    });
    Ok(response)
}

/// Delete: `DELETE /api/v1/tasks/{id}` → `204` (no body).
///
/// `If-Match` is required (absent → `400`, mismatch → `412`).
#[utoipa::path(
    delete,
    path = "/api/v1/tasks/{id}",
    tag = "tasks",
    params(
        ("id" = String, Path, description = "Server-generated UUIDv7 task id"),
        ("If-Match" = String, Header, description = "ETag of the version being deleted")
    ),
    responses(
        (status = 204, description = "Deleted"),
        (status = 400, description = "Invalid request or missing If-Match", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 401, description = "Missing or invalid Bearer key", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 403, description = "Key lacks write scope", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 404, description = "Unknown task", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 412, description = "ETag mismatch", body = ErrorDoc, content_type = "application/vnd.api+json"),
        (status = 429, description = "Rate limited", body = ErrorDoc, content_type = "application/vnd.api+json")
    ),
    security(("bearer_auth" = []))
)]
pub async fn delete_task(
    State(state): State<TaskApiState>,
    Path(id): Path<String>,
    headers: IfMatch,
) -> Result<Response, ApiError> {
    let task_id = task_id_from_path(&id)?;
    let expected = parse_etag(&headers.0).ok_or(ApiError::BadRequest)?;
    let task = state
        .store
        .get(&task_id)
        .await
        .map_err(api_error)?
        .ok_or(ApiError::NotFound)?;
    if task.version != expected {
        return Err(ApiError::PreconditionFailed);
    }
    let status_from = task.status.as_token().to_string();
    state
        .store
        .delete(&task_id, task.version)
        .await
        .map_err(api_error)?;
    let mut response = StatusCode::NO_CONTENT.into_response();
    response.extensions_mut().insert(StatusChange {
        from: Some(status_from),
        to: None,
    });
    Ok(response)
}

/// Read the task id out of the path (`/api/v1/tasks/{id}`), validating it as a
/// UUID — the server generates ids, the client never supplies one.
fn task_id_from_path(id: &str) -> Result<TaskId, ApiError> {
    let uuid = uuid::Uuid::parse_str(id).map_err(|_| ApiError::BadRequest)?;
    Ok(TaskId::from_uuid(uuid))
}

/// Attach a response header, mapping invalid values to `400`.
fn with_headers(
    mut response: Response,
    name: axum::http::HeaderName,
    value: &str,
) -> Result<Response, ApiError> {
    let header_value = HeaderValue::from_str(value).map_err(|_| ApiError::BadRequest)?;
    response.headers_mut().insert(name, header_value);
    Ok(response)
}

/// Parse an `If-Match` value (`"v{n}"`) into the version it pins.
fn parse_etag(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    let digits = trimmed
        .strip_prefix('"')?
        .strip_suffix('"')?
        .strip_prefix('v')?;
    let version: u64 = digits.parse().ok()?;
    (version > 0).then_some(version)
}
