//! Bearer authentication for the task API (G4): token extraction, constant-time
//! key lookup, and per-method scope enforcement (ADR-0005).

use axum::extract::Request;
use axum::extract::State;
use axum::http::Method;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::api::audit::AuthenticatedKey;
use crate::api::state::TaskApiState;
use crate::config::keys::Scope;

use super::error::ApiError;

/// The Bearer challenge for `WWW-Authenticate` (RFC 6750, AGENTS.md §9):
/// required on `401`; sent on the scope `403` as well so clients know the
/// credential shape.
const BEARER_CHALLENGE: axum::http::header::HeaderValue =
    axum::http::header::HeaderValue::from_static("Bearer realm=\"planner\"");

/// Attach the Bearer challenge to an error response.
fn with_bearer_challenge(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(axum::http::header::WWW_AUTHENTICATE, BEARER_CHALLENGE);
    response
}

/// Authenticate the request against the key store; on success continue.
///
/// Scopes are enforced **per method** (ADR-0005): `GET` requires `read`;
/// the mutation methods (`POST` / `PUT` / `PATCH` / `DELETE`) require
/// `write`; a key holding `write` is implicitly granted `read`. A missing
/// or invalid key answers `401` (plus the Bearer challenge); a valid key
/// lacking the required scope answers `403`.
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

    // Unknown or revoked key — same answer, no oracle (G2); the 401 carries
    // the Bearer challenge (RFC 6750).
    let Some(record) = token.and_then(|token| state.keys.find_active(token)) else {
        let mut response = with_bearer_challenge(ApiError::Unauthorized.into_response());
        response.extensions_mut().insert(AuthenticatedKey(None));
        return response;
    };

    let required = match req.method() {
        &Method::GET => Scope::Read,
        _ => Scope::Write, // POST / PUT / PATCH / DELETE
    };
    // `write` implicitly grants `read` (ADR-0005).
    let granted =
        record.has_scope(required) || (required == Scope::Read && record.has_scope(Scope::Write));

    if granted {
        let mut response = next.run(req).await;
        response
            .extensions_mut()
            .insert(AuthenticatedKey(Some(record.name.clone())));
        response
    } else {
        let mut response = with_bearer_challenge(ApiError::Forbidden.into_response());
        response
            .extensions_mut()
            .insert(AuthenticatedKey(Some(record.name.clone())));
        response
    }
}
