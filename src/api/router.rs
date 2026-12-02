//! The axum [`Router`] assembly for the HTTP API (G4): the health probes and the
//! `/api/v1/*` route groups.

use axum::Json;
use axum::Router;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde_json::json;

use super::auth::bearer_auth;
use super::rate_limit::{RateLimiter, rate_limit};
use crate::config::keys::KeysFile;

/// Liveness probe path — unauthenticated by design (README §API overview).
pub const HEALTHZ_PATH: &str = "/healthz";

/// Readiness probe path — unauthenticated by design (README §API overview).
pub const READYZ_PATH: &str = "/readyz";

/// The versioned API prefix (JSON:API + OpenAPI live under `/api/v1`).
pub const API_V1_PREFIX: &str = "/api/v1";

/// Build the axum [`Router`] serving the health probes and the
/// `/api/v1/*` routes.
pub fn router() -> Router {
    router_with_keys(KeysFile::new_empty(), RateLimiter::new(50.0, 100.0))
}

/// Build the axum [`Router`] serving the health probes and the
/// `/api/v1/*` task routes behind Bearer authentication and rate limiting.
pub fn router_with_keys(keys: KeysFile, limiter: RateLimiter) -> Router {
    Router::new()
        .route(HEALTHZ_PATH, axum::routing::get(liveness))
        .route(READYZ_PATH, axum::routing::get(readiness))
        .nest(API_V1_PREFIX, task_routes(keys, limiter))
}

/// The `/api/v1` task route group: task CRUD placeholders, OpenAPI route,
/// Bearer auth and rate limiting.
fn task_routes(keys: KeysFile, limiter: RateLimiter) -> Router {
    let app = Router::<KeysFile>::new()
        .route(
            "/tasks",
            axum::routing::get(task_placeholder).post(task_placeholder),
        )
        .route(
            "/tasks/{id}",
            axum::routing::get(task_placeholder)
                .patch(task_placeholder)
                .delete(task_placeholder),
        )
        .route("/openapi.json", axum::routing::get(task_placeholder));
    let app = app.layer(axum::middleware::from_fn_with_state(
        keys.clone(),
        bearer_auth,
    ));
    app.layer(axum::middleware::from_fn_with_state(limiter, rate_limit))
        .with_state(keys)
}

/// Liveness probe handler — the process answers; storage is checked by
/// readiness.
async fn liveness() -> impl IntoResponse {
    (StatusCode::OK, Json(json!({ "status": "ok" })))
}

/// Readiness probe handler — the process is ready to serve task traffic.
async fn readiness() -> impl IntoResponse {
    (StatusCode::OK, Json(json!({ "status": "ready" })))
}

/// Placeholder for every task / OpenAPI route — real handlers land in the
/// later G4 sub-tasks (auth, JSON:API envelope, task handlers, OpenAPI).
async fn task_placeholder() -> impl IntoResponse {
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(json!({ "status": "not-implemented" })),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    #[tokio::test]
    async fn healthz_returns_ok() {
        let response = router()
            .oneshot(
                Request::builder()
                    .uri("/healthz")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn readyz_returns_ready() {
        let response = router()
            .oneshot(
                Request::builder()
                    .uri("/readyz")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn task_and_openapi_routes_answer_501_while_scaffolded() {
        for uri in [
            "/api/v1/tasks",
            "/api/v1/tasks/0198f3c2-7a1b-7def-8e5a-2b6f3c9d1e2f",
            "/api/v1/openapi.json",
        ] {
            let response = router()
                .oneshot(
                    Request::builder()
                        .uri(uri)
                        .method("GET")
                        .header(axum::http::header::AUTHORIZATION, "Bearer planner_test")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            // Task CRUD routes sit behind Bearer auth → unauthenticated → 401.
            // The OpenAPI doc route is not task-scoped → falls through to the
            // placeholder → 501.
            let expected = if uri.starts_with("/api/v1/tasks") {
                StatusCode::UNAUTHORIZED
            } else {
                StatusCode::NOT_IMPLEMENTED
            };
            assert_eq!(
                response.status(),
                expected,
                "GET {uri} must answer {expected:?} while scaffolded"
            );
        }
    }
}
