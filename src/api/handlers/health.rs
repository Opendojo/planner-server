//! Liveness / readiness probe handlers (G4).
//!
//! Both are unauthenticated by design (AGENTS.md §9, README §API overview); the
//! readiness probe does not yet probe the storage backend (G5 wires it).

use axum::Json;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde_json::json;

/// Liveness probe — the process answers; storage is checked by readiness.
pub async fn liveness() -> impl IntoResponse {
    (StatusCode::OK, Json(json!({ "status": "ok" })))
}

/// Readiness probe — the process is ready to serve task traffic.
pub async fn readiness() -> impl IntoResponse {
    (StatusCode::OK, Json(json!({ "status": "ready" })))
}
