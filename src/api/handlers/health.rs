//! Liveness / readiness probe handlers (G4/G5a).
//!
//! Both are unauthenticated by design (AGENTS.md §9, README §API overview).
//! Readiness probes the injected storage backend so a dead store makes the
//! process unavailable to an orchestrator.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::api::state::TaskApiState;

/// Liveness probe — the process answers; storage is checked by readiness.
#[utoipa::path(
    get,
    path = "/healthz",
    tag = "health",
    responses((status = 200, description = "Process is live"))
)]
pub async fn liveness() -> impl IntoResponse {
    (StatusCode::OK, Json(json!({ "status": "ok" })))
}

/// Readiness probe — storage is reachable and the process can serve traffic.
#[utoipa::path(
    get,
    path = "/readyz",
    tag = "health",
    responses(
        (status = 200, description = "Storage is reachable"),
        (status = 503, description = "Storage is unavailable")
    )
)]
pub async fn readiness(State(state): State<TaskApiState>) -> Response {
    match state.store.ping().await {
        Ok(()) => (StatusCode::OK, Json(json!({ "status": "ready" }))).into_response(),
        Err(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "status": "not ready" })),
        )
            .into_response(),
    }
}
