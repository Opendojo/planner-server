//! Shared axum state for the task API (G4).
//!
//! Handlers and the auth / rate-limit middleware read from this state, so the
//! [`crate::store::backend::TaskStore`] backend is injected at composition time
//! (AGENTS.md §6) instead of being hardcoded per-route.

use std::sync::Arc;

use crate::api::rate_limit::RateLimiter;
use crate::config::keys::KeysFile;
use crate::store::duckdb::DuckDbStore;
use crate::store::dyn_store::DynTaskStore;

/// Per-request state for the task API routes (G4).
#[derive(Clone)]
pub struct TaskApiState {
    /// API-key store consulted by the Bearer auth middleware.
    pub keys: KeysFile,
    /// Token-bucket limiter consulted by the rate-limit middleware.
    pub limiter: RateLimiter,
    /// Storage backend behind the task CRUD handlers. The object-safe view
    /// ([`DynTaskStore`]) is the backend swap point (AGENTS.md §6): the DSN
    /// scheme picks the concrete implementation at composition time in
    /// `main` — `async fn` in a trait is not `dyn`-compatible, hence the
    /// adapter.
    pub store: Arc<dyn DynTaskStore>,
}

impl std::fmt::Debug for TaskApiState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TaskApiState")
            .field("keys", &self.keys.keys.len())
            .field("limiter", &self.limiter)
            .field("store", &"<TaskStore>")
            .finish()
    }
}

impl TaskApiState {
    /// The composition default: no keys yet, the default token bucket and an
    /// in-memory task store over a scratch snapshot — for tests and local runs
    /// that do not configure a real backend yet.
    pub fn new() -> Self {
        let store = Arc::new(
            DuckDbStore::new(&std::env::temp_dir().join("planner-server/api/tasks.parquet"))
                .expect("the default task store must open"),
        );
        Self {
            keys: KeysFile::new_empty(),
            limiter: RateLimiter::new(50.0, 100.0),
            store,
        }
    }

    /// Build the state from an explicit key store, token bucket and backend —
    /// the composition root in `main` fills these from the configuration
    /// (AGENTS.md §6: backends are selected at composition time, never in the
    /// `api` module).
    pub fn with_backend(
        keys: KeysFile,
        limiter: RateLimiter,
        store: Arc<dyn DynTaskStore>,
    ) -> Self {
        Self {
            keys,
            limiter,
            store,
        }
    }
}

impl Default for TaskApiState {
    fn default() -> Self {
        Self::new()
    }
}
