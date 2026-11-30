//! The `config` module (AGENTS.md §3): a **leaf** — no in-repo dependencies.
//!
//! - [`env`](mod@env) — `PLANNER_*` environment variables →
//!   [`server::PlannerConfig`], validated (production refuses plaintext HTTP).
//! - [`keys`] — API-key store: peppered SHA-256 digests (RFC 8725),
//!   constant-time lookup, revocation. Pure in-memory; the binary does I/O.
//! - [`error`] — [`ConfigError`].

pub mod env;
pub mod error;
pub mod keys;
pub mod server;

pub use env::{keys_file_path, planner_config, planner_config_from};
pub use error::ConfigError;
pub use keys::{KeyRecord, KeysFile, Scope, parse_scope};
pub use server::{Backend, Dsn, Environment, Exposure, PlannerConfig, RateLimit, TlsConfig};
