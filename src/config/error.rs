//! Errors produced while loading / validating configuration and key files.
//!
//! Every variant maps to a safe, operator-facing message (AGENTS.md §2.3);
//! details never reference client data.

use std::path::PathBuf;

use thiserror::Error;

/// A configuration source (environment variable or key file) was invalid.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ConfigError {
    /// An environment variable held a value that could not be used.
    #[error("environment variable {var} has invalid value {got:?} — {hint}")]
    InvalidEnv {
        /// The variable name (e.g. `PLANNER_ADDR`).
        var: String,
        /// The offending value.
        got: String,
        /// What the variable expects.
        hint: String,
    },

    /// `PLANNER_ENV=production` with a plaintext listener that is not
    /// loopback-bound — or `PLANNER_EXPOSURE=direct` without TLS.
    #[error(
        "production: a plaintext listener must bind to loopback (PLANNER_EXPOSURE=proxy) — or set PLANNER_TLS_CERT and PLANNER_TLS_KEY"
    )]
    ProductionRequiresTls,

    /// A `postgres://` DSN was configured but the binary was built without
    /// the `postgres` feature.
    #[error(
        "a postgres DSN is configured, but this build lacks the `postgres` feature — rebuild with `--features postgres` (lands in G6)"
    )]
    PostgresNotBuilt,

    /// The key file could not be read, parsed, or written.
    #[error("key file {path}: {detail}")]
    KeysFile {
        /// Path of the key file.
        path: PathBuf,
        /// One-line detail for operators (I/O / parse cause).
        detail: String,
    },

    /// A key with this name already exists and is not revoked.
    #[error("a key named {0} already exists and is not revoked")]
    DuplicateKeyName(String),

    /// A scope token outside the `read` / `write` vocabulary.
    #[error("unknown scope {0:?} — expected one of: read, write")]
    UnknownScope(String),

    /// A key name failed its format rules (blank or > 64 chars).
    #[error("invalid key name {0:?} — expected 1–64 non-blank characters")]
    InvalidKeyName(String),

    /// No active key with the given name exists (revoke target missing).
    #[error("no active key named {0:?}")]
    NoActiveKey(String),
}
