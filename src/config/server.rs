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

/// Where the store lives — the DSN **scheme selects the backend**
/// (`PLANNER_DSN`; `duckdb:…` or `postgres://…`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dsn {
    /// `duckdb:<path>` — the Parquet file. Relative paths resolve against
    /// the data directory when the store is built (G3).
    DuckDb {
        /// File path as given (absolute, or relative to the data dir).
        path: PathBuf,
    },
    /// `postgres://…` — connection URL. **May contain credentials**: never
    /// log or display it (the `postgres` feature, G6).
    Postgres {
        /// The full connection URL (redact before printing).
        url: String,
    },
}

impl Dsn {
    /// The backend this DSN selects.
    pub fn backend(&self) -> Backend {
        match self {
            Dsn::DuckDb { .. } => Backend::DuckDb,
            Dsn::Postgres { .. } => Backend::Postgres,
        }
    }
}

/// How the listener is exposed to the network (drives the security rules
/// in `env` and the G5 behaviour; `PLANNER_EXPOSURE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exposure {
    /// A TLS-terminating reverse proxy / load balancer sits in front. The
    /// listener may be plaintext **only when bound to loopback**; with an
    /// internal TLS cert pair it may bind wider (separate infrastructure).
    /// We send no HSTS (the edge does) and (later) may read
    /// `X-Forwarded-For` for logs only.
    Proxy,
    /// This server **is** the TLS edge. TLS is mandatory in production, no
    /// HSTS suppression, forwarded headers ignored.
    Direct,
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
    /// Storage DSN (`PLANNER_DSN`); the scheme selects the backend.
    pub dsn: Dsn,
    /// Network exposure (`PLANNER_EXPOSURE`); drives the production rules.
    pub exposure: Exposure,
    /// Per-key rate limiting.
    pub rate_limit: RateLimit,
}
