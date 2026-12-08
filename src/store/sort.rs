//! Ordered sort keys for task lists (JSON:API `sort` tokens).
//!
//! [`TaskSort::default`] preserves the original `created_at ASC, id ASC`
//! ordering. Multi-key sorts are parsed from a comma-separated token list;
//! an `id` tie-break is appended by the storage layer so pages are stable.

/// A stored column that may be used as a sort key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortField {
    /// Title (lexicographic).
    Title,
    /// Free-form assignee.
    Assignee,
    /// iCalendar `STATUS` token.
    Status,
    /// RFC 10051 `SUBSTATE` token.
    Substate,
    /// iCalendar `PRIORITY`, 1..=9.
    Priority,
    /// RFC 3339 UTC due instant (`NULLS LAST`).
    Due,
    /// Optimistic-concurrency version.
    Version,
    /// Creation instant.
    CreatedAt,
    /// Last-mutation instant.
    UpdatedAt,
    /// Completion instant (`NULLS LAST`).
    CompletedAt,
    /// Server-generated UUIDv7 id.
    Id,
    /// Relevance score from `q` (only valid with a text search).
    Score,
}

impl SortField {
    /// The column name, shared by every SQL dialect.
    pub const fn as_column(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Assignee => "assignee",
            Self::Status => "status",
            Self::Substate => "substate",
            Self::Priority => "priority",
            Self::Due => "due",
            Self::Version => "version",
            Self::CreatedAt => "created_at",
            Self::UpdatedAt => "updated_at",
            Self::CompletedAt => "completed_at",
            Self::Id => "id",
            Self::Score => "score",
        }
    }

    /// Parse a wire token (case-insensitive); `None` for unsupported columns.
    pub fn parse(token: &str) -> Option<Self> {
        match token.trim().to_ascii_lowercase().as_str() {
            "title" => Some(Self::Title),
            "assignee" => Some(Self::Assignee),
            "status" => Some(Self::Status),
            "substate" => Some(Self::Substate),
            "priority" => Some(Self::Priority),
            "due" => Some(Self::Due),
            "version" => Some(Self::Version),
            "created_at" => Some(Self::CreatedAt),
            "updated_at" => Some(Self::UpdatedAt),
            "completed_at" => Some(Self::CompletedAt),
            "id" => Some(Self::Id),
            "score" => Some(Self::Score),
            _ => None,
        }
    }
}

/// One sort key and its direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortKey {
    /// The column to order by.
    pub field: SortField,
    /// `true` for descending (`-field`).
    pub descending: bool,
}

impl SortKey {
    /// An ascending key.
    pub const fn asc(field: SortField) -> Self {
        Self {
            field,
            descending: false,
        }
    }

    /// A descending key.
    pub const fn desc(field: SortField) -> Self {
        Self {
            field,
            descending: true,
        }
    }
}

/// An ordered, validated list of sort keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskSort(pub Vec<SortKey>);

impl Default for TaskSort {
    fn default() -> Self {
        Self(vec![SortKey::asc(SortField::CreatedAt)])
    }
}

impl TaskSort {
    /// The maximum number of keys a client may request.
    pub const MAX_KEYS: usize = 3;

    /// Parse the legacy single-token form (`created_at` / `-created_at`).
    pub fn parse(token: &str) -> Option<Self> {
        match token.trim().to_ascii_lowercase().as_str() {
            "created_at" => Some(Self::default()),
            "-created_at" => Some(Self(vec![SortKey::desc(SortField::CreatedAt)])),
            _ => None,
        }
    }

    /// Parse a comma-separated sort specification.
    ///
    /// Returns `None` for an empty spec, an unknown field, an empty token, or
    /// more than [`Self::MAX_KEYS`] keys.
    pub fn parse_spec(spec: &str, max_keys: usize) -> Option<Self> {
        let mut keys = Vec::new();
        for token in spec.split(',') {
            let (raw, descending) = match token.strip_prefix('-') {
                Some(rest) => (rest, true),
                None => (token, false),
            };
            keys.push(SortKey {
                field: SortField::parse(raw)?,
                descending,
            });
        }
        (!keys.is_empty() && keys.len() <= max_keys).then_some(Self(keys))
    }

    /// The direction of the first key — used for the appended `id` tie-break.
    pub fn tie_descending(&self) -> bool {
        self.0.first().is_some_and(|key| key.descending)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_oldest_created_first() {
        assert_eq!(
            TaskSort::default(),
            TaskSort(vec![SortKey::asc(SortField::CreatedAt)])
        );
        assert!(!TaskSort::default().tie_descending());
    }

    #[test]
    fn legacy_tokens_still_parse() {
        assert_eq!(TaskSort::parse("created_at"), Some(TaskSort::default()));
        assert_eq!(
            TaskSort::parse("  -CREATED_AT "),
            Some(TaskSort(vec![SortKey::desc(SortField::CreatedAt)]))
        );
        assert!(TaskSort::parse("title").is_none());
        assert!(TaskSort::parse("").is_none());
    }

    #[test]
    fn generic_spec_supports_multiple_keys_and_directions() {
        let sort = TaskSort::parse_spec("due,-created_at", TaskSort::MAX_KEYS).unwrap();
        assert_eq!(
            sort,
            TaskSort(vec![
                SortKey::asc(SortField::Due),
                SortKey::desc(SortField::CreatedAt),
            ])
        );
        assert!(!sort.tie_descending());
    }

    #[test]
    fn invalid_specs_are_rejected() {
        assert!(TaskSort::parse_spec("", 3).is_none());
        assert!(TaskSort::parse_spec("nope", 3).is_none());
        assert!(TaskSort::parse_spec("due,", 3).is_none());
        assert!(TaskSort::parse_spec("due,title,priority,version", 3).is_none());
    }

    #[test]
    fn every_sort_token_round_trips() {
        for field in [
            SortField::Title,
            SortField::Assignee,
            SortField::Status,
            SortField::Substate,
            SortField::Priority,
            SortField::Due,
            SortField::Version,
            SortField::CreatedAt,
            SortField::UpdatedAt,
            SortField::CompletedAt,
            SortField::Id,
            SortField::Score,
        ] {
            assert_eq!(SortField::parse(field.as_column()), Some(field));
        }
    }
}
