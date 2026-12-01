//! Storage-layer errors.
//!
//! Error-safety (AGENTS.md §11): every variant's `Display` is a safe,
//! generic message. The [`StoreError::Driver`] variant keeps its specific
//! cause in `detail` **for logs only** — G5's `tracing` logs it, the API
//! layer (G4) renders the generic `Display` form into JSON:API errors.

use thiserror::Error;

use crate::domain::TaskId;
use crate::domain::error::DomainError;

/// A storage operation failed.
///
/// `PartialEq`/`Eq` are intentionally not derived (the driver error is not
/// comparable); tests match on variants with `matches!`.
#[derive(Debug, Error)]
pub enum StoreError {
    /// A domain invariant was violated (field validation, status
    /// transition). [`DomainError`] messages are already client-safe
    /// (AGENTS.md §2.3), so this variant is safe to surface verbatim.
    #[error(transparent)]
    Domain(#[from] DomainError),

    /// No stored task with the given id.
    #[error("task not found")]
    NotFound {
        /// The requested id.
        id: TaskId,
    },

    /// The caller's expected optimistic-lock version does not match the
    /// stored version (the `ETag`/`If-Match` mismatch, AGENTS.md §9).
    #[error("version conflict: expected v{expected}, the task is at v{actual}")]
    VersionConflict {
        /// The version the caller passed.
        expected: u64,
        /// The version the store actually holds.
        actual: u64,
    },

    /// The storage driver failed (file I/O, a corrupted file or row).
    ///
    /// `Display` is deliberately generic; [`driver_detail`](Self::driver_detail)
    /// exposes the specific cause **for logs only** and must never reach a
    /// client (AGENTS.md §11).
    #[error("storage error")]
    Driver {
        /// One-line failure description, for logging only.
        detail: String,
    },

    /// A low-level driver operation failed (SQL prepare/execute, a failed
    /// bind or value conversion). Carries the driver's error as `source`;
    /// [`Display`](Self) stays generic.
    #[error("storage error")]
    Sql(#[from] duckdb::Error),

    /// The configured backend is not implemented in this build
    /// (the `postgres` feature stub, AGENTS.md §10).
    #[error("the postgres backend is not implemented in this build")]
    PostgresUnimplemented,
}

impl StoreError {
    /// The log-only cause of a driver failure (`None` for domain /
    /// conflict / not-found errors). Never rendered to clients.
    pub fn driver_detail(&self) -> Option<String> {
        match self {
            Self::Driver { detail } => Some(detail.clone()),
            Self::Sql(e) => Some(e.to_string()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn driver_detail_is_isolated_from_display() {
        let e = StoreError::Driver {
            detail: "id column held 15 bytes (SELECT ... FROM tasks)".into(),
        };
        assert_eq!(e.to_string(), "storage error");
        assert!(e.driver_detail().unwrap().contains("15 bytes"));
        assert!(
            StoreError::VersionConflict {
                expected: 2,
                actual: 3,
            }
            .driver_detail()
            .is_none()
        );
    }

    #[test]
    fn domain_errors_pass_through() {
        let d = DomainError::Blank { field: "title" };
        let expected = d.to_string();
        let s = StoreError::from(d);
        assert_eq!(s.to_string(), expected);
    }
}
