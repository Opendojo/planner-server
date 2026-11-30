//! Environment parsing: raw `PLANNER_*` variables → [`PlannerConfig`].
//!
//! The parse functions take an environment accessor (`Fn(&str) ->
//! Option<String>`) instead of reading `std::env` directly, so tests can
//! feed synthetic environments. One convenience wrapper reads the real
//! process environment.

use std::path::PathBuf;

use crate::config::error::ConfigError;
use crate::config::server::{Backend, Environment, PlannerConfig, RateLimit, TlsConfig};

/// Environment variable names (single source of truth; also used by tests).
pub const VAR_ENV: &str = "PLANNER_ENV";
pub const VAR_ADDR: &str = "PLANNER_ADDR";
pub const VAR_TLS_CERT: &str = "PLANNER_TLS_CERT";
pub const VAR_TLS_KEY: &str = "PLANNER_TLS_KEY";
pub const VAR_DATA_DIR: &str = "PLANNER_DATA_DIR";
pub const VAR_KEYS_FILE: &str = "PLANNER_KEYS_FILE";
pub const VAR_BACKEND: &str = "PLANNER_BACKEND";
pub const VAR_RATE_RPS: &str = "PLANNER_RATE_LIMIT_RPS";
pub const VAR_RATE_BURST: &str = "PLANNER_RATE_LIMIT_BURST";

/// Defaults (AGENTS.md §5 / §16).
pub const DEFAULT_ADDR: &str = "127.0.0.1:8080";
pub const DEFAULT_DATA_DIR: &str = "data";
pub const DEFAULT_KEYS_FILE: &str = "config/keys.json";
pub const DEFAULT_RATE_RPS: u32 = 50;
pub const DEFAULT_RATE_BURST: u32 = 100;

fn parse_env_token(env: &impl Fn(&str) -> Option<String>) -> Result<Environment, ConfigError> {
    let Some(raw) = (env)(VAR_ENV) else {
        return Ok(Environment::Dev);
    };
    match raw.trim().to_ascii_lowercase().as_str() {
        "dev" => Ok(Environment::Dev),
        "test" => Ok(Environment::Test),
        "production" => Ok(Environment::Production),
        other => Err(ConfigError::InvalidEnv {
            var: VAR_ENV.into(),
            got: other.into(),
            hint: "expected dev, test, or production".into(),
        }),
    }
}

fn parse_addr(env: &impl Fn(&str) -> Option<String>) -> Result<String, ConfigError> {
    let raw = (env)(VAR_ADDR).unwrap_or_else(|| DEFAULT_ADDR.into());
    // `SocketAddr::from_str` accepts `host:port` and rejects bad ports.
    raw.parse::<std::net::SocketAddr>()
        .map(|_| raw.clone())
        .map_err(|e| ConfigError::InvalidEnv {
            var: VAR_ADDR.into(),
            got: raw,
            hint: format!("expected host:port ({e})"),
        })
}

fn parse_tls(env: &impl Fn(&str) -> Option<String>) -> Result<TlsConfig, ConfigError> {
    let cert = (env)(VAR_TLS_CERT);
    let key = (env)(VAR_TLS_KEY);
    match (cert.as_ref(), key.as_ref()) {
        (None, None) => Ok(TlsConfig::Plaintext),
        (Some(c), Some(k)) if !c.trim().is_empty() && !k.trim().is_empty() => {
            Ok(TlsConfig::Certs {
                cert: PathBuf::from(c),
                key: PathBuf::from(k),
            })
        }
        _ => Err(ConfigError::InvalidEnv {
            var: VAR_TLS_CERT.into(),
            got: cert.clone().unwrap_or_else(|| "<absent or blank>".into()),
            hint: "set both PLANNER_TLS_CERT and PLANNER_TLS_KEY, or neither".into(),
        }),
    }
}

fn parse_backend(env: &impl Fn(&str) -> Option<String>) -> Result<Backend, ConfigError> {
    let Some(raw) = (env)(VAR_BACKEND) else {
        return Ok(Backend::DuckDb);
    };
    match raw.trim().to_ascii_lowercase().as_str() {
        "duckdb" => Ok(Backend::DuckDb),
        "postgres" => Ok(Backend::Postgres),
        other => Err(ConfigError::InvalidEnv {
            var: VAR_BACKEND.into(),
            got: other.into(),
            hint: "expected duckdb or postgres".into(),
        }),
    }
}

fn parse_rate(env: &impl Fn(&str) -> Option<String>) -> Result<RateLimit, ConfigError> {
    let rps = (env)(VAR_RATE_RPS)
        .map(|raw| {
            raw.parse::<u32>().map_err(|e| ConfigError::InvalidEnv {
                var: VAR_RATE_RPS.into(),
                got: raw,
                hint: format!("expected a positive integer ({e})"),
            })
        })
        .transpose()?
        .unwrap_or(DEFAULT_RATE_RPS);
    let burst = (env)(VAR_RATE_BURST)
        .map(|raw| {
            raw.parse::<u32>().map_err(|e| ConfigError::InvalidEnv {
                var: VAR_RATE_BURST.into(),
                got: raw,
                hint: format!("expected a positive integer ({e})"),
            })
        })
        .transpose()?
        .unwrap_or(DEFAULT_RATE_BURST);
    if rps == 0 || burst == 0 {
        return Err(ConfigError::InvalidEnv {
            var: VAR_RATE_RPS.into(),
            got: format!("{rps} / {burst}"),
            hint: "rate limits must be positive".into(),
        });
    }
    Ok(RateLimit { rps, burst })
}

/// Path of the key file, from `PLANNER_KEYS_FILE` (default
/// [`DEFAULT_KEYS_FILE`]). Also used standalone by the `keys` CLI.
pub fn keys_file_path(env: &impl Fn(&str) -> Option<String>) -> PathBuf {
    (env)(VAR_KEYS_FILE)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_KEYS_FILE))
}

/// Build a [`PlannerConfig`] from the given environment accessor, applying
/// all validation rules — including **production requires TLS**.
pub fn planner_config_from(
    env: &impl Fn(&str) -> Option<String>,
) -> Result<PlannerConfig, ConfigError> {
    let env_mode = parse_env_token(env)?;
    let tls = parse_tls(env)?;
    if env_mode == Environment::Production && tls == TlsConfig::Plaintext {
        return Err(ConfigError::ProductionRequiresTls);
    }
    Ok(PlannerConfig {
        env: env_mode,
        addr: parse_addr(env)?,
        tls,
        data_dir: (env)(VAR_DATA_DIR)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(DEFAULT_DATA_DIR)),
        keys_file: keys_file_path(env),
        backend: parse_backend(env)?,
        rate_limit: parse_rate(env)?,
    })
}

/// Build a [`PlannerConfig`] from the real process environment.
pub fn planner_config() -> Result<PlannerConfig, ConfigError> {
    planner_config_from(&|key: &str| std::env::var(key).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env_map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    /// Parse from a synthetic environment (owned map → closure → no
    /// temporary-lifetime footguns under edition 2024).
    fn cfg(pairs: &[(&str, &str)]) -> Result<PlannerConfig, ConfigError> {
        let map = env_map(pairs);
        planner_config_from(&|key: &str| map.get(key).cloned())
    }

    #[test]
    fn all_defaults() {
        let cfg = cfg(&[]).unwrap();
        assert_eq!(cfg.env, Environment::Dev);
        assert_eq!(cfg.addr, DEFAULT_ADDR);
        assert!(matches!(cfg.tls, TlsConfig::Plaintext));
        assert_eq!(cfg.data_dir, PathBuf::from(DEFAULT_DATA_DIR));
        assert_eq!(cfg.keys_file, PathBuf::from(DEFAULT_KEYS_FILE));
        assert_eq!(cfg.backend, Backend::DuckDb);
        assert_eq!(
            cfg.rate_limit,
            RateLimit {
                rps: 50,
                burst: 100
            }
        );
    }

    #[test]
    fn overrides_are_honored() {
        let cfg = cfg(&[
            ("PLANNER_ENV", "test"),
            ("PLANNER_ADDR", "0.0.0.0:9000"),
            ("PLANNER_BACKEND", "postgres"),
            ("PLANNER_RATE_LIMIT_RPS", "5"),
        ])
        .unwrap();
        assert_eq!(cfg.env, Environment::Test);
        assert_eq!(cfg.addr, "0.0.0.0:9000");
        assert_eq!(cfg.backend, Backend::Postgres);
        assert_eq!(cfg.rate_limit.rps, 5);
        assert_eq!(cfg.rate_limit.burst, DEFAULT_RATE_BURST);
    }

    #[test]
    fn invalid_values_rejected_with_the_var_name() {
        for (var, bad) in [
            (VAR_ADDR, "not-an-addr"),
            (VAR_ADDR, "127.0.0.1:99999"),
            (VAR_BACKEND, "sqlite"),
            (VAR_RATE_RPS, "0"),
            (VAR_RATE_RPS, "abc"),
        ] {
            let err = cfg(&[(var, bad)]).unwrap_err();
            assert!(
                err.to_string().contains(var),
                "error should name {var}: {err}"
            );
        }
    }

    #[test]
    fn tls_paths_must_come_in_pairs() {
        let err = cfg(&[(VAR_TLS_CERT, "/cert.pem")]).unwrap_err();
        assert!(matches!(err, ConfigError::InvalidEnv { .. }));
        let ok = cfg(&[(VAR_TLS_CERT, "/cert.pem"), (VAR_TLS_KEY, "/key.pem")]).unwrap();
        assert!(matches!(&ok.tls, TlsConfig::Certs { .. }));
    }

    #[test]
    fn production_refuses_plaintext_but_accepts_tls() {
        let err = cfg(&[(VAR_ENV, "production")]).unwrap_err();
        assert!(matches!(err, ConfigError::ProductionRequiresTls));
        let ok = cfg(&[
            (VAR_ENV, "production"),
            (VAR_TLS_CERT, "/cert.pem"),
            (VAR_TLS_KEY, "/key.pem"),
        ])
        .unwrap();
        assert_eq!(ok.env, Environment::Production);
    }

    #[test]
    fn keys_file_path_overrides_the_default() {
        let map = env_map(&[(VAR_KEYS_FILE, "/opt/planner/keys.json")]);
        assert_eq!(
            keys_file_path(&|key: &str| map.get(key).cloned()),
            PathBuf::from("/opt/planner/keys.json")
        );
    }
}
