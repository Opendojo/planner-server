//! `Task` ⇄ `TaskRow`: the backend-agnostic row shape (AGENTS.md §10).
//!
//! A [`TaskRow`] holds values in storage-native shape — the raw 16 bytes of
//! the id, text, integers — in the order of
//! [`crate::store::schema::COLUMNS`]. Timestamps are stored as canonical
//! RFC 3339 strings with a **fixed 9-digit fractional part**
//! (`2026-12-01T09:00:00.123456789Z`): always `Z`, always full
//! nanosecond precision, so lexicographic comparison is chronological and
//! every instant round-trips through any backend (ADR-0002).

use uuid::Uuid;

use crate::domain::status::{Substate, TaskStatus};
use crate::domain::task::Task;
use crate::domain::time::Rfc3339Z;
use crate::store::error::StoreError;

/// One stored task, in storage-native shape.
///
/// The field order is the column order of
/// [`crate::store::schema::COLUMNS`] — keep in lockstep.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskRow {
    /// The 16 raw bytes of the UUIDv7 id (`BLOB`/`uuid` column).
    pub id: [u8; 16],
    /// 1–200 chars, non-blank (validated on write).
    pub title: String,
    /// `None` = SQL `NULL`.
    pub description: Option<String>,
    /// `None` = SQL `NULL`.
    pub assignee: Option<String>,
    /// iCalendar `STATUS` token (validated against the vocabulary on read).
    pub status: String,
    /// iCalendar `SUBSTATE` token (validated against the vocabulary on read).
    pub substate: String,
    /// `None` = SQL `NULL`.
    pub reason: Option<String>,
    /// 1..=9 (validated on read).
    pub priority: i32,
    /// Canonical timestamp, or `NULL`.
    pub due: Option<String>,
    /// `None` = SQL `NULL`.
    pub estimated_duration: Option<String>,
    /// Storage version, ≥ 1.
    pub version: i64,
    /// Canonical timestamp.
    pub created_at: String,
    /// Canonical timestamp.
    pub updated_at: String,
    /// Canonical timestamp, or `NULL`.
    pub completed_at: Option<String>,
}

/// Render an instant as the canonical storage timestamp:
/// `YYYY-MM-DDTHH:MM:SS.fffffffffZ` with a **fixed 9-digit** fraction.
///
/// The wire format (`Rfc3339Z`'s serde) uses minimal fractional digits
/// (ADR-#16, lossless); storage fixes the width so that byte-wise string
/// comparison is chronological. Every instant the domain accepts
/// (4-digit years) maps to a string of this exact width.
pub fn to_canonical(ts: &Rfc3339Z) -> String {
    let secs = ts.0.format("%Y-%m-%dT%H:%M:%S").to_string();
    format!("{secs}.{:09}Z", ts.0.timestamp_subsec_nanos())
}

/// Parse a storage timestamp back into an instant.
///
/// Accepts the canonical 9-digit form and any shorter RFC 3339 `Z`
/// fraction (forward-compatibility with earlier file versions); the
/// result is exact — sub-nanosecond storage does not exist.
pub fn from_canonical(raw: &str) -> Result<Rfc3339Z, StoreError> {
    chrono::DateTime::parse_from_rfc3339(raw)
        .map(|t| Rfc3339Z(t.with_timezone(&chrono::Utc)))
        .map_err(|e| StoreError::Driver {
            detail: format!("stored timestamp {raw:?} is not RFC 3339 ({e})"),
        })
}

/// The 16-byte form of a task id for the `BLOB`/`uuid` column.
pub fn id_bytes(id: &crate::domain::TaskId) -> [u8; 16] {
    *id.as_uuid().as_bytes()
}

/// A stored id back into a [`TaskId`](crate::domain::TaskId).
///
/// Any deviation from exactly 16 bytes means the file is corrupted
/// (we are the only writer) → [`StoreError::Driver`].
pub fn id_from_bytes(bytes: &[u8]) -> Result<crate::domain::TaskId, StoreError> {
    if bytes.len() != 16 {
        return Err(StoreError::Driver {
            detail: format!("id column held {} bytes, expected 16", bytes.len()),
        });
    }
    let mut buf = [0u8; 16];
    buf.copy_from_slice(bytes);
    Ok(crate::domain::TaskId::from_uuid(Uuid::from_bytes(buf)))
}

/// A valid [`Task`] to its storage row (infallible — a `Task` always
/// satisfies the domain invariants, so the fields are already in a
/// storable shape).
pub fn row_from_task(task: &Task) -> TaskRow {
    TaskRow {
        id: id_bytes(&task.id),
        title: task.title.clone(),
        description: task.description.clone(),
        assignee: task.assignee.clone(),
        status: task.status.as_token().to_string(),
        substate: task.substate.as_token().to_string(),
        reason: task.reason.clone(),
        priority: task.priority as i32,
        due: task.due.as_ref().map(to_canonical),
        estimated_duration: task.estimated_duration.clone(),
        version: task.version as i64,
        created_at: to_canonical(&task.created_at),
        updated_at: to_canonical(&task.updated_at),
        completed_at: task.completed_at.as_ref().map(to_canonical),
    }
}

/// A storage row back into a [`Task`], **validating every field** against
/// the domain rules.
///
/// We are the only writer, so a failing row means the stored file is
/// corrupted → [`StoreError::Driver`] (safe message, detail for logs).
/// Free-text fields (`title`, `description`, `assignee`,
/// `estimated_duration`) are stored verbatim: they were validated on
/// write, and re-validating here could break reads of older files after a
/// validation tightening. The controlled vocabulary (status/substate) and
/// the numeric bounds are checked because a violation would make the row
/// meaningless.
pub fn task_from_row(row: &TaskRow) -> Result<Task, StoreError> {
    let status = TaskStatus::parse(&row.status).ok_or_else(|| StoreError::Driver {
        detail: format!(
            "stored status token {:?} is not in the vocabulary",
            row.status
        ),
    })?;
    let substate = Substate::parse(&row.substate).ok_or_else(|| StoreError::Driver {
        detail: format!(
            "stored substate token {:?} is not in the vocabulary",
            row.substate
        ),
    })?;
    if !(1..=9).contains(&row.priority) {
        return Err(StoreError::Driver {
            detail: format!("stored priority {} is out of range 1..=9", row.priority),
        });
    }
    if row.version < 1 {
        return Err(StoreError::Driver {
            detail: format!("stored version {} is below 1", row.version),
        });
    }
    let corrupt = |field: &str, raw: &str| StoreError::Driver {
        detail: format!("{field} column held unparseable value {raw:?}"),
    };
    let due = row
        .due
        .as_deref()
        .map(|raw| from_canonical(raw).map_err(|_| corrupt("due", raw)))
        .transpose()?;
    let completed_at = row
        .completed_at
        .as_deref()
        .map(|raw| from_canonical(raw).map_err(|_| corrupt("completed_at", raw)))
        .transpose()?;
    Ok(Task {
        id: id_from_bytes(&row.id)?,
        title: row.title.clone(),
        description: row.description.clone(),
        assignee: row.assignee.clone(),
        status,
        substate,
        reason: row.reason.clone(),
        priority: row.priority as u8,
        due,
        estimated_duration: row.estimated_duration.clone(),
        version: row.version as u64,
        created_at: from_canonical(&row.created_at)
            .map_err(|_| corrupt("created_at", &row.created_at))?,
        updated_at: from_canonical(&row.updated_at)
            .map_err(|_| corrupt("updated_at", &row.updated_at))?,
        completed_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::TaskDraft;

    fn instant(s: &str) -> Rfc3339Z {
        Rfc3339Z(
            chrono::DateTime::parse_from_rfc3339(s)
                .unwrap()
                .with_timezone(&chrono::Utc),
        )
    }

    fn full_task() -> Task {
        Task {
            id: crate::domain::TaskId::from_uuid(Uuid::from_bytes([
                0x01, 0x81, 0x11, 0xd9, 0x4d, 0xe9, 0x8a, 0x78, 0x1c, 0x3f, 0x9b, 0x2a, 0x6e, 0x4d,
                0x55, 0x07,
            ])),
            title: format!("héllo — {}", "w".repeat(150)),
            description: Some("long text\nwith «quotes» & symbols".into()),
            assignee: Some("ada".into()),
            status: TaskStatus::InProcess,
            substate: Substate::Error,
            reason: Some("vendor outage".into()),
            priority: 3,
            due: Some(instant("2026-12-01T09:30:00.123456789Z")),
            estimated_duration: Some("P1DT6H".into()),
            version: 7,
            created_at: instant("2026-11-29T10:00:00Z"),
            updated_at: instant("2026-11-30T08:00:00.5Z"),
            completed_at: None,
        }
    }

    #[test]
    fn round_trip_is_lossless() {
        let task = full_task();
        let row = row_from_task(&task);
        assert_eq!(task_from_row(&row).unwrap(), task);
    }

    #[test]
    fn minimal_task_round_trips() {
        let task = Task::from_draft(&TaskDraft {
            title: "t".into(),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(task_from_row(&row_from_task(&task)).unwrap(), task);
    }

    #[test]
    fn canonical_form_is_fixed_width_and_z() {
        assert_eq!(
            to_canonical(&instant("2026-12-01T09:00:00Z")),
            "2026-12-01T09:00:00.000000000Z"
        );
        assert_eq!(
            to_canonical(&instant("2026-12-01T09:00:00.123456789Z")),
            "2026-12-01T09:00:00.123456789Z"
        );
        assert_eq!(
            to_canonical(&instant("2026-12-01T09:00:00.123456789Z")).len(),
            30
        );
        assert_eq!(
            to_canonical(&instant("9999-12-31T23:59:59.999999999Z")),
            "9999-12-31T23:59:59.999999999Z"
        );
    }

    #[test]
    fn canonical_ordering_matches_instant_ordering() {
        let a = instant("2026-12-01T09:00:00.999999999Z");
        let b = instant("2026-12-01T09:00:01Z");
        let c = instant("2026-12-01T09:00:01.000000001Z");
        assert!(a < b && b < c);
        assert!(to_canonical(&a) < to_canonical(&b));
        assert!(to_canonical(&b) < to_canonical(&c));
    }

    #[test]
    fn from_canonical_accepts_any_rfc3339_z_fraction() {
        assert_eq!(
            from_canonical("2026-12-01T09:00:00Z").unwrap(),
            instant("2026-12-01T09:00:00Z")
        );
        assert_eq!(
            from_canonical("2026-12-01T09:00:00.123Z").unwrap(),
            instant("2026-12-01T09:00:00.123Z")
        );
        assert!(from_canonical("yesterday").is_err());
        assert!(from_canonical("2026-12-01T09:00:00").is_err());
    }

    #[test]
    fn id_bytes_round_trips() {
        let id = crate::domain::TaskId::new();
        let back = id_from_bytes(&id_bytes(&id)).unwrap();
        assert_eq!(id, back);
    }

    #[test]
    fn id_from_bytes_rejects_wrong_length() {
        assert!(matches!(
            id_from_bytes(&[0u8; 15]),
            Err(StoreError::Driver { .. })
        ));
    }

    #[test]
    fn task_from_row_rejects_corrupt_rows() {
        let mut row = row_from_task(&full_task());
        row.status = "DONE".into();
        assert!(matches!(
            task_from_row(&row),
            Err(StoreError::Driver { .. })
        ));

        let mut row = row_from_task(&full_task());
        row.substate = "MAYBE".into();
        assert!(matches!(
            task_from_row(&row),
            Err(StoreError::Driver { .. })
        ));

        let mut row = row_from_task(&full_task());
        row.priority = 11;
        assert!(matches!(
            task_from_row(&row),
            Err(StoreError::Driver { .. })
        ));

        let mut row = row_from_task(&full_task());
        row.version = 0;
        assert!(matches!(
            task_from_row(&row),
            Err(StoreError::Driver { .. })
        ));

        let mut row = row_from_task(&full_task());
        row.created_at = "not a date".into();
        assert!(matches!(
            task_from_row(&row),
            Err(StoreError::Driver { .. })
        ));
    }
}
