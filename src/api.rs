//! The `api` module — the HTTP layer (AGENTS.md §3): JSON:API, Bearer auth,
//! rate limiting, error mapping, OpenAPI and the router.
//!
//! G4, first sub-task: this façade plus the axum [`Router`](axum::Router)
//! assembled by [`router`](router::router) — the health probes and the
//! `/api/v1/*` placeholder routes. The auth / rate-limit / JSON:API / error /
//! handler submodules land in their own G4 sub-tasks.

pub mod auth;
pub mod error;
pub mod jsonapi;
pub mod rate_limit;
pub mod router;
