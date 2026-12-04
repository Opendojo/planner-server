//! The task aggregate and its input types (AGENTS.md §7 data model).
//!
//! `Task` is the stored entity; `TaskDraft` is the create payload;
//! `TaskPatch` is the update payload. All field validation lives in
//! [`validate`] — this module assembles the value and enforces the
//! invariants (versioning, `completed_at`, transitions).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::domain::TaskId;
use crate::domain::error::DomainError;
use crate::domain::status::{Substate, TaskStatus};
use crate::domain::time::{Rfc3339Z, now};
use crate::domain::validate::{self, PRIORITY_DEFAULT};

/// A planned task — the core entity (field rules: AGENTS.md §7).
///
/// `version` starts at 1 and increments on every stored mutation; the API
/// derives the `ETag` from it deterministically (AGENTS.md §7).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    /// Server-generated UUIDv7 — clients never set this (AGENTS.md §8).
    pub id: TaskId,
    /// 1–200 chars, not blank.
    pub title: String,
    /// Free text ≤ 20 000 chars; `None` = no description.
    pub description: Option<String>,
    /// Free-form responsible name (reference model open, §16#4).
    pub assignee: Option<String>,
    /// Lifecycle status (controlled vocabulary, RFC 5545/10051 + ext.).
    pub status: TaskStatus,
    /// Execution qualifier, orthogonal to `status` (RFC 10051 `SUBSTATE`).
    #[serde(default)]
    pub substate: Substate,
    /// Free-text reason; expected when `substate` is `ERROR`/`SUSPENDED`.
    pub reason: Option<String>,
    /// 1 (most urgent) ..= 9 (least); 5 = medium.
    pub priority: u8,
    /// Optional due date (RFC 3339, UTC).
    pub due: Option<Rfc3339Z>,
    /// Optional ISO 8601 duration estimate (RFC 10051).
    pub estimated_duration: Option<String>,
    /// Storage version; the `ETag` source.
    pub version: u64,
    /// Creation timestamp (UTC).
    pub created_at: Rfc3339Z,
    /// Last mutation timestamp (UTC).
    pub updated_at: Rfc3339Z,
    /// Set when entering `COMPLETED`/`FAILED` (AGENTS.md §7).
    pub completed_at: Option<Rfc3339Z>,
}

/// Input for creating a task (`POST /api/v1/tasks`, JSON:API `attributes`).
///
/// Only `title` is required (AGENTS.md §7); everything else is filled by
/// the server with defaults.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct TaskDraft {
    /// Required: 1–200 chars, not blank.
    pub title: String,
    pub description: Option<String>,
    pub assignee: Option<String>,
    /// Optional; must be a legal *initial* state (anything but `ACTED`).
    /// Defaults to `PENDING`.
    pub status: Option<String>,
    /// Optional; defaults to `OK`.
    pub substate: Option<String>,
    pub reason: Option<String>,
    /// 1..=9; defaults to 5.
    pub priority: Option<u8>,
    /// RFC 3339 instant.
    pub due: Option<String>,
    /// ISO 8601 duration.
    pub estimated_duration: Option<String>,
}

impl Task {
    /// Build a new task from a validated draft.
    ///
    /// Fills the server-side fields (id, version 1, timestamps, defaults)
    /// and enforces AGENTS.md §7: controlled vocabularies, `reason` with
    /// non-`OK` substates, priority range, RFC 3339 dates, ISO 8601
    /// durations — and a client-provided status must not be terminal `ACTED`.
    pub fn from_draft(draft: &TaskDraft) -> Result<Self, DomainError> {
        let title = validate::title(&draft.title)?.to_string();
        let description = validate::description(draft.description.as_deref())?.map(str::to_string);
        let assignee = validate::assignee(draft.assignee.as_deref()).map(str::to_string);

        let status = match draft.status.as_deref() {
            None => TaskStatus::Pending,
            Some(token) => {
                let to = validate::status(token)?;
                if to == TaskStatus::Acted {
                    return Err(DomainError::IllegalTransition {
                        from: TaskStatus::Pending,
                        to,
                    });
                }
                to
            }
        };

        let substate = draft
            .substate
            .as_deref()
            .map(validate::substate)
            .transpose()?
            .unwrap_or(Substate::Ok);
        if let Some(err) = validate::substate_reason(&substate, draft.reason.as_deref()) {
            return Err(err);
        }

        let priority = draft.priority.unwrap_or(PRIORITY_DEFAULT);
        validate::priority(priority)?;
        let due = draft.due.as_deref().map(validate::due).transpose()?;
        let estimated_duration = draft
            .estimated_duration
            .as_deref()
            .map(validate::estimated_duration)
            .transpose()?;

        let now = Rfc3339Z(now());
        Ok(Self {
            id: TaskId::new(),
            title,
            description,
            assignee,
            status,
            substate,
            reason: draft.reason.as_deref().map(str::to_string),
            priority,
            due,
            estimated_duration,
            version: 1,
            created_at: now,
            updated_at: now,
            completed_at: None,
        })
    }

    /// Apply a validated patch, producing the next version of the task.
    ///
    /// **Semantics:** `None` fields are left unchanged; `Some(v)` fields
    /// are validated and replaced. Enforces AGENTS.md §7: status changes
    /// must be legal graph edges, entering `COMPLETED`/`FAILED` stamps
    /// `completed_at`, leaving them clears it, `version` increments and
    /// `updated_at` becomes `now` (the injected seam, not the clock).
    pub fn apply(&self, patch: &TaskPatch, now: DateTime<Utc>) -> Result<Self, DomainError> {
        let mut next = self.clone();

        if let Some(t) = patch.title.as_deref() {
            next.title = validate::title(t)?.to_string();
        }
        if let Some(d) = patch.description.as_deref() {
            next.description = validate::description(Some(d))?.map(str::to_string);
        }
        if let Some(a) = patch.assignee.as_deref() {
            next.assignee = validate::assignee(Some(a)).map(str::to_string);
        }
        if let Some(s) = patch.status.as_deref() {
            let to = validate::status(s)?;
            if !self.status.can_transition_to(to) {
                return Err(DomainError::IllegalTransition {
                    from: self.status,
                    to,
                });
            }
            next.status = to;
            // Entering COMPLETED/FAILED stamps the instant; leaving clears it.
            next.completed_at =
                matches!(to, TaskStatus::Completed | TaskStatus::Failed).then(|| Rfc3339Z(now));
        }
        if let Some(s) = patch.substate.as_deref() {
            let to = validate::substate(s)?;
            if let Some(err) = validate::substate_reason(&to, patch.reason.as_deref()) {
                return Err(err);
            }
            next.substate = to;
        }
        if let Some(r) = patch.reason.as_deref() {
            next.reason = Some(r.trim().to_string());
        }
        if let Some(p) = patch.priority {
            next.priority = validate::priority(p)?;
        }
        if let Some(d) = patch.due.as_deref() {
            next.due = Some(validate::due(d)?);
        }
        if let Some(e) = patch.estimated_duration.as_deref() {
            next.estimated_duration = Some(validate::estimated_duration(e)?);
        }

        next.version = self
            .version
            .checked_add(1)
            .expect("task version overflow after 2^64 mutations");
        next.updated_at = Rfc3339Z(now);
        Ok(next)
    }
}

/// Input for updating a task (`PATCH /api/v1/tasks/{id}`, JSON:API
/// `attributes`). Only the fields present are changed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct TaskPatch {
    pub title: Option<String>,
    pub description: Option<String>,
    pub assignee: Option<String>,
    pub status: Option<String>,
    pub substate: Option<String>,
    pub reason: Option<String>,
    pub priority: Option<u8>,
    pub due: Option<String>,
    pub estimated_duration: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn instant(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    fn t0() -> Task {
        Task::from_draft(&TaskDraft {
            title: "ship it".into(),
            ..Default::default()
        })
        .unwrap()
    }

    fn status_patch(s: &str) -> TaskPatch {
        TaskPatch {
            status: Some(s.into()),
            ..Default::default()
        }
    }

    #[test]
    fn from_draft_fills_server_defaults() {
        let t = t0();
        assert_eq!(t.status, TaskStatus::Pending);
        assert_eq!(t.substate, Substate::Ok);
        assert_eq!(t.priority, 5);
        assert_eq!(t.version, 1);
        assert!(t.completed_at.is_none());
        assert!(t.description.is_none());
        assert_eq!(t.title, "ship it");
        assert_eq!(t.created_at, t.updated_at);
    }

    #[test]
    fn from_draft_rejects_blank_or_oversized_title() {
        let blank = TaskDraft {
            title: "   ".into(),
            ..Default::default()
        };
        assert!(Task::from_draft(&blank).is_err());
        let over = TaskDraft {
            title: "a".repeat(201),
            ..Default::default()
        };
        assert!(Task::from_draft(&over).is_err());
    }

    #[test]
    fn from_draft_can_start_in_any_state_except_acted() {
        for s in TaskStatus::all() {
            let draft = TaskDraft {
                title: "t".into(),
                status: Some(s.as_token().to_string()),
                ..Default::default()
            };
            let res = Task::from_draft(&draft);
            if s == TaskStatus::Acted {
                assert!(res.is_err(), "ACTED must not be a creation state");
            } else {
                assert!(res.is_ok(), "{s} must be a legal initial state");
            }
        }
    }

    #[test]
    fn patch_walks_the_graph_and_bumps_version() {
        let t0 = t0();
        let t1 = t0
            .apply(
                &status_patch("NEEDS-ACTION"),
                instant("2026-11-29T10:00:00Z"),
            )
            .unwrap();
        let t2 = t1
            .apply(&status_patch("IN-PROCESS"), instant("2026-11-29T11:00:00Z"))
            .unwrap();
        let t3 = t2
            .apply(&status_patch("COMPLETED"), instant("2026-11-29T12:00:00Z"))
            .unwrap();
        let t4 = t3
            .apply(&status_patch("CHECKED"), instant("2026-11-29T13:00:00Z"))
            .unwrap();
        let t5 = t4
            .apply(&status_patch("ACTED"), instant("2026-11-29T14:00:00Z"))
            .unwrap();
        assert_eq!(t5.status, TaskStatus::Acted);
        assert_eq!(t5.version, 6);
        assert_eq!(t5.updated_at.0, instant("2026-11-29T14:00:00Z"));
    }

    #[test]
    fn illegal_transition_rejected() {
        let t0 = t0(); // PENDING
        let err = t0
            .apply(&status_patch("COMPLETED"), instant("2026-11-29T10:00:00Z"))
            .unwrap_err();
        assert_eq!(
            err,
            DomainError::IllegalTransition {
                from: TaskStatus::Pending,
                to: TaskStatus::Completed
            }
        );
    }

    #[test]
    fn completed_stamps_and_reopen_clears_completed_at() {
        let t0 = t0();
        let t1 = t0
            .apply(
                &status_patch("NEEDS-ACTION"),
                instant("2026-11-29T10:00:00Z"),
            )
            .unwrap();
        let t2 = t1
            .apply(&status_patch("IN-PROCESS"), instant("2026-11-29T11:00:00Z"))
            .unwrap();
        let t3 = t2
            .apply(&status_patch("COMPLETED"), instant("2026-11-29T12:00:00Z"))
            .unwrap();
        assert_eq!(
            t3.completed_at,
            Some(Rfc3339Z(instant("2026-11-29T12:00:00Z")))
        );
        let t4 = t3
            .apply(&status_patch("IN-PROCESS"), instant("2026-11-29T13:00:00Z"))
            .unwrap();
        assert!(t4.completed_at.is_none());
    }

    #[test]
    fn failed_stamps_completed_at_too() {
        let t0 = t0();
        let t1 = t0
            .apply(
                &status_patch("NEEDS-ACTION"),
                instant("2026-11-29T10:00:00Z"),
            )
            .unwrap();
        let t2 = t1
            .apply(&status_patch("IN-PROCESS"), instant("2026-11-29T11:00:00Z"))
            .unwrap();
        let t3 = t2
            .apply(&status_patch("FAILED"), instant("2026-11-29T12:00:00Z"))
            .unwrap();
        assert_eq!(
            t3.completed_at,
            Some(Rfc3339Z(instant("2026-11-29T12:00:00Z")))
        );
    }

    #[test]
    fn empty_patch_only_bumps_version_and_updated_at() {
        let t0 = t0();
        let t1 = t0
            .apply(&TaskPatch::default(), instant("2026-11-29T10:00:00Z"))
            .unwrap();
        assert_eq!(t1.version, 2);
        assert_eq!(t1.updated_at, Rfc3339Z(instant("2026-11-29T10:00:00Z")));
        assert_eq!(t1.title, t0.title);
        assert_eq!(t1.status, t0.status);
    }

    #[test]
    fn suspend_without_reason_is_rejected() {
        let t0 = t0();
        let err = t0
            .apply(
                &TaskPatch {
                    substate: Some("SUSPENDED".into()),
                    ..Default::default()
                },
                instant("2026-11-29T10:00:00Z"),
            )
            .unwrap_err();
        assert_eq!(err, DomainError::ReasonMissing(Substate::Suspended));
    }

    #[test]
    fn suspend_with_reason_is_accepted() {
        let t0 = t0();
        let t1 = t0
            .apply(
                &TaskPatch {
                    substate: Some("SUSPENDED".into()),
                    reason: Some("waiting on vendor".into()),
                    ..Default::default()
                },
                instant("2026-11-29T10:00:00Z"),
            )
            .unwrap();
        assert_eq!(t1.substate, Substate::Suspended);
        assert_eq!(t1.reason.as_deref(), Some("waiting on vendor"));
    }

    #[test]
    fn patch_validates_each_field() {
        let t0 = t0();
        let now = instant("2026-11-29T10:00:00Z");
        assert_eq!(
            t0.apply(
                &TaskPatch {
                    title: Some(" ".into()),
                    ..Default::default()
                },
                now
            )
            .unwrap_err(),
            DomainError::Blank { field: "title" }
        );
        assert!(
            t0.apply(
                &TaskPatch {
                    priority: Some(10),
                    ..Default::default()
                },
                now
            )
            .is_err()
        );
        assert!(
            t0.apply(
                &TaskPatch {
                    due: Some("next tuesday".into()),
                    ..Default::default()
                },
                now
            )
            .is_err()
        );
        assert!(
            t0.apply(
                &TaskPatch {
                    estimated_duration: Some("2h".into()),
                    ..Default::default()
                },
                now
            )
            .is_err()
        );
    }

    #[test]
    fn serde_wire_format_uses_z_suffix_and_round_trips() {
        let t0 = t0();
        let json = serde_json::to_string(&t0).unwrap();
        assert!(
            json.contains("Z\""),
            "timestamps must carry a Z suffix: {json}"
        );
        let back: Task = serde_json::from_str(&json).unwrap();
        assert_eq!(t0, back);
    }
}
