//! Validated column filters for [`TaskQuery`](crate::store::backend::TaskQuery).
//!
//! Filter fields and operators are a closed vocabulary: the API layer parses
//! wire tokens into these types, and storage turns them into parameterized SQL.
//! No client-supplied text is ever interpolated into a statement.
//!
//! Values carried by [`FilterOp`] are already in **storage** form: canonical
//! fixed-width timestamps for date columns, uppercase tokens for controlled
//! vocabularies, and decimal strings for numbers.

/// A stored column that may be filtered in a task list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FilterField {
    /// Free-form title (exact match only; text search is deferred).
    Title,
    /// Long-form description (exact match only).
    Description,
    /// Free-form assignee (exact, case-sensitive).
    Assignee,
    /// iCalendar `STATUS` token.
    Status,
    /// RFC 10051 `SUBSTATE` token.
    Substate,
    /// Optional reason (exact match only).
    Reason,
    /// iCalendar `PRIORITY`, 1..=9.
    Priority,
    /// RFC 3339 UTC due instant.
    Due,
    /// ISO 8601 duration estimate.
    EstimatedDuration,
    /// Optimistic-concurrency version.
    Version,
    /// Creation instant.
    CreatedAt,
    /// Last-mutation instant.
    UpdatedAt,
    /// Completion instant, when present.
    CompletedAt,
}

impl FilterField {
    /// The column name, shared by every SQL dialect (`store/schema.rs`).
    pub const fn as_column(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Description => "description",
            Self::Assignee => "assignee",
            Self::Status => "status",
            Self::Substate => "substate",
            Self::Reason => "reason",
            Self::Priority => "priority",
            Self::Due => "due",
            Self::EstimatedDuration => "estimated_duration",
            Self::Version => "version",
            Self::CreatedAt => "created_at",
            Self::UpdatedAt => "updated_at",
            Self::CompletedAt => "completed_at",
        }
    }

    /// Parse a wire token (case-insensitive); `None` for unsupported columns.
    pub fn parse(token: &str) -> Option<Self> {
        match token.trim().to_ascii_lowercase().as_str() {
            "title" => Some(Self::Title),
            "description" => Some(Self::Description),
            "assignee" => Some(Self::Assignee),
            "status" => Some(Self::Status),
            "substate" => Some(Self::Substate),
            "reason" => Some(Self::Reason),
            "priority" => Some(Self::Priority),
            "due" => Some(Self::Due),
            "estimated_duration" => Some(Self::EstimatedDuration),
            "version" => Some(Self::Version),
            "created_at" => Some(Self::CreatedAt),
            "updated_at" => Some(Self::UpdatedAt),
            "completed_at" => Some(Self::CompletedAt),
            _ => None,
        }
    }

    /// Whether the column can be `NULL` (and therefore supports `[none]`).
    pub const fn nullable(self) -> bool {
        matches!(
            self,
            Self::Description
                | Self::Assignee
                | Self::Reason
                | Self::Due
                | Self::EstimatedDuration
                | Self::CompletedAt
        )
    }

    /// Whether the column supports `[gte]` / `[lt]` range filters.
    pub const fn rangeable(self) -> bool {
        matches!(
            self,
            Self::Priority
                | Self::Due
                | Self::Version
                | Self::CreatedAt
                | Self::UpdatedAt
                | Self::CompletedAt
        )
    }

    /// Whether the column supports `[contains]` text search (ADR-0022).
    pub const fn text(self) -> bool {
        matches!(
            self,
            Self::Title
                | Self::Description
                | Self::Assignee
                | Self::Reason
                | Self::EstimatedDuration
        )
    }
}

/// A validated filter operator and its storage-form value(s).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilterOp {
    /// `column = ?`
    Eq(String),
    /// `column IN (?, …)`; an empty list matches nothing.
    In(Vec<String>),
    /// `column >= ?`
    Gte(String),
    /// `column < ?`
    Lt(String),
    /// `strpos(lower(column), lower(?)) > 0` — case-insensitive substring.
    Contains(String),
    /// `column IS NULL`
    None,
}

/// One validated filter over a task column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskFilter {
    /// The column to filter.
    pub field: FilterField,
    /// The operator and its value(s).
    pub op: FilterOp,
}

impl TaskFilter {
    /// Build an exact-match filter.
    pub fn eq(field: FilterField, value: impl Into<String>) -> Self {
        Self {
            field,
            op: FilterOp::Eq(value.into()),
        }
    }

    /// Build a membership filter.
    pub fn in_values(field: FilterField, values: impl IntoIterator<Item = String>) -> Self {
        Self {
            field,
            op: FilterOp::In(values.into_iter().collect()),
        }
    }

    /// Build a case-insensitive substring filter.
    pub fn contains(field: FilterField, term: impl Into<String>) -> Self {
        Self {
            field,
            op: FilterOp::Contains(term.into()),
        }
    }

    /// Build a `column IS NULL` filter.
    pub fn none(field: FilterField) -> Self {
        Self {
            field,
            op: FilterOp::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::status::{Substate, TaskStatus};

    #[test]
    fn every_wire_token_round_trips() {
        for field in [
            FilterField::Title,
            FilterField::Description,
            FilterField::Assignee,
            FilterField::Status,
            FilterField::Substate,
            FilterField::Reason,
            FilterField::Priority,
            FilterField::Due,
            FilterField::EstimatedDuration,
            FilterField::Version,
            FilterField::CreatedAt,
            FilterField::UpdatedAt,
            FilterField::CompletedAt,
        ] {
            let token = field.as_column();
            assert_eq!(FilterField::parse(token), Some(field));
            assert_eq!(FilterField::parse(&token.to_ascii_uppercase()), Some(field));
        }
    }

    #[test]
    fn unknown_and_id_fields_are_rejected() {
        assert_eq!(FilterField::parse("nope"), None);
        assert_eq!(FilterField::parse("id"), None); // use GET /tasks/{id}
        assert_eq!(FilterField::parse(""), None);
    }

    #[test]
    fn capabilities_match_the_schema() {
        assert!(FilterField::Due.nullable());
        assert!(FilterField::Due.rangeable());
        assert!(FilterField::Priority.rangeable());
        assert!(!FilterField::Status.rangeable());
        assert!(!FilterField::Status.nullable());
        assert!(!FilterField::Version.nullable());
        assert!(FilterField::Title.text());
        assert!(FilterField::Description.text());
        assert!(FilterField::Reason.text());
        assert!(!FilterField::Status.text());
        assert!(!FilterField::Due.text());
    }

    #[test]
    fn controlled_vocabulary_tokens_are_known() {
        assert!(TaskStatus::parse("needs-action").is_some());
        assert!(Substate::parse("ERROR").is_some());
    }
}
