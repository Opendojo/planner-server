//! Wire-level integration tests for the HTTP API (G4).
//!
//! These tests drive the axum [`Router`] over HTTP semantics with
//! `tower::ServiceExt::oneshot` — no real network, no TLS, no external store —
//! and assert the wire-level facts (media types, status codes, JSON bodies) the
//! JSON:API / OpenAPI contract requires.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::body::to_bytes;
use axum::http::Request;
use axum::http::StatusCode;
use planner_server::api::audit::AuditLog;
use planner_server::api::rate_limit::RateLimiter;
use planner_server::api::router::{HEALTHZ_PATH, READYZ_PATH, router_with_state};
use planner_server::api::state::TaskApiState;
use planner_server::config::keys::{KeysFile, Scope};
use planner_server::domain::{Task, TaskDraft, TaskId, TaskPatch};
use planner_server::store::backend::{TaskPage, TaskQuery, TaskStore};
use planner_server::store::duckdb::DuckDbStore;
use planner_server::store::error::StoreError;
use serde_json::Value;
use tower::ServiceExt;

/// A router with explicit dependencies — no implicit library default.
fn test_router() -> (Router, tempfile::TempDir) {
    let temp = tempfile::tempdir().unwrap();
    let state = TaskApiState::with_backend(
        KeysFile::new_empty(),
        RateLimiter::new(50.0, 100.0),
        Arc::new(DuckDbStore::new(&temp.path().join("tasks.parquet")).unwrap()),
        Arc::new(AuditLog::new(temp.path())),
    );
    (router_with_state(state), temp)
}

#[tokio::test]
async fn healthz_returns_ok_json_body() {
    let (app, _temp) = test_router();
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(HEALTHZ_PATH)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    assert_eq!(content_type, "application/json");
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["status"], "ok");
}

#[tokio::test]
async fn readyz_returns_ready_json_body() {
    let (app, _temp) = test_router();
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(READYZ_PATH)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    assert_eq!(content_type, "application/json");
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["status"], "ready");
}

#[tokio::test]
async fn task_and_openapi_routes_answer_auth_and_doc() {
    let (app, _temp) = test_router();
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/tasks")
                .method("GET")
                .header(axum::http::header::AUTHORIZATION, "Bearer planner_test")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    // Task CRUD routes sit behind Bearer auth → unauthenticated → 401.
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let (app, _temp) = test_router();
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/tasks/0198f3c2-7a1b-7def-8e5a-2b6f3c9d1e2f")
                .method("GET")
                .header(axum::http::header::AUTHORIZATION, "Bearer planner_test")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    // The OpenAPI document route serves the generated doc → 200.
    let (app, _temp) = test_router();
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/openapi.json")
                .method("GET")
                .header(axum::http::header::AUTHORIZATION, "Bearer planner_test")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn task_list_requires_bearer_key() {
    let (app, _temp) = test_router();
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/tasks")
                .method("GET")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    // AGENTS.md §9 / RFC 6750: 401s carry the Bearer challenge.
    let challenge = response
        .headers()
        .get(axum::http::header::WWW_AUTHENTICATE)
        .and_then(|value| value.to_str().ok());
    assert_eq!(challenge, Some("Bearer realm=\"planner\""));
}

#[tokio::test]
async fn task_list_returns_the_created_task() {
    let temp = tempfile::tempdir().unwrap();
    let mut keys = KeysFile::new_empty();
    let plaintext = KeysFile::generate_plaintext();
    keys.add(
        "ci",
        vec![Scope::Write],
        "2026-12-04T00:00:00Z".to_string(),
        &plaintext,
    )
    .unwrap();

    let state = TaskApiState::with_backend(
        keys,
        RateLimiter::new(50.0, 100.0),
        Arc::new(DuckDbStore::new(&temp.path().join("tasks.parquet")).unwrap()),
        Arc::new(AuditLog::new(temp.path())),
    );
    let app = router_with_state(state);

    let create_body = serde_json::json!({
        "data": { "type": "tasks", "attributes": { "title": "Write the report" } }
    });
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/tasks")
                .method("POST")
                .header(
                    axum::http::header::AUTHORIZATION,
                    format!("Bearer {plaintext}"),
                )
                .header(axum::http::header::CONTENT_TYPE, "application/vnd.api+json")
                .body(Body::from(create_body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/tasks")
                .method("GET")
                .header(
                    axum::http::header::AUTHORIZATION,
                    format!("Bearer {plaintext}"),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    assert_eq!(content_type, "application/vnd.api+json");
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["meta"]["total"], 1);
    let data = value["data"].as_array().expect("the data array");
    assert_eq!(data.len(), 1);
    assert_eq!(
        data[0]["attributes"]["title"].as_str().expect("the title"),
        "Write the report"
    );
}

#[tokio::test]
async fn scope_is_enforced_per_method() {
    let temp = tempfile::tempdir().unwrap();
    let mut keys = KeysFile::new_empty();
    let read_key = KeysFile::generate_plaintext();
    let write_key = KeysFile::generate_plaintext();
    keys.add(
        "reader",
        vec![Scope::Read],
        "2026-12-04T00:00:00Z".to_string(),
        &read_key,
    )
    .unwrap();
    keys.add(
        "writer",
        vec![Scope::Write],
        "2026-12-04T00:00:00Z".to_string(),
        &write_key,
    )
    .unwrap();

    let state = TaskApiState::with_backend(
        keys,
        RateLimiter::new(50.0, 100.0),
        Arc::new(DuckDbStore::new(&temp.path().join("tasks.parquet")).unwrap()),
        Arc::new(AuditLog::new(temp.path())),
    );
    let app = router_with_state(state);

    let create_body =
        serde_json::json!({ "data": { "type": "tasks", "attributes": { "title": "Scoped" } } });

    // A read-only key can list (`read` is all a GET needs, ADR-0005).
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/tasks")
                .method("GET")
                .header(
                    axum::http::header::AUTHORIZATION,
                    format!("Bearer {read_key}"),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    // … but cannot create (`write` is required) → 403.
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/tasks")
                .method("POST")
                .header(
                    axum::http::header::AUTHORIZATION,
                    format!("Bearer {read_key}"),
                )
                .header(axum::http::header::CONTENT_TYPE, "application/vnd.api+json")
                .body(Body::from(create_body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // A write-only key mutates (201) …
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/tasks")
                .method("POST")
                .header(
                    axum::http::header::AUTHORIZATION,
                    format!("Bearer {write_key}"),
                )
                .header(axum::http::header::CONTENT_TYPE, "application/vnd.api+json")
                .body(Body::from(create_body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);

    // … and is implicitly granted `read` (ADR-0005).
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/tasks")
                .method("GET")
                .header(
                    axum::http::header::AUTHORIZATION,
                    format!("Bearer {write_key}"),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

/// A ready task API: the full router over a scratch backend plus one
/// `write` key. Holds the tempdir for the duration of the test.
struct TaskApi {
    app: Router<()>,
    key: String,
    temp: tempfile::TempDir,
}

impl TaskApi {
    /// Build the router with a single write-capable key over a fresh store.
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let mut keys = KeysFile::new_empty();
        let key = KeysFile::generate_plaintext();
        keys.add(
            "ci",
            vec![Scope::Write],
            "2026-12-04T00:00:00Z".to_string(),
            &key,
        )
        .unwrap();
        let state = TaskApiState::with_backend(
            keys,
            RateLimiter::new(50.0, 100.0),
            Arc::new(DuckDbStore::new(&temp.path().join("tasks.parquet")).unwrap()),
            Arc::new(AuditLog::new(temp.path())),
        );
        Self {
            app: router_with_state(state),
            key,
            temp,
        }
    }

    /// Path of the audit trail for assertions.
    fn audit_path(&self) -> std::path::PathBuf {
        self.temp.path().join("audit.jsonl")
    }

    /// Parsed audit lines, in append order.
    fn audit_lines(&self) -> Vec<Value> {
        let text = std::fs::read_to_string(self.audit_path()).unwrap();
        text.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// The Bearer value for this API's key.
    fn authorization(&self) -> axum::http::header::HeaderValue {
        axum::http::header::HeaderValue::from_str(&format!("Bearer {}", self.key)).unwrap()
    }

    /// Create a task through the wire; returns `(id, etag)` of the response.
    /// Panics with the response body when the server did not answer `201`.
    async fn create(&self, attributes: Value) -> (String, String) {
        let body = serde_json::json!({ "data": { "type": "tasks", "attributes": attributes } });
        let response = self
            .app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/tasks")
                    .method("POST")
                    .header(axum::http::header::AUTHORIZATION, self.authorization())
                    .header(axum::http::header::CONTENT_TYPE, "application/vnd.api+json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::CREATED,
            "create must succeed: {}",
            std::str::from_utf8(&to_bytes(response.into_body(), usize::MAX).await.unwrap())
                .unwrap()
                .escape_debug()
        );
        let etag = response
            .headers()
            .get(axum::http::header::ETAG)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        let id = value["data"]["id"]
            .as_str()
            .expect("the task id")
            .to_string();
        (id, etag)
    }

    /// Get one task by id.
    async fn get(&self, id: &str) -> axum::response::Response {
        self.app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/tasks/{id}"))
                    .method("GET")
                    .header(axum::http::header::AUTHORIZATION, self.authorization())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
    }

    /// Patch one task; `if_match` of `None` omits the header entirely.
    async fn patch(
        &self,
        id: &str,
        if_match: Option<&str>,
        attributes: Value,
    ) -> axum::response::Response {
        let mut builder = Request::builder()
            .uri(format!("/api/v1/tasks/{id}"))
            .method("PATCH")
            .header(axum::http::header::AUTHORIZATION, self.authorization())
            .header(axum::http::header::CONTENT_TYPE, "application/vnd.api+json");
        if let Some(if_match) = if_match {
            builder = builder.header(axum::http::header::IF_MATCH, if_match);
        }
        let body = serde_json::json!({
            "data": { "type": "tasks", "id": id, "attributes": attributes }
        });
        self.app
            .clone()
            .oneshot(builder.body(Body::from(body.to_string())).unwrap())
            .await
            .unwrap()
    }

    /// Delete one task; `if_match` of `None` omits the header entirely.
    async fn delete(&self, id: &str, if_match: Option<&str>) -> axum::response::Response {
        let mut builder = Request::builder()
            .uri(format!("/api/v1/tasks/{id}"))
            .method("DELETE")
            .header(axum::http::header::AUTHORIZATION, self.authorization());
        if let Some(if_match) = if_match {
            builder = builder.header(axum::http::header::IF_MATCH, if_match);
        }
        self.app
            .clone()
            .oneshot(builder.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }
}

/// G4: a single-task `GET` carries the `ETag` derived from the task version
/// (AGENTS.md §8), and the body is the JSON:API resource for that task.
#[tokio::test]
async fn single_get_carries_etag() {
    let api = TaskApi::new();
    let (id, _created_etag) = api
        .create(serde_json::json!({ "title": "Fetchable" }))
        .await;

    let response = api.get(&id).await;
    assert_eq!(response.status(), StatusCode::OK);
    let etag = response
        .headers()
        .get(axum::http::header::ETAG)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    assert_eq!(etag, "\"v1\"", "a fresh task is at version 1");
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["data"]["id"], id);
    assert_eq!(value["data"]["attributes"]["title"], "Fetchable");
}

/// G4: `PATCH` without `If-Match` is a `400` (the header is required, not
/// merely checked); a stale `If-Match` is a `412`; a matching one succeeds
/// and returns the next version (AGENTS.md §8).
#[tokio::test]
async fn patch_requires_if_match() {
    let api = TaskApi::new();
    let (id, etag) = api
        .create(serde_json::json!({ "title": "Conditional" }))
        .await;

    // Absent `If-Match` → `400` (the client asserted no version at all).
    let response = api
        .patch(&id, None, serde_json::json!({ "title": "Nope" }))
        .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let _ = to_bytes(response.into_body(), usize::MAX).await.unwrap();

    // A stale version → `412`.
    let response = api
        .patch(&id, Some("\"v99\""), serde_json::json!({ "title": "Nope" }))
        .await;
    assert_eq!(response.status(), StatusCode::PRECONDITION_FAILED);
    let _ = to_bytes(response.into_body(), usize::MAX).await.unwrap();

    // The matching version → `200` + the next `ETag`.
    let response = api
        .patch(&id, Some(&etag), serde_json::json!({ "title": "Patched" }))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let next = response
        .headers()
        .get(axum::http::header::ETAG)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    assert_eq!(next, "\"v2\"", "a mutation bumps the version");
    let _ = to_bytes(response.into_body(), usize::MAX).await.unwrap();
}

/// G4: `DELETE` without `If-Match` is a `400`; a stale `If-Match` is a
/// `412`; a matching one removes the task (`204`, and it is gone afterwards).
#[tokio::test]
async fn delete_requires_if_match() {
    let api = TaskApi::new();
    let (id, etag) = api
        .create(serde_json::json!({ "title": "Deletable" }))
        .await;

    let response = api.delete(&id, None).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let _ = to_bytes(response.into_body(), usize::MAX).await.unwrap();

    let response = api.delete(&id, Some("\"v42\"")).await;
    assert_eq!(response.status(), StatusCode::PRECONDITION_FAILED);
    let _ = to_bytes(response.into_body(), usize::MAX).await.unwrap();

    let response = api.delete(&id, Some(&etag)).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let _ = to_bytes(response.into_body(), usize::MAX).await.unwrap();

    let response = api.get(&id).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let _ = to_bytes(response.into_body(), usize::MAX).await.unwrap();
}

/// G4: a status change that is not an edge of the domain transition graph
/// (AGENTS.md §7) answers `409` with the typed JSON:API error — the task is
/// left untouched.
#[tokio::test]
async fn illegal_status_transition_is_conflict() {
    let api = TaskApi::new();
    // PENDING → COMPLETED skips NEEDS-ACTION / IN-PROCESS → illegal.
    let (id, etag) = api
        .create(serde_json::json!({ "title": "Illegal", "status": "PENDING" }))
        .await;

    let response = api
        .patch(
            &id,
            Some(&etag),
            serde_json::json!({ "status": "COMPLETED" }),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["errors"][0]["status"], 409);
    assert!(
        value["errors"][0]["type"]
            .as_str()
            .is_some_and(|t| t.ends_with("/conflict")),
        "the typed error URI: {}",
        value["errors"][0]["type"]
    );

    // The task still holds its old status.
    let response = api.get(&id).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["data"]["attributes"]["status"], "PENDING");
}

/// G4: a create passes **every** draft attribute through to the store — the
/// JSON:API `attributes` member maps one-to-one onto the task (a client that
/// sends `description` must get it back, not a silent default).
#[tokio::test]
async fn create_round_trips_all_attributes() {
    let api = TaskApi::new();
    let (id, _) = api
        .create(serde_json::json!({
            "title": "Fully specified",
            "description": "The long form",
            "assignee": "R. Example",
            "status": "NEEDS-ACTION",
            "substate": "SUSPENDED",
            "reason": "waiting on vendor",
            "priority": 2,
            "due": "2027-01-02T03:04:05Z",
            "estimated_duration": "PT30M",
        }))
        .await;

    let response = api.get(&id).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let attributes = serde_json::from_slice::<Value>(&bytes).unwrap()["data"]["attributes"].clone();
    assert_eq!(attributes["title"], "Fully specified");
    assert_eq!(attributes["description"], "The long form");
    assert_eq!(attributes["assignee"], "R. Example");
    assert_eq!(attributes["status"], "NEEDS-ACTION");
    assert_eq!(attributes["substate"], "SUSPENDED");
    assert_eq!(attributes["reason"], "waiting on vendor");
    assert_eq!(attributes["priority"], 2);
    assert_eq!(attributes["due"], "2027-01-02T03:04:05Z");
    assert_eq!(attributes["estimated_duration"], "PT30M");
}

/// G4.5 (ADR-0011): task payloads use the JSON:API media type on both sides
/// of the wire, and that type is echoed on success responses.
#[tokio::test]
async fn task_payloads_use_the_vendor_media_type() {
    let api = TaskApi::new();
    let body = serde_json::json!({
        "data": { "type": "tasks", "attributes": { "title": "Vendor media type" } }
    });
    let response = api
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/tasks")
                .method("POST")
                .header(axum::http::header::AUTHORIZATION, api.authorization())
                .header(axum::http::header::CONTENT_TYPE, "application/vnd.api+json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(
        response
            .headers()
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("application/vnd.api+json"),
        "task responses carry the JSON:API media type"
    );
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let id = serde_json::from_slice::<Value>(&bytes).unwrap()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let response = api.get(&id).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("application/vnd.api+json")
    );
    let _ = to_bytes(response.into_body(), usize::MAX).await.unwrap();
}

/// G4.5 (ADR-0011): a non-JSON:API `Content-Type` on a task write is
/// rejected instead of being parsed as a different body grammar.
#[tokio::test]
async fn task_requests_reject_other_media_types() {
    let api = TaskApi::new();
    let body = serde_json::json!({
        "data": { "type": "tasks", "attributes": { "title": "Wrong media type" } }
    });
    let response = api
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/tasks")
                .method("POST")
                .header(axum::http::header::AUTHORIZATION, api.authorization())
                .header(axum::http::header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["errors"][0]["status"], 415);
}

/// G4.5: unknown fields are rejected at every level of the JSON:API envelope,
/// including the `data` object (§9: never silently ignored).
#[tokio::test]
async fn unknown_fields_inside_data_are_rejected() {
    let api = TaskApi::new();
    let body = serde_json::json!({
        "data": {
            "type": "tasks",
            "surprise": 1,
            "attributes": { "title": "Strict data" }
        }
    });
    let response = api
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/tasks")
                .method("POST")
                .header(axum::http::header::AUTHORIZATION, api.authorization())
                .header(axum::http::header::CONTENT_TYPE, "application/vnd.api+json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let _ = to_bytes(response.into_body(), usize::MAX).await.unwrap();
}

/// G4.5: a patch envelope whose `id` disagrees with the path is malformed,
/// not silently applied to the path resource.
#[tokio::test]
async fn patch_body_id_must_match_the_path() {
    let api = TaskApi::new();
    let (id, etag) = api
        .create(serde_json::json!({ "title": "Checked id" }))
        .await;
    let other = "0198f3c2-7a1b-7def-8e5a-2b6f3c9d1e2f";
    let body = serde_json::json!({
        "data": {
            "type": "tasks",
            "id": other,
            "attributes": { "title": "Nope" }
        }
    });
    let response = api
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/tasks/{id}"))
                .method("PATCH")
                .header(axum::http::header::AUTHORIZATION, api.authorization())
                .header(axum::http::header::CONTENT_TYPE, "application/vnd.api+json")
                .header(axum::http::header::IF_MATCH, etag)
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let _ = to_bytes(response.into_body(), usize::MAX).await.unwrap();
}

/// G4.5 (ADR-0010): errors carry a numeric `status` and an `instance` that
/// identifies the request that produced them (RFC 9457).
#[tokio::test]
async fn errors_carry_numeric_status_and_instance() {
    let api = TaskApi::new();
    let (id, _etag) = api
        .create(serde_json::json!({ "title": "Instance", "status": "PENDING" }))
        .await;
    let path = format!("/api/v1/tasks/{id}");
    let response = api
        .patch(&id, None, serde_json::json!({ "status": "COMPLETED" }))
        .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(value["errors"][0]["status"].is_number());
    assert_eq!(value["errors"][0]["status"], 400);
    assert_eq!(value["errors"][0]["instance"], path);
}

/// A backend whose `ping` always fails — readiness must report it.
struct FailingStore;

impl TaskStore for FailingStore {
    async fn create(&self, _draft: &TaskDraft) -> Result<Task, StoreError> {
        Err(StoreError::Driver {
            detail: "unavailable".into(),
        })
    }
    async fn get(&self, _id: &TaskId) -> Result<Option<Task>, StoreError> {
        Err(StoreError::Driver {
            detail: "unavailable".into(),
        })
    }
    async fn list(&self, _query: &TaskQuery) -> Result<TaskPage, StoreError> {
        Err(StoreError::Driver {
            detail: "unavailable".into(),
        })
    }
    async fn update(
        &self,
        _id: &TaskId,
        _expected_version: u64,
        _patch: &TaskPatch,
    ) -> Result<Task, StoreError> {
        Err(StoreError::Driver {
            detail: "unavailable".into(),
        })
    }
    async fn delete(&self, _id: &TaskId, _expected_version: u64) -> Result<(), StoreError> {
        Err(StoreError::Driver {
            detail: "unavailable".into(),
        })
    }
    async fn ping(&self) -> Result<(), StoreError> {
        Err(StoreError::Driver {
            detail: "unavailable".into(),
        })
    }
}
planner_server::impl_dyn_task_store!(FailingStore);

/// G5c: every mutating request appends one audit line with the key name and
/// status transition, and never stores key material or task free text.
#[tokio::test]
async fn mutations_are_audited_without_secrets_or_task_text() {
    let api = TaskApi::new();
    let (id, etag) = api
        .create(serde_json::json!({ "title": "Audited", "description": "secret task text" }))
        .await;
    let response = api
        .patch(
            &id,
            Some(&etag),
            serde_json::json!({ "status": "NEEDS-ACTION" }),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let _ = to_bytes(response.into_body(), usize::MAX).await.unwrap();

    let lines = api.audit_lines();
    assert_eq!(lines.len(), 2, "create + patch = two audit lines");
    assert_eq!(lines[0]["key"], "ci");
    assert_eq!(lines[0]["outcome"], "success");
    assert_eq!(lines[0]["status_from"], Value::Null);
    assert_eq!(lines[0]["status_to"], "PENDING");
    assert_eq!(lines[1]["status_from"], "PENDING");
    assert_eq!(lines[1]["status_to"], "NEEDS-ACTION");
    let raw = std::fs::read_to_string(api.audit_path()).unwrap();
    assert!(!raw.contains("planner_"), "{raw}");
    assert!(!raw.contains("secret task text"), "{raw}");
    assert!(!raw.contains("sha256"), "{raw}");
}

/// G5c: failed authentication is audited too, with a null key name.
#[tokio::test]
async fn auth_failures_are_audited() {
    let api = TaskApi::new();
    let response = api
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/tasks")
                .method("GET")
                .header(axum::http::header::AUTHORIZATION, "Bearer planner_invalid")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let _ = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let lines = api.audit_lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["outcome"], "auth-failed");
    assert_eq!(lines[0]["key"], Value::Null);
}

/// G5c: a failed audit append fails the request — records are never dropped.
#[tokio::test]
async fn audit_append_failure_fails_the_request() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir(temp.path().join("audit.jsonl")).unwrap();
    let state = TaskApiState::with_backend(
        KeysFile::new_empty(),
        RateLimiter::new(50.0, 100.0),
        Arc::new(DuckDbStore::new(&temp.path().join("tasks.parquet")).unwrap()),
        Arc::new(AuditLog::new(temp.path())),
    );
    let response = router_with_state(state)
        .oneshot(
            Request::builder()
                .uri("/api/v1/tasks")
                .method("GET")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let _ = to_bytes(response.into_body(), usize::MAX).await.unwrap();
}

/// G5a: readiness checks the storage backend, not just the process.
#[tokio::test]
async fn readiness_fails_when_the_store_is_unavailable() {
    let temp = tempfile::tempdir().unwrap();
    let state = TaskApiState::with_backend(
        KeysFile::new_empty(),
        RateLimiter::new(50.0, 100.0),
        Arc::new(FailingStore),
        Arc::new(AuditLog::new(temp.path())),
    );
    let response = router_with_state(state)
        .oneshot(
            Request::builder()
                .uri(READYZ_PATH)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["status"], "not ready");
}

/// A router with a single `write`-scoped key, for list-query tests.
fn keyed_router(temp: &std::path::Path) -> (Router, String) {
    let mut keys = KeysFile::new_empty();
    let plaintext = KeysFile::generate_plaintext();
    keys.add(
        "ci",
        vec![Scope::Write],
        "2026-12-04T00:00:00Z".to_string(),
        &plaintext,
    )
    .unwrap();
    let state = TaskApiState::with_backend(
        keys,
        RateLimiter::new(50.0, 100.0),
        Arc::new(DuckDbStore::new(&temp.join("tasks.parquet")).unwrap()),
        Arc::new(AuditLog::new(temp)),
    );
    (router_with_state(state), plaintext)
}

/// G9: generic filters are applied over the real router and backend.
#[tokio::test]
async fn task_list_applies_generic_filters_wire_level() {
    let temp = tempfile::tempdir().unwrap();
    let (app, key) = keyed_router(temp.path());
    for (title, due) in [("dated", Some("2026-12-10T09:00:00Z")), ("undated", None)] {
        let mut attributes = serde_json::json!({ "title": title, "assignee": "ada" });
        if let Some(due) = due {
            attributes["due"] = serde_json::json!(due);
        }
        let body = serde_json::json!({
            "data": { "type": "tasks", "attributes": attributes }
        });
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/tasks")
                    .method("POST")
                    .header(axum::http::header::AUTHORIZATION, format!("Bearer {key}"))
                    .header(axum::http::header::CONTENT_TYPE, "application/vnd.api+json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
    }

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/tasks?filter[assignee]=ada&filter[due][none]=true&sort=due")
                .method("GET")
                .header(axum::http::header::AUTHORIZATION, format!("Bearer {key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    assert_eq!(content_type, "application/vnd.api+json");
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    let data = value["data"].as_array().unwrap();
    assert_eq!(data.len(), 1);
    assert_eq!(data[0]["attributes"]["title"], "undated");
    assert_eq!(value["meta"]["total"], 1);
}

/// G9: malformed and conflicting filters fail with a JSON:API `400`.
#[tokio::test]
async fn task_list_rejects_invalid_generic_filters_wire_level() {
    let temp = tempfile::tempdir().unwrap();
    let (app, key) = keyed_router(temp.path());
    for uri in [
        "/api/v1/tasks?filter[due][gte]=yesterday",
        "/api/v1/tasks?status=PENDING&filter[status]=PENDING",
        "/api/v1/tasks?filter[status][wat]=x",
        "/api/v1/tasks?filter[due][none]=true&filter[due][gte]=2026-12-10T09:00:00Z",
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(uri)
                    .method("GET")
                    .header(axum::http::header::AUTHORIZATION, format!("Bearer {key}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["errors"][0]["status"], 400);
    }
}

/// G9: `q` and `[contains]` work over the real router and backend.
#[tokio::test]
async fn task_list_text_search_wire_level() {
    let temp = tempfile::tempdir().unwrap();
    let (app, key) = keyed_router(temp.path());
    for (title, description) in [
        ("Rotate TLS certificates", "renew now"),
        ("Rotate weekly", "backup"),
    ] {
        let body = serde_json::json!({
            "data": { "type": "tasks", "attributes": {
                "title": title, "description": description
            } }
        });
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/tasks")
                    .method("POST")
                    .header(axum::http::header::AUTHORIZATION, format!("Bearer {key}"))
                    .header(axum::http::header::CONTENT_TYPE, "application/vnd.api+json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
    }

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/tasks?q=rotate%20tls&filter[title][contains]=CERT")
                .method("GET")
                .header(axum::http::header::AUTHORIZATION, format!("Bearer {key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    let data = value["data"].as_array().unwrap();
    assert_eq!(data.len(), 1);
    assert_eq!(data[0]["attributes"]["title"], "Rotate TLS certificates");
    assert_eq!(value["meta"]["total"], 1);
}

/// G9: text-search misuse returns a JSON:API `400`.
#[tokio::test]
async fn task_list_rejects_invalid_text_search_wire_level() {
    let temp = tempfile::tempdir().unwrap();
    let (app, key) = keyed_router(temp.path());
    for uri in [
        "/api/v1/tasks?q=",
        "/api/v1/tasks?sort=score",
        "/api/v1/tasks?filter[status][contains]=PENDING",
        "/api/v1/tasks?q=%ZZ",
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(uri)
                    .method("GET")
                    .header(axum::http::header::AUTHORIZATION, format!("Bearer {key}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["errors"][0]["status"], 400);
    }
}
