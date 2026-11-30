//! Typed server configuration (AGENTS.md §3: `config` is a leaf).
//!
//! `PlannerConfig` and friends are plain data; all parsing/validation lives
//! in [`env`](crate::config::env). Nothing in this module touches I/O.

use std::path::PathBuf;

/// Deployment environment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Environment {
    /// Local development: plaintext HTTP allowed, permissive defaults.
    Dev,
    /// Test environment (used by integration tests).
    Test,
    /// Production: TLS is mandatory (enforced at parse time).
    Production,
}

/// Storage backend (selected at composition time, AGENTS.md §6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// Default: DuckDB over `$PLANNER_DATA_DIR/tasks.parquet`.
    DuckDb,
    /// Feature-gated; the implementation lands in G6.
    Postgres,
}

/// TLS material for the listener.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TlsConfig {
    /// No TLS — legal in `dev` / `test`, **refused** in `production`.
    Plaintext,
    /// PEM certificate + key file paths (TLS 1.3 via rustls, G5).
    Certs {
        /// Path to the PEM certificate chain.
        cert: PathBuf,
        /// Path to the PEM private key.
        key: PathBuf,
    },
}

/// Per-key rate-limit parameters (AGENTS.md §11; defaults per §16#8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RateLimit {
    /// Sustained requests per second per key.
    pub rps: u32,
    /// Bucket burst capacity per key.
    pub burst: u32,
}

/// The fully parsed server configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannerConfig {
    /// Deployment environment (`PLANNER_ENV`).
    pub env: Environment,
    /// Listener address `host:port` (`PLANNER_ADDR`; validated in `env`).
    pub addr: String,
    /// TLS material; `Plaintext` only outside production.
    pub tls: TlsConfig,
    /// Runtime data directory (`PLANNER_DATA_DIR`): parquet + audit file.
    pub data_dir: PathBuf,
    /// API-key store file (`PLANNER_KEYS_FILE`; 0600 JSON).
    pub keys_file: PathBuf,
    /// Storage backend (`PLANNER_BACKEND`).
    pub backend: Backend,
    /// Per-key rate limiting.
    pub rate_limit: RateLimit,
}
