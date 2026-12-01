//! The [`TaskStore`] trait — the storage abstraction every backend
//! implements (AGENTS.md §6/§10) — plus the shared query types.
//!
//! **Concurrency contract:** each backend serializes its own operations
//! (DuckDB does this via a single in-process connection). A `TaskStore`
//! reference is safe to share across tasks (`Send + Sync`), and
//! [`update`](TaskStore::update) / [`delete`](TaskStore::delete) enforce
//! optimistic concurrency: the caller passes the `version` it last
//! observed (the `ETag`) and a mismatch yields
//! [`StoreError::VersionConflict`](crate::store::error::StoreError::VersionConflict).

use crate::domain::status::TaskStatus;
use crate::domain::{Task, TaskDraft, TaskId, TaskPatch};
use crate::store::error::StoreError;

/// Default number of items per listing page.
pub const DEFAULT_PAGE_SIZE: u32 = 100;
/// Maximum number of items per listing page (requests above are clamped).
pub const MAX_PAGE_SIZE: u32 = 1000;

/// List filters and pagination (AGENTS.md §9; JSON:API `page[]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskQuery {
    /// Match by lifecycle status (`None` = no filter).
    pub status: Option<TaskStatus>,
    /// Match by assignee (exact, case-sensitive; `None` = no filter).
    /// Surrounding whitespace is ignored; a blank value is treated as
    /// `None` (the API layer rejects blanks).
    pub assignee: Option<String>,
    /// 1-based page number; `0` is normalized to `1` by backends.
    pub page: u32,
    /// Items per page; clamped to `1..=MAX_PAGE_SIZE` by backends.
    pub page_size: u32,
    /// Ordering.
    pub sort: TaskSort,
}

impl Default for TaskQuery {
    fn default() -> Self {
        Self {
            status: None,
            assignee: None,
            page: 1,
            page_size: DEFAULT_PAGE_SIZE,
            sort: TaskSort::default(),
        }
    }
}

/// Ordering of a listing: by creation time, tie-broken by id (both are
/// fixed at creation; UUIDv7 ids encode creation time in their prefix).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskSort {
    /// Oldest created first — the default (`sort=created_at`).
    #[default]
    OldestFirst,
    /// Newest created first (`sort=-created_at`).
    NewestFirst,
}

impl TaskSort {
    /// Parse a JSON:API `sort` token (case-insensitive); `None` if it is
    /// not `created_at` / `-created_at`.
    pub fn parse(token: &str) -> Option<Self> {
        match token.trim().to_ascii_lowercase().as_str() {
            "created_at" => Some(Self::OldestFirst),
            "-created_at" => Some(Self::NewestFirst),
            _ => None,
        }
    }

    /// The canonical wire token (for OpenAPI generation).
    pub const fn as_token(self) -> &'static str {
        match self {
            Self::OldestFirst => "created_at",
            Self::NewestFirst => "-created_at",
        }
    }
}

/// A page of results: the items plus the total number of tasks matching
/// the filter (not just this page).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskPage {
    /// The tasks on this page, in the requested [`TaskSort`] order.
    pub items: Vec<Task>,
    /// Total number of tasks matching the filter.
    pub total: u64,
}

/// The storage abstraction for tasks.
///
/// Implementations: [`DuckDbStore`](crate::store::duckdb::DuckDbStore)
/// (default) and the feature-gated
/// [`PgStore`](crate::store::postgres::PgStore) stub (G6). Backends
/// translate between the domain model and their native representation
/// (ADR-0002) and must honor every contract covered by
/// `tests/backend_contract.rs`.
pub trait TaskStore: Send + Sync {
    /// Create and store a task from a draft; server-side fields (id,
    /// version 1, timestamps) are filled here.
    ///
    /// Fails with a domain error on invalid input, or a driver error if
    /// the file cannot be written.
    async fn create(&self, draft: &TaskDraft) -> Result<Task, StoreError>;

    /// Fetch one task; `None` if it does not exist.
    async fn get(&self, id: &TaskId) -> Result<Option<Task>, StoreError>;

    /// List tasks with filters, pagination and ordering.
    async fn list(&self, query: &TaskQuery) -> Result<TaskPage, StoreError>;

    /// Apply a patch to a stored task.
    ///
    /// `expected_version` must equal the stored `version` (the caller's
    /// `ETag`), else [`StoreError::VersionConflict`]. Domain failures
    /// (illegal transition, invalid field) surface as
    /// [`StoreError::Domain`].
    async fn update(
        &self,
        id: &TaskId,
        expected_version: u64,
        patch: &TaskPatch,
    ) -> Result<Task, StoreError>;

    /// Delete a stored task (no restore in v1 — AGENTS.md §10).
    ///
    /// `expected_version` must equal the stored `version`, else
    /// [`StoreError::VersionConflict`]; a missing task is
    /// [`StoreError::NotFound`].
    async fn delete(&self, id: &TaskId, expected_version: u64) -> Result<(), StoreError>;

    /// Health probe: can the backend read and write?
    async fn ping(&self) -> Result<(), StoreError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_defaults_are_sane() {
        let q = TaskQuery::default();
        assert_eq!(q.page, 1);
        assert_eq!(q.page_size, DEFAULT_PAGE_SIZE);
        assert_eq!(q.sort, TaskSort::default());
        assert!(q.status.is_none());
        assert!(q.assignee.is_none());
    }

    #[test]
    fn sort_tokens_are_case_insensitive_and_strict() {
        assert_eq!(TaskSort::parse("created_at"), Some(TaskSort::OldestFirst));
        assert_eq!(
            TaskSort::parse("  -CREATED_AT "),
            Some(TaskSort::NewestFirst)
        );
        assert_eq!(TaskSort::parse("title"), None);
        assert_eq!(TaskSort::parse(""), None);
        assert_eq!(TaskSort::OldestFirst.as_token(), "created_at");
        assert_eq!(TaskSort::NewestFirst.as_token(), "-created_at");
    }
}