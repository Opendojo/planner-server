//! The axum [`Router`] assembly for the HTTP API (G4): the health probes and the
//! `/api/v1/*` task routes behind Bearer authentication and rate limiting.

use axum::Router;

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
/// `/api/v1/*` task routes behind Bearer authentication and rate limiting.
pub fn router() -> Router {
    router_with_state(TaskApiState::new())
}

/// Build the axum [`Router`] serving the health probes and the
/// `/api/v1/*` task routes behind the given task API state.
pub fn router_with_state(state: TaskApiState) -> Router {
    Router::new()
        .route(HEALTHZ_PATH, axum::routing::get(liveness))
        .route(READYZ_PATH, axum::routing::get(readiness))
        .nest(API_V1_PREFIX, task_routes(state))
}

/// The `/api/v1` task route group: task CRUD, the OpenAPI document route,
/// Bearer auth and rate limiting.
fn task_routes(state: TaskApiState) -> Router {
    let app = Router::<TaskApiState>::new()
        .route("/tasks", axum::routing::get(list_task).post(create_task))
        .route(
            "/tasks/{id}",
            axum::routing::get(get_task)
                .patch(update_task)
                .delete(delete_task),
        )
        .route("/openapi.json", axum::routing::get(openapi_json))
        // Outermost: stamp `instance` on every error response, including
        // those produced by auth / rate limiting.
        .layer(axum::middleware::from_fn(error_instance))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            bearer_auth,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            rate_limit,
        ));
    app.with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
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
}
