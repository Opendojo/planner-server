//! Task status vocabulary and the transition graph (AGENTS.md §7).
//!
//! Wire values are iCalendar `STATUS` tokens (RFC 5545 §3.8.1.11 as
//! redefined by RFC 10051 §11.2) plus two registered planner extensions
//! (`CHECKED`, `ACTED`). Tokens are **case-insensitive** on the wire; JSON
//! serializes the canonical uppercase form.
//!
//! The graph below is the §7 *proposed* default — final once decision
//! §16#3 is locked (TASKS.md).

use std::fmt;

use serde::{Deserialize, Serialize};

/// Task lifecycle status (RFC 5545 / RFC 10051 + planner extensions).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TaskStatus {
    /// Created, accepted, not yet planned (RFC 10051; default for new tasks).
    Pending,
    /// Planned: scheduled, waiting to start (RFC 5545).
    NeedsAction,
    /// Actively in progress (RFC 5545).
    InProcess,
    /// Done (RFC 5545).
    Completed,
    /// Will not be done (RFC 5545).
    Cancelled,
    /// Cannot be completed; needs follow-up (RFC 10051).
    Failed,
    /// Output verified by a reviewer (**planner extension**).
    Checked,
    /// The resulting action was dispatched; **terminal** (planner ext.).
    Acted,
}

impl TaskStatus {
    /// All status values (handy for tests and storage CHECK constraints).
    pub const fn all() -> [TaskStatus; 8] {
        [
            Self::Pending,
            Self::NeedsAction,
            Self::InProcess,
            Self::Completed,
            Self::Cancelled,
            Self::Failed,
            Self::Checked,
            Self::Acted,
        ]
    }

    /// The canonical iCalendar token (e.g. `"NEEDS-ACTION"`).
    pub const fn as_token(self) -> &'static str {
        match self {
            Self::Pending => "PENDING",
            Self::NeedsAction => "NEEDS-ACTION",
            Self::InProcess => "IN-PROCESS",
            Self::Completed => "COMPLETED",
            Self::Cancelled => "CANCELLED",
            Self::Failed => "FAILED",
            Self::Checked => "CHECKED",
            Self::Acted => "ACTED",
        }
    }

    /// Parse a token, **case-insensitively** (iCalendar rule); `None` if it
    /// is not in the controlled vocabulary.
    pub fn parse(token: &str) -> Option<Self> {
        match token.trim().to_ascii_uppercase().as_str() {
            "PENDING" => Some(Self::Pending),
            "NEEDS-ACTION" => Some(Self::NeedsAction),
            "IN-PROCESS" => Some(Self::InProcess),
            "COMPLETED" => Some(Self::Completed),
            "CANCELLED" => Some(Self::Cancelled),
            "FAILED" => Some(Self::Failed),
            "CHECKED" => Some(Self::Checked),
            "ACTED" => Some(Self::Acted),
            _ => None,
        }
    }

    /// Whether `self` is a terminal state (no outgoing edges).
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Acted)
    }

    /// Whether `self → to` is a legal edge of the transition graph
    /// (AGENTS.md §7 proposed default):
    ///
    /// `PENDING → NEEDS-ACTION → IN-PROCESS → COMPLETED → CHECKED → ACTED`
    /// plus `PENDING/NEEDS-ACTION → CANCELLED`, `IN-PROCESS → FAILED |
    /// CANCELLED`, `COMPLETED → IN-PROCESS` (reopen), `FAILED →
    /// NEEDS-ACTION` (retry). `ACTED` is terminal.
    pub const fn can_transition_to(self, to: Self) -> bool {
        matches!(
            (self, to),
            (Self::Pending, Self::NeedsAction | Self::Cancelled)
                | (Self::NeedsAction, Self::InProcess | Self::Cancelled)
                | (
                    Self::InProcess,
                    Self::Completed | Self::Failed | Self::Cancelled
                )
                | (Self::Completed, Self::Checked | Self::InProcess)
                | (Self::Failed, Self::NeedsAction)
                | (Self::Checked, Self::Acted)
        )
    }
}

impl fmt::Display for TaskStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_token())
    }
}

impl Serialize for TaskStatus {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_token())
    }
}

impl<'de> Deserialize<'de> for TaskStatus {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let token = String::deserialize(deserializer)?;
        Self::parse(&token)
            .ok_or_else(|| serde::de::Error::custom(format!("unknown task status {token:?}")))
    }
}

/// Execution qualifier, orthogonal to [`TaskStatus`] (RFC 10051 `SUBSTATE`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Substate {
    /// Healthy (the default).
    #[default]
    Ok,
    /// Something went wrong — a `reason` SHOULD be present.
    Error,
    /// Paused (e.g. blocked) — a `reason` SHOULD be present.
    Suspended,
}

impl Substate {
    /// The canonical iCalendar token (e.g. `"SUSPENDED"`).
    pub const fn as_token(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::Error => "ERROR",
            Self::Suspended => "SUSPENDED",
        }
    }

    /// Parse a token, **case-insensitively**; `None` if unknown.
    pub fn parse(token: &str) -> Option<Self> {
        match token.trim().to_ascii_uppercase().as_str() {
            "OK" => Some(Self::Ok),
            "ERROR" => Some(Self::Error),
            "SUSPENDED" => Some(Self::Suspended),
            _ => None,
        }
    }

    /// Whether this substate SHOULD carry a `reason` (RFC 10051).
    pub const fn needs_reason(self) -> bool {
        !matches!(self, Self::Ok)
    }
}

impl fmt::Display for Substate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_token())
    }
}

impl Serialize for Substate {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_token())
    }
}

impl<'de> Deserialize<'de> for Substate {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let token = String::deserialize(deserializer)?;
        Self::parse(&token)
            .ok_or_else(|| serde::de::Error::custom(format!("unknown substate {token:?}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_is_case_insensitive_and_strict() {
        assert_eq!(
            TaskStatus::parse("needs-action"),
            Some(TaskStatus::NeedsAction)
        );
        assert_eq!(
            TaskStatus::parse("  In-Process "),
            Some(TaskStatus::InProcess)
        );
        assert_eq!(TaskStatus::parse("IN_PROCESS"), None);
        assert_eq!(TaskStatus::parse("DONE"), None);
        assert_eq!(Substate::parse("suspended"), Some(Substate::Suspended));
        assert_eq!(Substate::parse("BLOCKED"), None);
    }

    #[test]
    fn happy_path_edges() {
        assert!(TaskStatus::Pending.can_transition_to(TaskStatus::NeedsAction));
        assert!(TaskStatus::NeedsAction.can_transition_to(TaskStatus::InProcess));
        assert!(TaskStatus::InProcess.can_transition_to(TaskStatus::Completed));
        assert!(TaskStatus::Completed.can_transition_to(TaskStatus::Checked));
        assert!(TaskStatus::Checked.can_transition_to(TaskStatus::Acted));
    }

    #[test]
    fn cancel_fail_reopen_retry_edges() {
        assert!(TaskStatus::Pending.can_transition_to(TaskStatus::Cancelled));
        assert!(TaskStatus::NeedsAction.can_transition_to(TaskStatus::Cancelled));
        assert!(TaskStatus::InProcess.can_transition_to(TaskStatus::Failed));
        assert!(TaskStatus::InProcess.can_transition_to(TaskStatus::Cancelled));
        assert!(TaskStatus::Completed.can_transition_to(TaskStatus::InProcess));
        assert!(TaskStatus::Failed.can_transition_to(TaskStatus::NeedsAction));
    }

    #[test]
    fn acted_is_the_only_terminal_state() {
        for to in TaskStatus::all() {
            assert!(!TaskStatus::Acted.can_transition_to(to));
        }
        assert!(TaskStatus::Acted.is_terminal());
        for s in TaskStatus::all() {
            if s != TaskStatus::Acted {
                assert!(!s.is_terminal(), "{s} must not be terminal");
            }
        }
    }

    #[test]
    fn no_jumps_no_reversals_no_self_loops() {
        assert!(!TaskStatus::Pending.can_transition_to(TaskStatus::Completed));
        assert!(!TaskStatus::Pending.can_transition_to(TaskStatus::InProcess));
        assert!(!TaskStatus::Pending.can_transition_to(TaskStatus::Failed));
        assert!(!TaskStatus::Completed.can_transition_to(TaskStatus::Failed));
        assert!(!TaskStatus::InProcess.can_transition_to(TaskStatus::NeedsAction));
        assert!(!TaskStatus::Completed.can_transition_to(TaskStatus::Pending));
        for s in TaskStatus::all() {
            assert!(!s.can_transition_to(s), "{s} → itself must be illegal");
        }
    }

    #[test]
    fn wire_form_is_uppercase_and_round_trips() {
        assert_eq!(
            serde_json::to_string(&TaskStatus::NeedsAction).unwrap(),
            "\"NEEDS-ACTION\""
        );
        assert_eq!(
            serde_json::to_string(&Substate::Suspended).unwrap(),
            "\"SUSPENDED\""
        );
        let s: TaskStatus = serde_json::from_str("\"needs-action\"").unwrap();
        assert_eq!(s, TaskStatus::NeedsAction);
        for status in TaskStatus::all() {
            let json = serde_json::to_string(&status).unwrap();
            let back: TaskStatus = serde_json::from_str(&json).unwrap();
            assert_eq!(status, back);
        }
        assert!(serde_json::from_str::<TaskStatus>("\"WONKY\"").is_err());
    }
}
