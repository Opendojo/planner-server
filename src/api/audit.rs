//! Append-only JSON Lines audit trail (docs/audit.md, G5c).
//!
//! One authenticated request produces one line: timestamp, key **name**,
//! method, path, task id, status transition and outcome. Key values, peppers,
//! digests and free-text task content never enter this file.

use axum::extract::{OriginalUri, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};

use crate::api::error::ApiError;
use crate::api::state::TaskApiState;
use crate::domain::time::{now, to_rfc3339_z};

/// Outcome values permitted by `docs/audit.md`.
pub fn outcome(status: StatusCode) -> &'static str {
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => "auth-failed",
        StatusCode::TOO_MANY_REQUESTS => "rate-limited",
        StatusCode::PRECONDITION_FAILED => "version-conflict",
        StatusCode::BAD_REQUEST | StatusCode::UNSUPPORTED_MEDIA_TYPE | StatusCode::CONFLICT => {
            "invalid-request"
        }
        StatusCode::NOT_FOUND => "not-found",
        status if status.is_server_error() => "internal-error",
        _ => "success",
    }
}

/// Extract a task UUID from a `/api/v1/tasks/{id}` path, if present and valid.
pub fn task_id_from_path(path: &str) -> Option<String> {
    let path = path.split('?').next().unwrap_or(path);
    if !path.contains("/tasks/") {
        return None;
    }
    let id = path.rsplit('/').next()?;
    uuid::Uuid::parse_str(id).ok().map(|uuid| uuid.to_string())
}

/// One audit record — the complete line schema from `docs/audit.md`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEvent {
    /// Server time, RFC 3339 `Z`.
    pub ts: String,
    /// The key's name, never its plaintext or digest.
    pub key: Option<String>,
    /// HTTP method.
    pub method: String,
    /// Client-visible request path.
    pub path: String,
    /// Task UUID, or `null` when the route has none.
    pub task_id: Option<String>,
    /// Status on entry, or `null` when the endpoint does not change it.
    pub status_from: Option<String>,
    /// Status on exit, or `null` when the endpoint does not change it.
    pub status_to: Option<String>,
    /// Machine-readable outcome.
    pub outcome: String,
}

/// Failure to append an audit record. Never silently ignored.
#[derive(Debug, thiserror::Error)]
pub enum AuditError {
    /// The audit file could not be opened or written.
    #[error("audit write failed")]
    Io {
        /// Generic, client-safe detail for the ops log.
        detail: String,
    },
    /// The record could not be serialized.
    #[error("audit serialization failed")]
    Serialize {
        /// Generic, client-safe detail for the ops log.
        detail: String,
    },
}

/// An append-only `audit.jsonl` writer.
#[derive(Clone, Debug)]
pub struct AuditLog {
    path: std::path::PathBuf,
}

impl AuditLog {
    /// Create a writer for `audit.jsonl` under the data directory.
    pub fn new(data_dir: &std::path::Path) -> Self {
        Self {
            path: data_dir.join("audit.jsonl"),
        }
    }

    /// Append one line, failing loudly if the write cannot be completed.
    ///
    /// A failed append is returned to the middleware, which turns the
    /// response into a `500` — audit records are never silently dropped.
    pub async fn append(&self, event: &AuditEvent) -> Result<(), AuditError> {
        let line = serde_json::to_string(event).map_err(|err| AuditError::Serialize {
            detail: err.to_string(),
        })?;
        let path = self.path.clone();
        tokio::task::spawn_blocking(move || {
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .map_err(|err| AuditError::Io {
                    detail: err.to_string(),
                })?;
            file.write_all(line.as_bytes())
                .and_then(|()| file.write_all(b"\n"))
                .map_err(|err| AuditError::Io {
                    detail: err.to_string(),
                })
        })
        .await
        .map_err(|err| AuditError::Io {
            detail: err.to_string(),
        })?
    }
}

/// The authenticated key's name, placed in the response extensions by the
/// auth middleware and read by the audit middleware. `None` means the request
/// never authenticated, so the audit line's `key` member is `null`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthenticatedKey(pub Option<String>);

/// The status transition produced by a successful mutation, placed in the
/// response extensions by the task handlers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusChange {
    /// Status before the operation, if it changed one.
    pub from: Option<String>,
    /// Status after the operation, if it changed one.
    pub to: Option<String>,
}

/// Middleware: append one audit line per request, including failed ones.
///
/// Placed outside auth and rate limiting so `401` / `403` / `429` are audited
/// too. Identity and status transitions arrive as response extensions from
/// the inner layers. A failed append turns the response into a `500`, so an
/// audit record is never silently lost.
pub async fn audit(State(state): State<TaskApiState>, req: Request, next: Next) -> Response {
    let method = req.method().to_string();
    let path = req
        .extensions()
        .get::<OriginalUri>()
        .map(|uri| uri.0.path().to_string())
        .unwrap_or_else(|| req.uri().path().to_string());
    let task_id = task_id_from_path(&path);
    let response = next.run(req).await;
    let status = response.status();
    let key = response
        .extensions()
        .get::<AuthenticatedKey>()
        .and_then(|identity| identity.0.clone());
    let change = response.extensions().get::<StatusChange>().cloned();
    let event = AuditEvent {
        ts: to_rfc3339_z(now()),
        key,
        method,
        path,
        task_id,
        status_from: change.as_ref().and_then(|change| change.from.clone()),
        status_to: change.as_ref().and_then(|change| change.to.clone()),
        outcome: outcome(status).to_string(),
    };
    match state.audit.append(&event).await {
        Ok(()) => response,
        Err(err) => {
            tracing::error!("audit append failed: {err}");
            ApiError::Internal.into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(outcome: &str) -> AuditEvent {
        AuditEvent {
            ts: "2026-12-06T10:00:00Z".into(),
            key: Some("ci".into()),
            method: "PATCH".into(),
            path: "/api/v1/tasks/0198f3c2-7a1b-7def-8e5a-2b6f3c9d1e2f".into(),
            task_id: Some("0198f3c2-7a1b-7def-8e5a-2b6f3c9d1e2f".into()),
            status_from: Some("PENDING".into()),
            status_to: Some("NEEDS-ACTION".into()),
            outcome: outcome.into(),
        }
    }

    #[test]
    fn outcomes_cover_docs_audit_md() {
        assert_eq!(outcome(StatusCode::OK), "success");
        assert_eq!(outcome(StatusCode::UNAUTHORIZED), "auth-failed");
        assert_eq!(outcome(StatusCode::FORBIDDEN), "auth-failed");
        assert_eq!(outcome(StatusCode::TOO_MANY_REQUESTS), "rate-limited");
        assert_eq!(outcome(StatusCode::PRECONDITION_FAILED), "version-conflict");
        assert_eq!(outcome(StatusCode::BAD_REQUEST), "invalid-request");
        assert_eq!(outcome(StatusCode::NOT_FOUND), "not-found");
        assert_eq!(outcome(StatusCode::INTERNAL_SERVER_ERROR), "internal-error");
    }

    #[test]
    fn serialized_event_contains_no_secrets_or_task_text() {
        let json = serde_json::to_string(&event("success")).unwrap();
        assert!(json.contains("\"key\":\"ci\""));
        assert!(json.contains("\"status_from\":\"PENDING\""));
        for forbidden in ["planner_", "description", "pepper", "sha256", "s3cret"] {
            assert!(!json.contains(forbidden), "{forbidden} leaked into {json}");
        }
    }

    #[test]
    fn task_id_is_parsed_from_the_path() {
        let id = "0198f3c2-7a1b-7def-8e5a-2b6f3c9d1e2f";
        assert_eq!(
            task_id_from_path(&format!("/api/v1/tasks/{id}")),
            Some(id.to_string())
        );
        assert_eq!(task_id_from_path("/api/v1/tasks"), None);
        assert_eq!(task_id_from_path("/api/v1/tasks/not-a-uuid"), None);
    }

    #[tokio::test]
    async fn append_writes_exactly_one_json_line() {
        let dir = tempfile::tempdir().unwrap();
        let log = AuditLog::new(dir.path());
        log.append(&event("success")).await.unwrap();
        log.append(&event("rate-limited")).await.unwrap();
        let text = std::fs::read_to_string(dir.path().join("audit.jsonl")).unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        let first: AuditEvent = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(first.outcome, "success");
        let second: AuditEvent = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(second.outcome, "rate-limited");
    }
}
