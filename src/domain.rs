//! The pure business core: task model, status rules, validation, IDs, time.
//!
//! **This module is pure Rust** (AGENTS.md §6): no `tokio`, no `std::fs`,
//! no network, no `env` access; it must not `use` anything from `store`,
//! `api`, or `config`. Everything here is unit-testable without I/O.

pub mod error;
pub mod id;
pub mod status;
pub mod task;
pub mod time;
pub mod validate;

pub use error::DomainError;
pub use id::TaskId;
pub use status::{Substate, TaskStatus};
pub use task::{Task, TaskDraft, TaskPatch};
pub use time::{Rfc3339Z, now};
