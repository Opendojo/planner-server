//! The axum [`Router`] assembly for the HTTP API (G4): the health probes and the
//! `/api/v1/*` task routes behind Bearer authentication and rate limiting.

use axum::Router;

use super::audit::audit;
use super::auth::bearer_auth;
use super::handlers::health::{liveness, readiness};
use super::handlers::tasks::{create_task, delete_task, get_task, list_task, update_task};
use super::jsonapi::error_instance;
use super::openapi::openapi_json;
use super::rate_limit::rate_limit;
use super::state::TaskApiState;

/// Liveness probe path — unauthenticated by design (README §API overview).
pub const HEALTHZ_PATH: &str = "/healthz";

/// Readiness probe path — unauthenticated by design (README §API overview).
pub const READYZ_PATH: &str = "/readyz";

/// The versioned API prefix (JSON:API + OpenAPI live under `/api/v1`).
pub const API_V1_PREFIX: &str = "/api/v1";

/// Build the axum [`Router`] serving the health probes and the
/// `/api/v1/*` task routes behind the given task API state.
pub fn router_with_state(state: TaskApiState) -> Router {
    Router::<TaskApiState>::new()
        .route(HEALTHZ_PATH, axum::routing::get(liveness))
        .route(READYZ_PATH, axum::routing::get(readiness))
        .nest(API_V1_PREFIX, task_routes(state.clone()))
        .with_state(state)
}

/// The `/api/v1` task route group: task CRUD, the OpenAPI document route,
/// Bearer auth and rate limiting.
fn task_routes(state: TaskApiState) -> Router<TaskApiState> {
    Router::<TaskApiState>::new()
        .route("/tasks", axum::routing::get(list_task).post(create_task))
        .route(
            "/tasks/{id}",
            axum::routing::get(get_task)
                .patch(update_task)
                .delete(delete_task),
        )
        .route("/openapi.json", axum::routing::get(openapi_json))
        // axum applies the LAST added layer outermost. Execution order:
        // error_instance → audit → auth → rate_limit → handler. That lets
        // audit see identity/staging set by auth and stamp failures, and
        // keeps anonymous requests from consuming rate-limit tokens.
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            rate_limit,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            bearer_auth,
        ))
        .layer(axum::middleware::from_fn_with_state(state.clone(), audit))
        .layer(axum::middleware::from_fn(error_instance))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    use crate::api::audit::AuditLog;
    use crate::api::rate_limit::RateLimiter;
    use crate::config::keys::KeysFile;
    use crate::store::duckdb::DuckDbStore;

    /// Tests build their own state — there is no implicit library default
    /// (AGENTS.md §5/§6).
    fn test_state(temp: &std::path::Path) -> TaskApiState {
        TaskApiState::with_backend(
            KeysFile::new_empty(),
            RateLimiter::new(50.0, 100.0),
            Arc::new(DuckDbStore::new(&temp.join("tasks.parquet")).unwrap()),
            Arc::new(AuditLog::new(temp)),
        )
    }

    #[tokio::test]
    async fn healthz_returns_ok() {
        let temp = tempfile::tempdir().unwrap();
        let response = router_with_state(test_state(temp.path()))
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
        let temp = tempfile::tempdir().unwrap();
        let response = router_with_state(test_state(temp.path()))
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
    async fn task_and_openapi_routes_answer_auth_and_doc() {
        let temp = tempfile::tempdir().unwrap();
        let app = router_with_state(test_state(temp.path()));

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
        let response = app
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
}
