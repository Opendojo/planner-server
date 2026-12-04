//! Bearer authentication for the task API (G4): token extraction, constant-time
//! key lookup, and scope check.

use axum::extract::Request;
use axum::extract::State;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::api::state::TaskApiState;
use crate::config::keys::Scope;

use super::error::ApiError;

/// Authenticate the request against the key store; on success continue.
pub async fn bearer_auth(State(state): State<TaskApiState>, req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    if !path.starts_with("/tasks") {
        return next.run(req).await;
    }

    let token = req
        .headers()
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .and_then(|token| {
            let token = token.trim();
            if token.is_empty() { None } else { Some(token) }
        });

    let valid = token
        .and_then(|token| state.keys.find_active(token))
        .map(|record| record.has_scope(Scope::Write))
        .unwrap_or(false);

    if valid {
        next.run(req).await
    } else {
        ApiError::Unauthorized.into_response()
    }
}
