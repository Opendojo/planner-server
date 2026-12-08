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
use planner_server::domain::time::Rfc3339Z;
use planner_server::domain::{TaskId, TaskPatch};
use planner_server::store::backend::{TaskQuery, TaskStore};
use planner_server::store::error::StoreError;
use planner_server::store::filter::{FilterField, FilterOp, TaskFilter};
use planner_server::store::search::TextSearch;
use planner_server::store::sort::{SortField, SortKey, TaskSort};

/// All backends under test.
type Backend = DuckDbStore;

/// The one and only backend until G6 lands PostgreSQL.
type DuckDbStore = planner_server::store::duckdb::DuckDbStore;

// ── the suite ───────────────────────────────────────────────────────────

/// Build a fresh store against `<tempdir>/tasks.parquet` and run `f` with it.
/// The tempdir (and thus the file) is removed when `f`'s future completes.
///
/// The callback receives an **owned** `Arc<Backend>` (not a borrow): that
/// keeps its async block from capturing a reference into this scope, so the
/// future can be a plain opaque `impl Future` — no `Box` needed.
async fn with_temp_dir<F, Fut>(f: F)
where
    F: FnOnce(std::sync::Arc<Backend>, std::path::PathBuf) -> Fut,
    Fut: std::future::Future,
{
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("tasks.parquet");
    let store = std::sync::Arc::new(DuckDbStore::new(&path).expect("store opens"));
    f(store, path).await;
}

// ── trait shape (G4: `Send` futures) ─────────────────────────────────────

/// Every `TaskStore` method's future must be `Send`.
///
/// The axum router (G4) runs these futures inside request handlers, whose
/// `Service` bound requires `Send`; `tokio::spawn` enforces that bound at
/// compile time. This is the regression guard for `!Send` locals (e.g. a
/// `&dyn ToSql` parameter list) held across an `await` in a backend method.
#[tokio::test]
async fn all_method_futures_are_send() {
    with_temp_dir(|s, _dir| async move {
        let handle = tokio::spawn(async move {
            s.ping().await.unwrap();
            let task = s.create(&helpers::draft("spawned")).await.unwrap();
            s.get(&task.id).await.unwrap();
            s.list(&TaskQuery::default()).await.unwrap();
            s.update(&task.id, 1, &TaskPatch::default()).await.unwrap();
            s.delete(&task.id, 2).await.unwrap();
        });
        handle.await.unwrap();
    })
    .await;
}

#[cfg(test)]
mod helpers {
    //! Shared fixtures: deterministic instant, drafts, id minting.
    use super::*;

    /// A fixed "now" for deterministic asserts.
    pub fn instant(s: &str) -> Rfc3339Z {
        Rfc3339Z(
            chrono::DateTime::parse_from_rfc3339(s)
                .unwrap()
                .with_timezone(&chrono::Utc),
        )
    }

    /// A draft that satisfies every domain rule.
    pub fn draft(title: &str) -> planner_server::domain::TaskDraft {
        planner_server::domain::TaskDraft {
            title: title.into(),
            ..Default::default()
        }
    }

    /// The canonical full-featured draft used by the round-trip test
    /// (every optional field set, in a legal initial state).
    pub fn full_draft() -> planner_server::domain::TaskDraft {
        planner_server::domain::TaskDraft {
            title: "Ship the report".into(),
            description: Some("Write it, review it, send it.".into()),
            assignee: Some("ada@example.org".into()),
            priority: Some(7),
            due: Some("2027-01-15T09:30:00Z".into()),
            estimated_duration: Some("P3DT4H30M".into()),
            status: Some("NEEDS-ACTION".into()),
            substate: Some("SUSPENDED".into()),
            reason: Some("waiting on vendor".into()),
        }
    }
}

// ── create / get ─────────────────────────────────────────────────────────

#[tokio::test]
async fn create_returns_fully_populated_task() {
    with_temp_dir(|s, _dir| async move {
        let task = s.create(&helpers::draft("first task")).await.unwrap();
        // server-side fields are filled in
        assert_eq!(task.version, 1);
        assert!(task.created_at >= helpers::instant("2026-01-01T00:00:00Z"));
        assert_eq!(task.updated_at, task.created_at);
        // draft fields preserved
        assert_eq!(task.title, "first task");
        assert!(task.description.is_none());
        assert!(task.assignee.is_none());
        assert!(task.reason.is_none());
        assert!(task.due.is_none());
        assert!(task.estimated_duration.is_none());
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

#[tokio::test]
async fn create_returns_distinct_ids_for_equal_drafts() {
    with_temp_dir(|s, _dir| async move {
        let a = s.create(&helpers::draft("t")).await.unwrap();
        let b = s.create(&helpers::draft("t")).await.unwrap();
        assert_ne!(a.id, b.id, "IDs must be minted server-side, uniquely");
    })
    .await;
}

#[tokio::test]
async fn get_missing_task_is_none() {
    with_temp_dir(|s, _dir| async move {
        let missing = TaskId::new();
        assert!(s.get(&missing).await.unwrap().is_none());
    })
    .await;
}

#[tokio::test]
async fn create_rejects_invalid_draft_with_domain_error() {
    with_temp_dir(|s, _dir| async move {
        let err = s
            .create(&helpers::draft(&"a".repeat(201)))
            .await
            .unwrap_err();
        assert!(
            matches!(err, StoreError::Domain(_)),
            "oversized title must surface as the domain error: {err:?}"
        );
    })
    .await;
}

// ── update / optimistic locking ──────────────────────────────────────────

#[tokio::test]
async fn update_unknown_id_is_not_found() {
    with_temp_dir(|s, _dir| async move {
        let err = s
            .update(&TaskId::new(), 1, &TaskPatch::default())
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::NotFound { .. }), "{err:?}");
    })
    .await;
}

#[tokio::test]
async fn update_applies_patch_and_bumps_version() {
    with_temp_dir(|s, _dir| async move {
        let t0 = s.create(&helpers::draft("v1")).await.unwrap();
        let patch = TaskPatch {
            title: Some("v2 title".into()),
            ..Default::default()
        };
        let t1 = s.update(&t0.id, 1, &patch).await.unwrap();
        assert_eq!(t1.version, 2);
        assert_eq!(t1.title, "v2 title");
        assert!(t1.updated_at >= t0.updated_at);
        assert_eq!(t1.created_at, t0.created_at, "created_at is immutable");
        assert_eq!(s.get(&t0.id).await.unwrap().unwrap(), t1);
    })
    .await;
}

#[tokio::test]
async fn update_wrong_expected_version_is_conflict() {
    with_temp_dir(|s, _dir| async move {
        let t0 = s.create(&helpers::draft("lock")).await.unwrap();
        let patch = TaskPatch {
            title: Some("nope".into()),
            ..Default::default()
        };
        let err = s.update(&t0.id, 99, &patch).await.unwrap_err();
        assert!(
            matches!(
                err,
                StoreError::VersionConflict {
                    expected: 99,
                    actual: 1
                }
            ),
            "{err:?}"
        );
        assert_eq!(
            s.get(&t0.id).await.unwrap().unwrap().version,
            1,
            "conflict leaves the store untouched"
        );
    })
    .await;
}

#[tokio::test]
async fn update_stale_version_after_earlier_write_is_conflict() {
    with_temp_dir(|s, _dir| async move {
        let t0 = s.create(&helpers::draft("race")).await.unwrap();
        let _t1 = s
            .update(
                &t0.id,
                1,
                &TaskPatch {
                    title: Some("by someone else".into()),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let stale = TaskPatch {
            title: Some("stale writer".into()),
            ..Default::default()
        };
        let err = s.update(&t0.id, 1, &stale).await.unwrap_err();
        assert!(
            matches!(
                err,
                StoreError::VersionConflict {
                    expected: 1,
                    actual: 2
                }
            ),
            "{err:?}"
        );
    })
    .await;
}

#[tokio::test]
async fn empty_patch_only_bumps_version() {
    with_temp_dir(|s, _dir| async move {
        let t0 = s.create(&helpers::draft("no-op")).await.unwrap();
        let t1 = s.update(&t0.id, 1, &TaskPatch::default()).await.unwrap();
        assert_eq!(
            t1.version, 2,
            "every stored mutation bumps the version (AGENTS.md §7)"
        );
        assert_eq!(t1.title, "no-op");
        assert!(t1.updated_at >= t0.updated_at);
    })
    .await;
}

#[tokio::test]
async fn illegal_status_transition_is_domain_error() {
    with_temp_dir(|s, _dir| async move {
        let t0 = s.create(&helpers::draft("jump")).await.unwrap(); // PENDING
        let jump = TaskPatch {
            status: Some("COMPLETED".into()),
            ..Default::default()
        };
        let err = s.update(&t0.id, 1, &jump).await.unwrap_err();
        assert!(
            matches!(err, StoreError::Domain(_)),
            "PENDING → COMPLETED skips the graph: {err:?}"
        );
    })
    .await;
}

#[tokio::test]
async fn entering_completed_sets_completed_at() {
    with_temp_dir(|s, _dir| async move {
        let t0 = s.create(&helpers::draft("done")).await.unwrap();
        let t1 = s
            .update(
                &t0.id,
                1,
                &TaskPatch {
                    status: Some("NEEDS-ACTION".into()),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let t2 = s
            .update(
                &t1.id,
                2,
                &TaskPatch {
                    status: Some("IN-PROCESS".into()),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let t3 = s
            .update(
                &t2.id,
                3,
                &TaskPatch {
                    status: Some("COMPLETED".into()),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(t3.status, TaskStatus::Completed);
        assert!(
            t3.completed_at.is_some(),
            "COMPLETED must stamp completed_at"
        );
        assert!(t3.completed_at.unwrap() >= t0.created_at);
        // leaving COMPLETED (reopen) clears it
        let t4 = s
            .update(
                &t3.id,
                4,
                &TaskPatch {
                    status: Some("IN-PROCESS".into()),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert!(t4.completed_at.is_none());
    })
    .await;
}

// ── delete ───────────────────────────────────────────────────────────────

#[tokio::test]
async fn delete_unknown_id_is_not_found() {
    with_temp_dir(|s, _dir| async move {
        let err = s.delete(&TaskId::new(), 1).await.unwrap_err();
        assert!(matches!(err, StoreError::NotFound { .. }), "{err:?}");
    })
    .await;
}

#[tokio::test]
async fn delete_wrong_expected_version_is_conflict() {
    with_temp_dir(|s, _dir| async move {
        let t0 = s.create(&helpers::draft("rm")).await.unwrap();
        let err = s.delete(&t0.id, 42).await.unwrap_err();
        assert!(
            matches!(
                err,
                StoreError::VersionConflict {
                    expected: 42,
                    actual: 1
                }
            ),
            "{err:?}"
        );
        assert!(
            s.get(&t0.id).await.unwrap().is_some(),
            "conflict must not delete"
        );
    })
    .await;
}

#[tokio::test]
async fn delete_removes_the_task() {
    with_temp_dir(|s, _dir| async move {
        let t0 = s.create(&helpers::draft("gone")).await.unwrap();
        s.delete(&t0.id, 1).await.unwrap();
        assert!(s.get(&t0.id).await.unwrap().is_none());
        let again = s.delete(&t0.id, 1).await.unwrap_err();
        assert!(matches!(again, StoreError::NotFound { .. }), "{again:?}");
    })
    .await;
}

// ── list: ordering ───────────────────────────────────────────────────────

#[tokio::test]
async fn list_default_returns_all_oldest_first() {
    with_temp_dir(|s, _dir| async move {
        let a = s.create(&helpers::draft("first")).await.unwrap();
        let b = s.create(&helpers::draft("second")).await.unwrap();
        let c = s.create(&helpers::draft("third")).await.unwrap();
        // The documented default is oldest-first (backend.rs: `TaskSort::default()`);
        // the ids are UUIDv7, so creation order and id order agree.
        let page = s.list(&TaskQuery::default()).await.unwrap();
        assert_eq!(page.items.len(), 3);
        assert_eq!(page.total, 3);
        assert_eq!(page.items[0].id, a.id, "oldest first by created_at");
        assert_eq!(page.items[1].id, b.id);
        assert_eq!(page.items[2].id, c.id);
    })
    .await;
}

#[tokio::test]
async fn list_oldest_first_ordering() {
    with_temp_dir(|s, _dir| async move {
        let a = s.create(&helpers::draft("a")).await.unwrap();
        let b = s.create(&helpers::draft("b")).await.unwrap();
        let page = s
            .list(&TaskQuery {
                sort: TaskSort::default(),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(page.items[0].id, a.id);
        assert_eq!(page.items[1].id, b.id);
    })
    .await;
}

#[tokio::test]
async fn list_ordering_is_deterministic_across_calls() {
    with_temp_dir(|s, _dir| async move {
        let mut ids = vec![];
        for i in 0..5 {
            ids.push(
                s.create(&helpers::draft(&format!("task {i}")))
                    .await
                    .unwrap()
                    .id,
            );
        }
        let query = TaskQuery {
            sort: TaskSort::parse("-created_at").unwrap(),
            ..Default::default()
        };
        let p1 = s.list(&query).await.unwrap();
        let p2 = s.list(&query).await.unwrap();
        let mut want = ids;
        want.sort();
        let mut got: Vec<_> = p1.items.iter().map(|t| t.id).collect();
        got.sort();
        assert_eq!(got, want, "the id set is exact");
        assert_eq!(
            p1.items.iter().map(|t| t.id).collect::<Vec<_>>(),
            p2.items.iter().map(|t| t.id).collect::<Vec<_>>(),
            "ordering must be stable across calls (created_at, id tie-break)"
        );
    })
    .await;
}

// ── list: pagination ─────────────────────────────────────────────────────

#[tokio::test]
async fn list_pagination_slices_pages() {
    with_temp_dir(|s, _dir| async move {
        for i in 0..5 {
            s.create(&helpers::draft(&format!("t{i}"))).await.unwrap();
        }
        let mk = |page: u32| TaskQuery {
            page,
            page_size: 2,
            ..Default::default()
        };
        let p1 = s.list(&mk(1)).await.unwrap();
        let p2 = s.list(&mk(2)).await.unwrap();
        let p3 = s.list(&mk(3)).await.unwrap();
        let p4 = s.list(&mk(4)).await.unwrap();
        assert_eq!(p1.items.len(), 2);
        assert_eq!(p2.items.len(), 2);
        assert_eq!(p3.items.len(), 1);
        assert!(p4.items.is_empty(), "beyond the end → empty page");
        assert_eq!(p1.total, 5, "total counts the filtered set");
        assert_eq!(p3.total, 5);
        // no duplicates across pages
        let mut all: Vec<_> = p1
            .items
            .iter()
            .chain(&p2.items)
            .chain(&p3.items)
            .map(|t| t.id)
            .collect();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 5);
    })
    .await;
}

#[tokio::test]
async fn list_page_zero_becomes_one() {
    with_temp_dir(|s, _dir| async move {
        s.create(&helpers::draft("only")).await.unwrap();
        let p0 = s
            .list(&TaskQuery {
                page: 0,
                page_size: 10,
                ..Default::default()
            })
            .await
            .unwrap();
        let p1 = s
            .list(&TaskQuery {
                page: 1,
                page_size: 10,
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(
            p0.items.iter().map(|t| t.id).collect::<Vec<_>>(),
            p1.items.iter().map(|t| t.id).collect::<Vec<_>>(),
            "page 0 must clamp to 1"
        );
    })
    .await;
}

#[tokio::test]
async fn list_page_size_clamped_to_bounds() {
    with_temp_dir(|s, _dir| async move {
        for i in 0..3 {
            s.create(&helpers::draft(&format!("t{i}"))).await.unwrap();
        }
        let tiny = s
            .list(&TaskQuery {
                page: 1,
                page_size: 0,
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(tiny.items.len(), 1, "size 0 clamps to 1");
        let huge = s
            .list(&TaskQuery {
                page: 1,
                page_size: 10_000,
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(huge.items.len(), 3, "size clamps to the 1000 cap");
    })
    .await;
}

// ── list: filtering ──────────────────────────────────────────────────────

#[tokio::test]
async fn list_status_filter() {
    with_temp_dir(|s, _dir| async move {
        let keep = s.create(&helpers::draft("stay")).await.unwrap();
        let other = s.create(&helpers::draft("move")).await.unwrap();
        s.update(
            &other.id,
            1,
            &TaskPatch {
                status: Some("NEEDS-ACTION".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let page = s
            .list(&TaskQuery {
                filters: vec![TaskFilter::eq(
                    FilterField::Status,
                    TaskStatus::Pending.as_token(),
                )],
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(
            page.items.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![keep.id]
        );
        assert_eq!(page.total, 1);
    })
    .await;
}

#[tokio::test]
async fn list_assignee_filter() {
    with_temp_dir(|s, _dir| async move {
        let ada = planner_server::domain::TaskDraft {
            title: "a".into(),
            assignee: Some("ada".into()),
            ..Default::default()
        };
        let linus = planner_server::domain::TaskDraft {
            title: "l".into(),
            assignee: Some("linus".into()),
            ..Default::default()
        };
        let ada_id = s.create(&ada).await.unwrap().id;
        s.create(&linus).await.unwrap();
        s.create(&helpers::draft("nobody")).await.unwrap();
        let page = s
            .list(&TaskQuery {
                filters: vec![TaskFilter::eq(FilterField::Assignee, "ada")],
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(
            page.items.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![ada_id]
        );
    })
    .await;
}

#[tokio::test]
async fn list_total_counts_filtered_set() {
    with_temp_dir(|s, _dir| async move {
        for i in 0..4 {
            s.create(&helpers::draft(&format!("t{i}"))).await.unwrap();
        }
        s.create(&helpers::full_draft()).await.unwrap(); // starts NEEDS-ACTION
        assert_eq!(s.list(&TaskQuery::default()).await.unwrap().total, 5);
        let filtered = s
            .list(&TaskQuery {
                filters: vec![TaskFilter::eq(
                    FilterField::Status,
                    TaskStatus::NeedsAction.as_token(),
                )],
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(filtered.total, 1);
    })
    .await;
}

#[tokio::test]
async fn list_due_range_is_half_open() {
    with_temp_dir(|s, _dir| async move {
        let draft = |title: &str, due: &str| planner_server::domain::TaskDraft {
            title: title.into(),
            due: Some(due.into()),
            ..Default::default()
        };
        let before = s
            .create(&draft("before", "2026-12-09T09:00:00Z"))
            .await
            .unwrap();
        let inside = s
            .create(&draft("inside", "2026-12-10T09:00:00Z"))
            .await
            .unwrap();
        let at_end = s
            .create(&draft("end", "2026-12-11T09:00:00Z"))
            .await
            .unwrap();
        let page = s
            .list(&TaskQuery {
                filters: vec![
                    TaskFilter {
                        field: FilterField::Due,
                        op: FilterOp::Gte(planner_server::store::mapping::to_canonical(
                            &helpers::instant("2026-12-10T09:00:00Z"),
                        )),
                    },
                    TaskFilter {
                        field: FilterField::Due,
                        op: FilterOp::Lt(planner_server::store::mapping::to_canonical(
                            &helpers::instant("2026-12-11T09:00:00Z"),
                        )),
                    },
                ],
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(
            page.items.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![inside.id]
        );
        assert_eq!(page.total, 1);
        assert_ne!(before.id, inside.id);
        assert_ne!(at_end.id, inside.id);
    })
    .await;
}

#[tokio::test]
async fn list_due_none_matches_only_undated_tasks() {
    with_temp_dir(|s, _dir| async move {
        let undated = s.create(&helpers::draft("undated")).await.unwrap();
        let dated = s
            .create(&planner_server::domain::TaskDraft {
                title: "dated".into(),
                due: Some("2026-12-10T09:00:00Z".into()),
                ..Default::default()
            })
            .await
            .unwrap();
        let page = s
            .list(&TaskQuery {
                filters: vec![TaskFilter::none(FilterField::Due)],
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(
            page.items.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![undated.id]
        );
        assert_eq!(page.total, 1);
        assert_ne!(dated.id, undated.id);
    })
    .await;
}

#[tokio::test]
async fn list_in_and_assignee_filters_are_anded() {
    with_temp_dir(|s, _dir| async move {
        let draft = |title: &str, status: &str, assignee: &str| planner_server::domain::TaskDraft {
            title: title.into(),
            status: Some(status.into()),
            assignee: Some(assignee.into()),
            ..Default::default()
        };
        let keep = s.create(&draft("keep", "PENDING", "ada")).await.unwrap();
        s.create(&draft("other status", "NEEDS-ACTION", "ada"))
            .await
            .unwrap();
        s.create(&draft("other person", "PENDING", "linus"))
            .await
            .unwrap();
        let page = s
            .list(&TaskQuery {
                filters: vec![
                    TaskFilter::in_values(
                        FilterField::Status,
                        ["PENDING", "IN-PROCESS"].map(str::to_string),
                    ),
                    TaskFilter::eq(FilterField::Assignee, "ada"),
                ],
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(
            page.items.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![keep.id]
        );
        assert_eq!(page.total, 1);
    })
    .await;
}

#[tokio::test]
async fn list_sort_by_due_puts_nulls_last() {
    with_temp_dir(|s, _dir| async move {
        let draft = |title: &str, due: Option<&str>| planner_server::domain::TaskDraft {
            title: title.into(),
            due: due.map(str::to_string),
            ..Default::default()
        };
        let late = s
            .create(&draft("late", Some("2026-12-12T09:00:00Z")))
            .await
            .unwrap();
        let undated = s.create(&draft("undated", None)).await.unwrap();
        let early = s
            .create(&draft("early", Some("2026-12-10T09:00:00Z")))
            .await
            .unwrap();
        let page = s
            .list(&TaskQuery {
                sort: TaskSort::parse_spec("due", 3).unwrap(),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(
            page.items.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![early.id, late.id, undated.id]
        );
    })
    .await;
}

#[tokio::test]
async fn list_priority_range_filters_numeric_values() {
    with_temp_dir(|s, _dir| async move {
        let draft = |title: &str, priority: u8| planner_server::domain::TaskDraft {
            title: title.into(),
            priority: Some(priority),
            ..Default::default()
        };
        s.create(&draft("low", 1)).await.unwrap();
        let middle = s.create(&draft("middle", 5)).await.unwrap();
        s.create(&draft("high", 9)).await.unwrap();
        let page = s
            .list(&TaskQuery {
                filters: vec![
                    TaskFilter {
                        field: FilterField::Priority,
                        op: FilterOp::Gte("3".into()),
                    },
                    TaskFilter {
                        field: FilterField::Priority,
                        op: FilterOp::Lt("9".into()),
                    },
                ],
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(
            page.items.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![middle.id]
        );
    })
    .await;
}

// ── list: text search ────────────────────────────────────────────────────

#[tokio::test]
async fn list_contains_is_case_insensitive_and_literal() {
    with_temp_dir(|s, _dir| async move {
        let draft = |title: &str| planner_server::domain::TaskDraft {
            title: title.into(),
            ..Default::default()
        };
        let keep = s.create(&draft("Rotate TLS certificates")).await.unwrap();
        s.create(&draft("rotate weekly")).await.unwrap();
        let page = s
            .list(&TaskQuery {
                filters: vec![TaskFilter::contains(FilterField::Title, "TLS")],
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(
            page.items.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![keep.id]
        );

        let literal = s.create(&draft("100% done")).await.unwrap();
        s.create(&draft("100X done")).await.unwrap();
        let page = s
            .list(&TaskQuery {
                filters: vec![TaskFilter::contains(FilterField::Title, "100%")],
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(
            page.items.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![literal.id]
        );
    })
    .await;
}

#[tokio::test]
async fn list_q_requires_every_token_across_text_fields() {
    with_temp_dir(|s, _dir| async move {
        let draft = |title: &str, description: &str| planner_server::domain::TaskDraft {
            title: title.into(),
            description: Some(description.into()),
            ..Default::default()
        };
        let both = s
            .create(&draft("Rotate", "TLS certificates"))
            .await
            .unwrap();
        let one = s.create(&draft("Rotate", "weekly backup")).await.unwrap();
        let search = || TextSearch::parse("rotate certificates").unwrap();

        let page = s
            .list(&TaskQuery {
                search: Some(search()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(
            page.items.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![both.id]
        );
        assert_eq!(page.total, 1);

        let page = s
            .list(&TaskQuery {
                search: Some(TextSearch::parse("rotate missing").unwrap()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert!(page.items.is_empty());
        assert_ne!(one.id, both.id);
    })
    .await;
}

#[tokio::test]
async fn list_q_orders_by_relevance() {
    with_temp_dir(|s, _dir| async move {
        let draft = |title: &str, description: &str| planner_server::domain::TaskDraft {
            title: title.into(),
            description: Some(description.into()),
            ..Default::default()
        };
        let weaker = s.create(&draft("Report", "unrelated notes")).await.unwrap();
        let stronger = s.create(&draft("Report", "a full report")).await.unwrap();
        let page = s
            .list(&TaskQuery {
                search: Some(TextSearch::parse("report").unwrap()),
                sort: TaskSort(vec![SortKey::desc(SortField::Score)]),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(
            page.items.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![stronger.id, weaker.id]
        );
    })
    .await;
}

#[tokio::test]
async fn list_q_combines_with_filters() {
    with_temp_dir(|s, _dir| async move {
        let draft = |title: &str, status: &str| planner_server::domain::TaskDraft {
            title: title.into(),
            status: Some(status.into()),
            ..Default::default()
        };
        let keep = s
            .create(&draft("Rotate certificates", "PENDING"))
            .await
            .unwrap();
        s.create(&draft("Rotate certificates", "COMPLETED"))
            .await
            .unwrap();
        let page = s
            .list(&TaskQuery {
                filters: vec![TaskFilter::eq(
                    FilterField::Status,
                    TaskStatus::Pending.as_token(),
                )],
                search: Some(TextSearch::parse("rotate").unwrap()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(
            page.items.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![keep.id]
        );
        assert_eq!(page.total, 1);
    })
    .await;
}

// ── round-trip fidelity ──────────────────────────────────────────────────

#[tokio::test]
async fn round_trip_full_task_is_identical() {
    with_temp_dir(|s, _dir| async move {
        let created = s.create(&helpers::full_draft()).await.unwrap();
        let back = s.get(&created.id).await.unwrap().unwrap();
        assert_eq!(back, created, "every field must survive storage exactly");
    })
    .await;
}

#[tokio::test]
async fn round_trip_keeps_nulls_null() {
    with_temp_dir(|s, _dir| async move {
        let created = s.create(&helpers::draft("sparse")).await.unwrap();
        let back = s.get(&created.id).await.unwrap().unwrap();
        assert!(back.description.is_none());
        assert!(back.assignee.is_none());
        assert!(back.reason.is_none());
        assert!(back.due.is_none());
        assert!(back.estimated_duration.is_none());
        assert!(back.completed_at.is_none());
        assert_eq!(back, created);
    })
    .await;
}

// ── file lifecycle ───────────────────────────────────────────────────────

/// A second store opened on the same path sees the first store's writes
/// (the parquet file is the durable record, AGENTS.md §10).
#[tokio::test]
async fn second_store_sees_persisted_state() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("tasks.parquet");
    let created = {
        let store = DuckDbStore::new(&path).expect("first store");
        let t = store.create(&helpers::draft("persisted")).await.unwrap();
        store
            .update(
                &t.id,
                1,
                &TaskPatch {
                    title: Some("persisted v2".into()),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
    }; // first store dropped here
    let reopened = DuckDbStore::new(&path).expect("second store");
    assert_eq!(reopened.get(&created.id).await.unwrap().unwrap(), created);
}

/// Garbage in the parquet file is a storage error, never a panic.
#[tokio::test]
async fn corrupt_file_is_driver_error() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("tasks.parquet");
    std::fs::write(&path, b"this is not a parquet file").unwrap();
    let err = DuckDbStore::new(&path).unwrap_err();
    assert!(
        matches!(err, StoreError::Driver { .. }),
        "corrupt file must surface as a driver error: {err:?}"
    );
}

#[tokio::test]
async fn ping_succeeds_on_a_fresh_store() {
    with_temp_dir(|s, _dir| async move {
        s.ping().await.unwrap();
    })
    .await;
}

// ── postgres (feature) ───────────────────────────────────────────────────

#[cfg(feature = "postgres")]
mod postgres_stub {
    use super::*;
    use planner_server::store::postgres::PgStore;

    /// Until G6 implements it, every operation reports the unimplemented
    /// backend (the API layer maps that to a safe 501/503).
    #[tokio::test]
    async fn all_operations_are_unimplemented() {
        let s = PgStore::new();
        // Six different `Result` shapes — asserted individually (they cannot
        // share one array literal).
        assert!(matches!(
            s.ping().await,
            Err(StoreError::PostgresUnimplemented)
        ));
        assert!(matches!(
            s.get(&TaskId::new()).await,
            Err(StoreError::PostgresUnimplemented)
        ));
        assert!(matches!(
            s.create(&helpers::draft("x")).await,
            Err(StoreError::PostgresUnimplemented)
        ));
        assert!(matches!(
            s.list(&TaskQuery::default()).await,
            Err(StoreError::PostgresUnimplemented)
        ));
        assert!(matches!(
            s.update(&TaskId::new(), 1, &TaskPatch::default()).await,
            Err(StoreError::PostgresUnimplemented)
        ));
        assert!(matches!(
            s.delete(&TaskId::new(), 1).await,
            Err(StoreError::PostgresUnimplemented)
        ));
    }
}
