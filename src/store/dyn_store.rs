//! [`DynTaskStore`] — the object-safe view of [`crate::store::backend::TaskStore`] for `dyn` use.
//!
//! `async fn` in a trait (AGENTS.md §4/§6) is *not* object-safe: each method
//! desugars to a return-position impl trait that `dyn` cannot name (E0038).
//! The backend swap point — `TaskApiState` holding whichever store the DSN
//! selected, handed down from `main` (AGENTS.md §6) — needs `dyn`, so this
//! trait mirrors [`crate::store::backend::TaskStore`] with boxed `Send` futures. Backends opt in
//! with one line — `crate::impl_dyn_task_store!(MyBackend)` (see the macro).
//! Callers use it exactly like [`crate::store::backend::TaskStore`]: same operations, just boxable.

use std::future::Future;
use std::pin::Pin;

use crate::domain::{Task, TaskDraft, TaskId, TaskPatch};
use crate::store::backend::{TaskPage, TaskQuery};
use crate::store::error::StoreError;

/// A `Send` store-operation future, owned on the heap — the object-safe
/// counterpart of an `async fn` return.
pub type StoreFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The object-safe [`crate::store::backend::TaskStore`]: the same six operations, returning boxed
/// futures so the backend can be a `dyn` value (see the module docs for why).
///
/// Backends do not hand-implement this — `crate::impl_dyn_task_store!`
/// derives it from the [`crate::store::backend::TaskStore`] impl (one line per backend).
pub trait DynTaskStore: Send + Sync {
    /// Create and store a task from a draft.
    fn create<'a>(&'a self, draft: &'a TaskDraft) -> StoreFuture<'a, Result<Task, StoreError>>;

    /// Fetch one task; `None` if it does not exist.
    fn get<'a>(&'a self, id: &'a TaskId) -> StoreFuture<'a, Result<Option<Task>, StoreError>>;

    /// List tasks with filters, pagination and ordering.
    fn list<'a>(&'a self, query: &'a TaskQuery) -> StoreFuture<'a, Result<TaskPage, StoreError>>;

    /// Apply a patch to a stored task (optimistic concurrency).
    fn update<'a>(
        &'a self,
        id: &'a TaskId,
        expected_version: u64,
        patch: &'a TaskPatch,
    ) -> StoreFuture<'a, Result<Task, StoreError>>;

    /// Delete a stored task (optimistic concurrency).
    fn delete<'a>(
        &'a self,
        id: &'a TaskId,
        expected_version: u64,
    ) -> StoreFuture<'a, Result<(), StoreError>>;

    /// Health probe: can the backend read and write?
    fn ping(&self) -> StoreFuture<'_, Result<(), StoreError>>;
}

/// Derive [`DynTaskStore`] for a backend from its [`crate::store::backend::TaskStore`] impl: each
/// method boxes the backend's own `async fn` future.
///
/// The call must go through the *concrete* type — a blanket impl over a
/// generic `T` would hide the future's captures behind the return-position
/// `impl Future` and rustc could not prove `Send` (E0277); the macro body is
/// inspectable, so the proof holds. The `Send` guarantee is exactly what
/// axum's `Service` bound and the contract suite
/// (`tests/backend_contract.rs`) require.
#[macro_export]
macro_rules! impl_dyn_task_store {
    ($backend:ty) => {
        impl $crate::store::dyn_store::DynTaskStore for $backend {
            fn create<'a>(
                &'a self,
                draft: &'a $crate::domain::TaskDraft,
            ) -> $crate::store::dyn_store::StoreFuture<
                'a,
                std::result::Result<$crate::domain::Task, $crate::store::error::StoreError>,
            > {
                Box::pin($crate::store::backend::TaskStore::create(self, draft))
            }

            fn get<'a>(
                &'a self,
                id: &'a $crate::domain::TaskId,
            ) -> $crate::store::dyn_store::StoreFuture<
                'a,
                std::result::Result<
                    std::option::Option<$crate::domain::Task>,
                    $crate::store::error::StoreError,
                >,
            > {
                Box::pin($crate::store::backend::TaskStore::get(self, id))
            }

            fn list<'a>(
                &'a self,
                query: &'a $crate::store::backend::TaskQuery,
            ) -> $crate::store::dyn_store::StoreFuture<
                'a,
                std::result::Result<
                    $crate::store::backend::TaskPage,
                    $crate::store::error::StoreError,
                >,
            > {
                Box::pin($crate::store::backend::TaskStore::list(self, query))
            }

            fn update<'a>(
                &'a self,
                id: &'a $crate::domain::TaskId,
                expected_version: u64,
                patch: &'a $crate::domain::TaskPatch,
            ) -> $crate::store::dyn_store::StoreFuture<
                'a,
                std::result::Result<$crate::domain::Task, $crate::store::error::StoreError>,
            > {
                Box::pin($crate::store::backend::TaskStore::update(
                    self,
                    id,
                    expected_version,
                    patch,
                ))
            }

            fn delete<'a>(
                &'a self,
                id: &'a $crate::domain::TaskId,
                expected_version: u64,
            ) -> $crate::store::dyn_store::StoreFuture<
                'a,
                std::result::Result<(), $crate::store::error::StoreError>,
            > {
                Box::pin($crate::store::backend::TaskStore::delete(
                    self,
                    id,
                    expected_version,
                ))
            }

            fn ping(
                &self,
            ) -> $crate::store::dyn_store::StoreFuture<
                '_,
                std::result::Result<(), $crate::store::error::StoreError>,
            > {
                Box::pin($crate::store::backend::TaskStore::ping(self))
            }
        }
    };
}
