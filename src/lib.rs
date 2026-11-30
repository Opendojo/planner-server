//! planner-server: a standards-first HTTP API for planned tasks.
//!
//! The crate is one package with a module tree (AGENTS.md §3):
//!
//! - [`domain`] — the pure business core: task model, status rules,
//!   validation. No I/O, no async, no frameworks.
//! - [`config`] — typed configuration (env → `PlannerConfig`) and API-key
//!   storage (peppered SHA-256, constant-time lookup). No I/O in the parse
//!   paths; the binary does the file access.
//! - `store` — `TaskStore` trait + DuckDB/Parquet (default) and
//!   PostgreSQL (feature) backends. *(G3)*
//! - `api` — HTTP layer: JSON:API, Bearer auth, rate limiting, errors.
//!   *(G4)*
//!
//! The binary ([`planner-server`](https://doc.rust-lang.org/cargo/reference/crate-types.html))
//! is the composition root only; all behaviour lives in this library so the
//! integration tests in `tests/` can import it.

pub mod config;
pub mod domain;
// G3: pub mod store;
// G4: pub mod api;
