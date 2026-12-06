//! PostgreSQL backend — a G3 stub; the real implementation lands in G6.
//!
//! Compiled only with the `postgres` cargo feature (off by default,
//! AGENTS.md §10). Until G6, every operation returns
//! [`StoreError::PostgresUnimplemented`]; the backend contract suite
//! (`tests/backend_contract.rs`) pins that surface.

use crate::domain::task::Task;
use crate::domain::{TaskDraft, TaskId, TaskPatch};
use crate::store::backend::{TaskPage, TaskQuery, TaskStore};
use crate::store::error::StoreError;

/// The (not-yet-implemented) PostgreSQL backend.
///
/// Exists so the `postgres` feature compiles and so `main`'s backend
/// selection has a type to hand back; the DSN is deliberately not kept —
/// G6 will parse and validate it at construction.
pub struct PgStore;

impl PgStore {
    /// Construct the stub. (G6: this becomes DSN parsing + a pool.)
    pub fn new() -> Self {
        Self
    }
}

impl Default for PgStore {
    fn default() -> Self {
        Self::new()
    }
}

impl TaskStore for PgStore {
    async fn create(&self, _draft: &TaskDraft) -> Result<Task, StoreError> {
        Err(StoreError::PostgresUnimplemented)
    }

    async fn get(&self, _id: &TaskId) -> Result<Option<Task>, StoreError> {
        Err(StoreError::PostgresUnimplemented)
    }

    async fn list(&self, _query: &TaskQuery) -> Result<TaskPage, StoreError> {
        Err(StoreError::PostgresUnimplemented)
    }

    async fn update(
        &self,
        _id: &TaskId,
        _expected_version: u64,
        _patch: &TaskPatch,
    ) -> Result<Task, StoreError> {
        Err(StoreError::PostgresUnimplemented)
    }

    async fn delete(&self, _id: &TaskId, _expected_version: u64) -> Result<(), StoreError> {
        Err(StoreError::PostgresUnimplemented)
    }

    async fn ping(&self) -> Result<(), StoreError> {
        Err(StoreError::PostgresUnimplemented)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The stub reports itself as unimplemented on every operation — this
    /// is what the API layer (G4) maps to a safe `501`/`503`.
    #[tokio::test]
    async fn every_operation_is_unimplemented() {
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
            s.create(&TaskDraft::default()).await,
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

// The object-safe view for `dyn` use (backend swap point, AGENTS.md §6).
crate::impl_dyn_task_store!(PgStore);
