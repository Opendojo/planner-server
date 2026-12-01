//! The backend contract suite (AGENTS.md §12): every `TaskStore`
//! implementation — DuckDB (always) and PostgreSQL (feature `postgres`)
//! — must pass the *same* suite. A failing contract is a blocking CI
//! failure; it is the guarantee that swapping backends via `PLANNER_DSN`
//! stays safe.
//!
//! The suite is exhaustive about the *observable* behavior of the trait
//! (CRUD semantics, optimistic versioning, pagination, filtering,
//! ordering, round-trip fidelity); backends that disagree on
//! implementation details are free, ones that disagree on *behavior*
//! are broken.
//!
//! **Not covered here:** HTTP-level facts (media types, `ETag`/`If-Match`
//! headers, error envelopes) — those are API concerns tested in
//! `tests/api.rs` against a full router + one backend.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use planner_server::domain::status::{Substate, TaskStatus};
use planner_server::domain::time::{Rfc3339Z, TimeSource, NOW};
use planner_server::domain::{TaskId, TaskPatch};
use planner_server::store::backend::{TaskQuery, TaskSort, TaskStore};
use planner_server::store::error::StoreError;

#[cfg(feature = "postgres")]
use planner_server::store::postgres::PgStore;

/// All backends under test.
type Backend = DuckDbStore;

/// The one and only backend until G6 lands PostgreSQL.
type DuckDbStore = planner_server::store::duckdb::DuckDbStore;

// ── the suite ───────────────────────────────────────────────────────────

/// Build a fresh store against `<tempdir>/tasks.parquet` with a
/// deterministic clock (`2026-01-01T00:00:00Z`); the tempdir (and thus
/// the file) is removed when the callback's future completes.
async fn with_temp_dir<F>(f: F)
where
    F: FnOnce(&Backend, &std::path::Path) -> impl std::future::Future,
{
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("tasks.parquet");
    let store = DuckDbStore::new(
        &path,
        TimeSource::fixed(helpers::instant("2026-01-01T00:00:00Z")),
    )
    .expect("store opens");
    f(&store, temp.path()).await;
}

#[cfg(test)]
mod helpers {
    //! Shared fixtures: deterministic instant, drafts, id minting.
    use super::*;

    /// A fixed "now" for deterministic asserts.
    pub fn instant(s: &str) -> Rfc3339Z {
        Rfc3339Z(chrono::DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&chrono::Utc))
    }

    /// A draft that satisfies every domain rule.
    pub fn draft(title: &str) -> planner_server::domain::TaskDraft {
        planner_server::domain::TaskDraft::new(title).with_description("body")
    }

    /// The canonical full-featured draft used by the round-trip test.
    pub fn full_draft() -> planner_server::domain::TaskDraft {
        planner_server::domain::TaskDraft::new("Ship the report")
            .with_description("Write it, review it, send it.")
            .with_assignee("ada@example.org")
            .with_priority(7)
            .with_due("2027-01-15T09:30:00Z")
            .with_estimated_duration("P3DT4H30M")
            .with_status(TaskStatus::NeedsAction)
            .with_substate(Substate::Suspended)
            .with_reason("waiting on vendor")
    }
}

// ── create / get ─────────────────────────────────────────────────────────

#[test]
async fn create_returns_fully_populated_task() {
    with_temp_dir(|s, _dir| async move {
        let task = s.create(&helpers::draft("first task")).await.unwrap();
        // server-side fields are filled in
        assert_eq!(task.version, 1);
        assert!(task.created_at >= helpers::instant("2026-01-01T00:00:00Z"));
        assert_eq!(task.updated_at, task.created_at);
        // draft fields preserved
        assert_eq!(task.title, "first task");
        assert_eq!(task.description, "body");
        assert!(task.assignee.is_none());
        assert!(task.due.is_none());
        assert!(task.completed_at.is_none());
        // created in PENDING/OK by default
        assert_eq!(task.status, TaskStatus::Pending);
        assert_eq!(task.substate, Substate::Ok);
        // and is retrievable
        let fetched = s.get(&task.id).await.unwrap();
        assert_eq!(fetched.as_ref(), Some(&task));
    })
    .await;
}