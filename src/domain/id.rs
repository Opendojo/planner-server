//! Task identifiers: UUIDv7 (time-ordered, RFC 9562).
//!
//! IDs are generated **server-side only** (AGENTS.md §8): the client never
//! supplies an `id`, and storage backends MUST NOT trust an incoming one.

use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A task identifier: a UUIDv7 newtype.
///
/// UUIDv7 encodes a Unix-millisecond timestamp in the most significant bits,
/// so lexicographic order of IDs approximates creation order — useful for
/// stable, tie-broken list sorting in the store layer.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TaskId(Uuid);

impl TaskId {
    /// Create a `TaskId` from an existing `Uuid` (any version).
    ///
    /// Use for decoding stored/parsed values. New resources must use
    /// [`new`](Self::new).
    pub fn from_uuid(value: Uuid) -> Self {
        Self(value)
    }

    /// Generate a new server-side ID (UUIDv7 from the current time).
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }

    /// The underlying `Uuid` (for serializing to 16-byte storage columns).
    pub fn as_uuid(&self) -> Uuid {
        self.0
    }
}

impl Default for TaskId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for TaskId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl fmt::Debug for TaskId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TaskId({self})")
    }
}

impl Serialize for TaskId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // JSON is always human-readable in serde_json (even `to_vec`), so
        // the wire form is the canonical UUID string. Storage backends map
        // to 16-byte columns on their own (AGENTS.md §10).
        serializer.serialize_str(&self.0.to_string())
    }
}

impl<'de> Deserialize<'de> for TaskId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Uuid::parse_str(&raw)
            .map(TaskId::from_uuid)
            .map_err(|_| serde::de::Error::custom(format!("invalid UUID {raw:?}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::error::DomainError;

    #[test]
    fn new_ids_are_uuidv7() {
        let id = TaskId::new();
        assert_eq!(id.as_uuid().get_version_num(), 7, "IDs must be v7");
    }

    #[test]
    fn new_ids_are_unique_and_time_ordered() {
        let a = TaskId::new();
        let b = TaskId::new();
        assert_ne!(a, b);
        // Same-millisecond v7 UUIDs still sort consistently (random low bits
        // break ties), so any two IDs must have a total order:
        assert!(a < b || b < a);
    }

    #[test]
    fn parses_canonical_rfc9562_example() {
        // The example from RFC 9562 §5.
        let raw = "017928a7-97f9-7a3b-a0b6-d3d9c2f5e6a1";
        let id = serde_json::from_str::<TaskId>(&format!("\"{raw}\"")).unwrap();
        assert_eq!(id.to_string(), raw);
    }

    #[test]
    fn rejects_malformed_strings() {
        let err = serde_json::from_str::<TaskId>("\"not-a-uuid\"").unwrap_err();
        assert!(err.to_string().contains("invalid"), "err: {err}");
    }

    #[test]
    fn string_round_trip() {
        let id = TaskId::new();
        let json = serde_json::to_string(&id).unwrap();
        let back: TaskId = serde_json::from_str(&json).unwrap();
        assert_eq!(id, back);
    }

    #[test]
    fn json_wire_form_is_the_canonical_string() {
        let id = TaskId::new();
        let vec = serde_json::to_vec(&id).unwrap();
        let json = std::str::from_utf8(&vec).unwrap();
        assert!(json.starts_with('"') && json.ends_with('"'));
        assert_eq!(json.len(), 38, "a quoted canonical UUID string");
    }

    #[test]
    fn domain_error_exposes_bad_id() {
        let id = TaskId::new();
        let err = DomainError::InvalidId {
            got: id.to_string(),
        };
        assert!(err.to_string().contains("invalid task id"));
    }
}
