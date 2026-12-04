//! Wire-level integration tests for the HTTP API (G4).
//!
//! These tests drive the axum [`Router`] over HTTP semantics with
//! `tower::ServiceExt::oneshot` — no real network, no TLS, no external store —
//! and assert the wire-level facts (media types, status codes, JSON bodies) the
//! JSON:API / OpenAPI contract requires.

use axum::body::Body;
use axum::body::to_bytes;
use axum::http::Request;
use axum::http::StatusCode;
use planner_server::api::router::{HEALTHZ_PATH, READYZ_PATH, router};
use serde_json::Value;
use tower::ServiceExt;

#[tokio::test]
async fn healthz_returns_ok_json_body() {
    let response = router()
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
    let response = router()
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
    let response = router()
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

    let response = router()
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
    let response = router()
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
    let response = router()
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
}
