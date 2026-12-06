//! OpenAPI 3.1 document generation (ADR-0009) — served at
//! `GET /api/v1/openapi.json`.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use utoipa::OpenApi;

/// The generated OpenAPI document for the task API.
#[derive(OpenApi)]
#[openapi(
    info(
        title = "Planner API",
        version = env!("CARGO_PKG_VERSION"),
        description = "Planned-task HTTP API (JSON:API 1.1 + OpenAPI 3.1)."
    ),
    tags(
        (name = "tasks", description = "Task CRUD + optimistic concurrency"),
        (name = "health", description = "Health probes")
    )
)]
pub struct OpenApiDoc;

/// The compiled OpenAPI document served by the API.
pub fn openapi() -> utoipa::openapi::OpenApi {
    OpenApiDoc::openapi()
}

/// Serve the generated OpenAPI document (`GET /api/v1/openapi.json`).
pub async fn openapi_json(State(_state): State<crate::api::state::TaskApiState>) -> Response {
    (StatusCode::OK, Json(openapi())).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openapi_doc_builds() {
        let doc = openapi();
        assert_eq!(doc.info.version, env!("CARGO_PKG_VERSION"));
    }
}
