//! Storage-layer errors.
//!
//! Error-safety (AGENTS.md §11): every variant's `Display` is a safe,
//! generic message. The [`Driver`] variant keeps its specific cause in
//! `detail` **for logs only** — G5's `tracing` logs it, the API layer
//! (G4) renders the generic `Display` form into JSON:API errors.

use thiserror::Error;

use crate::domain::error::DomainError;
use crate::domain::TaskId;

/// A storage operation failed.
#[derive(Debug, Error, PartialEq, Eq)]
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

    /// The storage driver failed (file I/O, SQL, a corrupted file or row).
    ///
    /// `Display` is deliberately generic; `detail` is **log-only** context
    /// and must never reach a client (AGENTS.md §11).
    #[error("storage error")]
    Driver {
        /// One-line failure description, for logging only.
        detail: String,
    },

    /// The configured backend is not implemented in this build
    /// (the `postgres` feature stub, AGENTS.md §10).
    #[error("the postgres backend is not implemented in this build")]
    PostgresUnimplemented,
}

impl StoreError {
    /// The log-only cause of a [`Driver`] failure (`None` otherwise).
    pub fn driver_detail(&self) -> Option<&str> {
        match self {
            Self::Driver { detail } => Some(detail),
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
        assert!(StoreError::VersionConflict {
            expected: 2,
            actual: 3,
        }
        .driver_detail()
        .is_none());
    }

    #[test]
    fn domain_errors_pass_through() {
        let d = DomainError::Blank {
            field: "title",
        };
        let s = StoreError::from(d);
        assert_eq!(s.to_string(), d.to_string());
    }
}