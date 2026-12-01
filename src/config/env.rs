//! Environment parsing: raw `PLANNER_*` variables → [`PlannerConfig`].
//!
//! The parse functions take an environment accessor (`Fn(&str) ->
//! Option<String>`) instead of reading `std::env` directly, so tests can
//! feed synthetic environments. One convenience wrapper reads the real
//! process environment.

use std::path::PathBuf;

use crate::config::error::ConfigError;
use crate::config::server::{Dsn, Environment, Exposure, PlannerConfig, RateLimit, TlsConfig};

/// Environment variable names (single source of truth; also used by tests).
pub const VAR_ENV: &str = "PLANNER_ENV";
pub const VAR_ADDR: &str = "PLANNER_ADDR";
pub const VAR_TLS_CERT: &str = "PLANNER_TLS_CERT";
pub const VAR_TLS_KEY: &str = "PLANNER_TLS_KEY";
pub const VAR_DATA_DIR: &str = "PLANNER_DATA_DIR";
pub const VAR_KEYS_FILE: &str = "PLANNER_KEYS_FILE";
pub const VAR_DSN: &str = "PLANNER_DSN";
pub const VAR_EXPOSURE: &str = "PLANNER_EXPOSURE";
pub const VAR_RATE_RPS: &str = "PLANNER_RATE_LIMIT_RPS";
pub const VAR_RATE_BURST: &str = "PLANNER_RATE_LIMIT_BURST";

/// Defaults (AGENTS.md §5 / §16).
pub const DEFAULT_ADDR: &str = "127.0.0.1:8080";
pub const DEFAULT_DATA_DIR: &str = "data";
pub const DEFAULT_KEYS_FILE: &str = "config/keys.json";
/// Used when `PLANNER_DSN` is unset; the relative path resolves against
/// the data directory (`…/data/tasks.parquet`).
pub const DEFAULT_DSN: &str = "duckdb:tasks.parquet";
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

fn parse_addr(env: &impl Fn(&str) -> Option<String>) -> Result<std::net::SocketAddr, ConfigError> {
    let raw = (env)(VAR_ADDR).unwrap_or_else(|| DEFAULT_ADDR.into());
    // `SocketAddr::from_str` accepts `host:port` and rejects bad ports.
    raw.parse::<std::net::SocketAddr>()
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

/// `PLANNER_DSN` (default [`DEFAULT_DSN`]). The **scheme selects the
/// backend**: `duckdb:<path>` or `postgres://…`.
fn parse_dsn(env: &impl Fn(&str) -> Option<String>) -> Result<Dsn, ConfigError> {
    let raw = (env)(VAR_DSN).unwrap_or_else(|| DEFAULT_DSN.into());
    parse_dsn_string(&raw)
}

/// Parse a DSN string. Credential-carrying URLs are redacted in errors.
fn parse_dsn_string(raw: &str) -> Result<Dsn, ConfigError> {
    let raw = raw.trim();
    let invalid = |hint: &str| ConfigError::InvalidEnv {
        var: VAR_DSN.into(),
        got: redact_dsn_for_error(raw),
        hint: hint.into(),
    };
    if let Some(path) = raw.strip_prefix("duckdb:") {
        if path.trim().is_empty() {
            return Err(invalid(
                "an in-memory DuckDB store would lose all data — give it a file path, e.g. duckdb:tasks.parquet",
            ));
        }
        return Ok(Dsn::DuckDb {
            path: PathBuf::from(path.trim()),
        });
    }
    if raw.starts_with("postgres://") || raw.starts_with("postgresql://") {
        #[cfg(not(feature = "postgres"))]
        {
            return Err(ConfigError::PostgresNotBuilt);
        }
        #[cfg(feature = "postgres")]
        {
            return Ok(Dsn::Postgres {
                url: raw.to_string(),
            });
        }
    }
    Err(invalid("expected a `duckdb:…` or `postgres://…` DSN"))
}

/// DSNs may carry credentials (`postgres://user:pass@…`): show only the
/// scheme in error messages, never the rest.
fn redact_dsn_for_error(raw: &str) -> String {
    if let Some((scheme, _)) = raw.split_once(':')
        && matches!(scheme, "postgres" | "postgresql")
    {
        return format!("{scheme}://… (redacted — may contain credentials)");
    }
    raw.to_string()
}

/// `PLANNER_EXPOSURE` (`proxy` | `direct`; default `proxy`).
fn parse_exposure(env: &impl Fn(&str) -> Option<String>) -> Result<Exposure, ConfigError> {
    let Some(raw) = (env)(VAR_EXPOSURE) else {
        return Ok(Exposure::Proxy);
    };
    match raw.trim().to_ascii_lowercase().as_str() {
        "proxy" => Ok(Exposure::Proxy),
        "direct" => Ok(Exposure::Direct),
        other => Err(ConfigError::InvalidEnv {
            var: VAR_EXPOSURE.into(),
            got: other.into(),
            hint: "expected proxy or direct".into(),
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
/// all validation rules.
///
/// The production rule: a **plaintext** listener is legal only when bound
/// to loopback *and* `PLANNER_EXPOSURE=proxy` (a local reverse proxy is
/// the only client); `direct` exposure or a wider bind requires TLS.
pub fn planner_config_from(
    env: &impl Fn(&str) -> Option<String>,
) -> Result<PlannerConfig, ConfigError> {
    let env_mode = parse_env_token(env)?;
    let addr = parse_addr(env)?;
    let tls = parse_tls(env)?;
    let exposure = parse_exposure(env)?;
    let plaintext = matches!(tls, TlsConfig::Plaintext);
    let loopback = addr.ip().is_loopback();
    if env_mode == Environment::Production
        && plaintext
        && (exposure == Exposure::Direct || !loopback)
    {
        return Err(ConfigError::ProductionRequiresTls);
    }
    Ok(PlannerConfig {
        env: env_mode,
        addr: addr.to_string(),
        tls,
        data_dir: (env)(VAR_DATA_DIR)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(DEFAULT_DATA_DIR)),
        keys_file: keys_file_path(env),
        dsn: parse_dsn(env)?,
        exposure,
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
        assert_eq!(
            cfg.dsn,
            Dsn::DuckDb {
                path: PathBuf::from("tasks.parquet")
            }
        );
        assert_eq!(cfg.exposure, Exposure::Proxy);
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
            ("PLANNER_DSN", "duckdb:/var/lib/planner/tasks.parquet"),
            ("PLANNER_EXPOSURE", "direct"),
            ("PLANNER_RATE_LIMIT_RPS", "5"),
        ])
        .unwrap();
        assert_eq!(cfg.env, Environment::Test);
        assert_eq!(cfg.addr, "0.0.0.0:9000");
        assert_eq!(
            cfg.dsn,
            Dsn::DuckDb {
                path: PathBuf::from("/var/lib/planner/tasks.parquet")
            }
        );
        assert_eq!(cfg.exposure, Exposure::Direct);
        assert_eq!(cfg.rate_limit.rps, 5);
        assert_eq!(cfg.rate_limit.burst, DEFAULT_RATE_BURST);
    }

    #[test]
    fn invalid_values_rejected_with_the_var_name() {
        for (var, bad) in [
            (VAR_ADDR, "not-an-addr"),
            (VAR_ADDR, "127.0.0.1:99999"),
            (VAR_EXPOSURE, "sideways"),
            (VAR_DSN, "sqlite:///x.db"),
            (VAR_DSN, "tasks.parquet"), // no scheme — never guessed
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
    fn dsn_rules_and_redaction() {
        // In-memory is a data-loss trap — always rejected.
        assert!(cfg(&[(VAR_DSN, "duckdb:")]).is_err());
        // A `postgres://` DSN is feature-dependent:
        let parsed = cfg(&[(VAR_DSN, "postgres://u:secretpw@db:5432/planner")]);
        #[cfg(not(feature = "postgres"))]
        {
            // …without the feature it is a clean error…
            let err = parsed.unwrap_err();
            assert!(matches!(err, ConfigError::PostgresNotBuilt), "{err}");
            // …and the password never leaks into the message.
            assert!(!err.to_string().contains("secretpw"));
        }
        #[cfg(feature = "postgres")]
        {
            // …with it, it parses into `Dsn::Postgres` (G6 builds from it).
            assert!(matches!(parsed.unwrap().dsn, Dsn::Postgres { .. }));
        }
        // A malformed postgres URL (single colon) must also be redacted.
        let err = parse_dsn_string("postgres:u:secretpw@host")
            .unwrap_err()
            .to_string();
        assert!(!err.contains("secretpw"), "{err}");
        assert!(err.contains("redacted"), "{err}");
    }

    #[test]
    fn tls_paths_must_come_in_pairs() {
        let err = cfg(&[(VAR_TLS_CERT, "/cert.pem")]).unwrap_err();
        assert!(matches!(err, ConfigError::InvalidEnv { .. }));
        let ok = cfg(&[(VAR_TLS_CERT, "/cert.pem"), (VAR_TLS_KEY, "/key.pem")]).unwrap();
        assert!(matches!(&ok.tls, TlsConfig::Certs { .. }));
    }

    #[test]
    fn production_plaintext_matrix() {
        // proxy + loopback + plaintext → the reverse-proxy deployment.
        assert!(cfg(&[(VAR_ENV, "production"), (VAR_ADDR, "127.0.0.1:8080")]).is_ok());
        // proxy + wide bind + plaintext → refused.
        assert!(cfg(&[(VAR_ENV, "production"), (VAR_ADDR, "0.0.0.0:8080")]).is_err());
        // direct + plaintext (even loopback) → refused.
        assert!(
            cfg(&[
                (VAR_ENV, "production"),
                (VAR_EXPOSURE, "direct"),
                (VAR_ADDR, "127.0.0.1:8080")
            ])
            .is_err()
        );
        // TLS present → any bind, any exposure.
        assert!(
            cfg(&[
                (VAR_ENV, "production"),
                (VAR_ADDR, "0.0.0.0:8443"),
                (VAR_TLS_CERT, "/c.pem"),
                (VAR_TLS_KEY, "/k.pem")
            ])
            .is_ok()
        );
        // dev / test: anything goes (the escape hatch).
        assert!(cfg(&[(VAR_ENV, "dev"), (VAR_ADDR, "0.0.0.0:8080")]).is_ok());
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
