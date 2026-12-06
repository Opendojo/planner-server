//! The `api` module — the HTTP layer (AGENTS.md §3): JSON:API resource
//! envelopes, Bearer auth, rate limiting, error mapping, OpenAPI and the
//! [`router`](router::router_with_state).
//!
//! The health probes and the task CRUD routes sit behind Bearer
//! authentication and rate limiting; the utoipa-generated OpenAPI document
//! is served at `GET /api/v1/openapi.json`. Dependencies are injected at
//! composition time via [`state::TaskApiState`].

pub mod audit;
pub mod auth;
pub mod error;
pub mod handlers;
pub mod jsonapi;
pub mod openapi;
pub mod rate_limit;
pub mod redaction;
pub mod router;
pub mod state;
