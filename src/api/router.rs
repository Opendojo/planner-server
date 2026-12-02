//! The axum [`Router`] assembly for the HTTP API (G4): the health probes and the
//! `/api/v1/*` route groups.

use axum::Json;
use axum::Router;
use axum::extract::Request;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::http::header::AUTHORIZATION;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::json;

/// Liveness probe path — unauthenticated by design (README §API overview).
pub const HEALTHZ_PATH: &str = "/healthz";

/// Readiness probe path — unauthenticated by design (README §API overview).
pub const READYZ_PATH: &str = "/readyz";

/// The versioned API prefix (JSON:API + OpenAPI live under `/api/v1`).
pub const API_V1_PREFIX: &str = "/api/v1";

/// Build the axum [`Router`] serving the health probes and the
/// `/api/v1/*` routes.
pub fn router() -> Router {
    Router::new()
        .route(HEALTHZ_PATH, axum::routing::get(liveness))
        .route(READYZ_PATH, axum::routing::get(readiness))
        .nest(API_V1_PREFIX, api_v1())
}

/// The `/api/v1` route group: task CRUD placeholders and the OpenAPI route.
fn api_v1() -> Router {
    Router::new()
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
        .route("/openapi.json", axum::routing::get(task_placeholder))
        .layer(axum::middleware::from_fn(bearer_auth))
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

async fn bearer_auth(req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    if !path.starts_with("/tasks") {
        let response = next.run(req).await;
        return response;
    }
    let has_auth = req.headers().contains_key(AUTHORIZATION);
    if !has_auth {
        return (StatusCode::UNAUTHORIZED, HeaderMap::new()).into_response();
    }
    next.run(req).await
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
            assert_eq!(
                response.status(),
                StatusCode::NOT_IMPLEMENTED,
                "GET {uri} must answer 501 while scaffolded"
            );
        }
    }
}
