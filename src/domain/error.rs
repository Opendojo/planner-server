//! Domain-layer errors.
//!
//! Every variant renders to a **safe, client-presentable** message
//! (AGENTS.md §6/§11): no paths, no driver output, no SQL. The `api`
//! layer (G4) maps these onto JSON:API + RFC 9457 error objects.

use thiserror::Error;

use crate::domain::status::{Substate, TaskStatus};

/// A domain validation / invariant violation.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum DomainError {
    /// A value is blank where content is required.
    #[error("{field} must not be blank")]
    Blank { field: &'static str },

    /// A value exceeds its length bound (in characters).
    #[error("{field} exceeds {max} characters")]
    TooLong { field: &'static str, max: usize },

    /// A status token outside the controlled vocabulary.
    #[error("invalid task status {got:?}")]
    InvalidStatus { got: String },

    /// A substate token outside the controlled vocabulary.
    #[error("invalid substate {got:?}")]
    InvalidSubstate { got: String },

    /// A priority outside 1..=9.
    #[error("invalid priority {got}: expected 1 (most urgent) to 9 (least)")]
    InvalidPriority { got: u8 },

    /// A timestamp that is not RFC 3339.
    #[error("invalid date-time {got:?}: expected RFC 3339 (e.g. 2026-12-01T09:00:00Z)")]
    InvalidDate { got: String },

    /// A duration that is not ISO 8601.
    #[error("invalid duration {got:?}: expected ISO 8601 (e.g. PT2H)")]
    InvalidDuration { got: String },

    /// An identifier that failed to parse.
    #[error("invalid task id {got:?}")]
    InvalidId { got: String },

    /// A status change that is not an edge of the transition graph.
    #[error("illegal status transition {from} -> {to}")]
    IllegalTransition { from: TaskStatus, to: TaskStatus },

    /// A non-`OK` substate without its `reason` (RFC 10051).
    #[error("substate {0} requires a reason")]
    ReasonMissing(Substate),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_stable_and_client_safe() {
        let e = DomainError::IllegalTransition {
            from: TaskStatus::Pending,
            to: TaskStatus::Acted,
        };
        assert_eq!(e.to_string(), "illegal status transition PENDING -> ACTED");
        for err in [
            DomainError::Blank { field: "title" },
            DomainError::TooLong {
                field: "title",
                max: 200,
            },
            DomainError::InvalidStatus { got: "done".into() },
            DomainError::InvalidPriority { got: 11 },
            DomainError::InvalidDate {
                got: "yesterday".into(),
            },
            DomainError::InvalidDuration { got: "2h".into() },
            DomainError::InvalidId { got: "nope".into() },
            DomainError::ReasonMissing(Substate::Suspended),
        ] {
            let m = err.to_string();
            assert!(!m.to_ascii_lowercase().contains("sql"), "{err:?}");
            assert!(!m.contains("src/"), "{err:?}");
            assert!(!m.contains("panic"), "{err:?}");
        }
    }
}
