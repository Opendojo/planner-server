//! Shared axum state for the task API (G4).
//!
//! Handlers and the auth / rate-limit middleware read from this state, so the
//! [`crate::store::backend::TaskStore`] backend is injected at composition time
//! (AGENTS.md §6) instead of being hardcoded per-route.

use std::sync::Arc;

use crate::api::audit::AuditLog;
use crate::api::rate_limit::RateLimiter;
use crate::config::keys::KeysFile;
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
    /// Append-only audit trail; a failed append fails the request.
    pub audit: Arc<AuditLog>,
}

impl std::fmt::Debug for TaskApiState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TaskApiState")
            .field("keys", &self.keys.keys.len())
            .field("limiter", &self.limiter)
            .field("store", &"<TaskStore>")
            .field("audit", &"<AuditLog>")
            .finish()
    }
}

impl TaskApiState {
    /// Build the state from an explicit key store, token bucket and backend —
    /// the composition root in `main` fills these from the configuration
    /// (AGENTS.md §6: backends are selected at composition time, never in the
    /// `api` module). There is deliberately no implicit default: every test
    /// and every runtime builds its own dependencies.
    pub fn with_backend(
        keys: KeysFile,
        limiter: RateLimiter,
        store: Arc<dyn DynTaskStore>,
        audit: Arc<AuditLog>,
    ) -> Self {
        Self {
            keys,
            limiter,
            store,
            audit,
        }
    }
}
