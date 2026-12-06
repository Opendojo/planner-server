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

use axum::Json;
use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use crate::api::error::ApiError;
use crate::api::jsonapi;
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
pub struct PatchData {
    #[serde(rename = "type", default)]
    r#type: String,
    #[serde(rename = "id", default)]
    _id: Option<String>,
    #[serde(default)]
    attributes: Option<TaskPatch>,
}

/// Create a task: `POST /api/v1/tasks` → `201` + `Location` + `ETag`.
pub async fn create_task(
    State(state): State<TaskApiState>,
    Json(req): Json<CreateRequest>,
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
    let mut response = (StatusCode::CREATED, Json(body)).into_response();
    response = with_headers(response, header::LOCATION, &task_self_link(&task))?;
    response = with_headers(response, header::ETAG, &task_etag(&task))?;
    Ok(response)
}

/// List tasks: `GET /api/v1/tasks` → `200` + a JSON:API collection envelope.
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
    let response = (
        StatusCode::OK,
        Json(jsonapi::task_collection(
            &task_page,
            task_query.page,
            task_query.page_size,
        )),
    )
        .into_response();
    Ok(response)
}

/// Fetch one task: `GET /api/v1/tasks/{id}` → `200` + the resource envelope
/// with the `ETag` (AGENTS.md §8).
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
    let mut response = (StatusCode::OK, Json(body)).into_response();
    response = with_headers(response, header::ETAG, &task_etag(&task))?;
    Ok(response)
}

/// Partial update: `PATCH /api/v1/tasks/{id}` → `200` + the updated envelope.
///
/// `If-Match` is required (absent → `400`, mismatch → `412`), version conflicts
/// surface as [`ApiError::PreconditionFailed`] (AGENTS.md §8).
pub async fn update_task(
    State(state): State<TaskApiState>,
    Path(id): Path<String>,
    headers: IfMatch,
    Json(req): Json<PatchRequest>,
) -> Result<Response, ApiError> {
    if req.data.r#type != TASK_TYPE {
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
    let mut response = (StatusCode::OK, Json(body)).into_response();
    response = with_headers(response, header::ETAG, &task_etag(&task))?;
    Ok(response)
}

/// Delete: `DELETE /api/v1/tasks/{id}` → `204` (no body).
///
/// `If-Match` is required (absent → `400`, mismatch → `412`).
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
    state
        .store
        .delete(&task_id, task.version)
        .await
        .map_err(api_error)?;
    Ok(StatusCode::NO_CONTENT.into_response())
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
