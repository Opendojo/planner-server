//! `planner-server` binary — the service composition root (AGENTS.md §3).
//!
//! G5 wires config / TLS / auth / rate limiting / storage / API here and
//! serves until graceful shutdown. Since G2 the binary also manages the
//! API-key store:
//!
//! ```text
//! planner-server keys generate --name=ci [--scopes=read,write]
//! planner-server keys list
//! planner-server keys revoke --name=ci
//! ```
//!
//! This file does orchestration and file I/O only — all rules (hashing,
//! scope vocabulary, config validation) live in the library.

use std::fs;
use std::io::BufReader;
use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::http::{HeaderValue, header};
use axum::serve::Listener;
use rustls::pki_types::CertificateDer;
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;
use tower_http::set_header::SetResponseHeaderLayer;

use planner_server::api::audit::AuditLog;
use planner_server::api::rate_limit::RateLimiter;
use planner_server::api::redaction::RedactingMakeWriter;
use planner_server::api::router::router_with_state;
use planner_server::api::state::TaskApiState;
use planner_server::config::{
    ConfigError, Dsn, Exposure, KeysFile, PlannerConfig, TlsConfig, keys_file_path, parse_scope,
    planner_config,
};
use planner_server::store::duckdb::DuckDbStore;
use planner_server::store::dyn_store::DynTaskStore;

/// A parsed command line.
#[derive(Debug)]
enum Cli {
    /// Run the HTTP server (G5).
    Serve,
    /// Manage the API-key store.
    Keys(KeysCmd),
    /// Regenerate the OpenAPI 3.1 contract file.
    OpenApi,
}

/// The `keys` subcommand and its options.
#[derive(Debug)]
enum KeysCmd {
    /// Create a key; its plaintext is printed exactly once.
    Generate {
        name: String,
        scopes: Vec<planner_server::config::Scope>,
    },
    /// List keys (name / scopes / created / revoked — never hashes).
    List,
    /// Revoke a key by name (it can no longer authenticate).
    Revoke { name: String },
}

/// A usage error (printed to stderr, exit code 2).
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("{0}")]
struct UsageError(String);

/// Parse a command line (starting after the program name).
fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Cli, UsageError> {
    let mut args = args.into_iter();
    let Some(first) = args.next() else {
        return Ok(Cli::Serve);
    };
    if first != "keys" {
        if first == "openapi" {
            return Ok(Cli::OpenApi);
        }
        return Err(UsageError(format!(
            "unknown subcommand {first:?} (expected `keys`; no subcommand runs the server)"
        )));
    }
    let Some(verb) = args.next() else {
        return Err(UsageError(
            "`keys` needs one of: generate, list, revoke".into(),
        ));
    };
    let mut name: Option<String> = None;
    let mut scopes: Vec<planner_server::config::Scope> = vec![
        planner_server::config::Scope::Read,
        planner_server::config::Scope::Write,
    ];
    let mut saw_flag = false;
    for arg in args {
        saw_flag = true;
        if let Some(value) = arg.strip_prefix("--name=") {
            name = Some(value.to_string());
        } else if let Some(value) = arg.strip_prefix("--scopes=") {
            scopes = value
                .split(',')
                .map(|token| parse_scope(token).map_err(|e| UsageError(format!("{e}"))))
                .collect::<Result<_, _>>()?;
            if scopes.is_empty() {
                return Err(UsageError("--scopes must list at least one scope".into()));
            }
        } else {
            return Err(UsageError(format!("unexpected argument {arg:?}")));
        }
    }
    match verb.as_str() {
        "generate" => {
            let Some(name) = name else {
                return Err(UsageError("`keys generate` needs --name=…".into()));
            };
            if name.trim().is_empty() {
                return Err(UsageError("key name must not be blank".into()));
            }
            Ok(Cli::Keys(KeysCmd::Generate { name, scopes }))
        }
        "list" => {
            if saw_flag {
                return Err(UsageError("`keys list` takes no options".into()));
            }
            Ok(Cli::Keys(KeysCmd::List))
        }
        "revoke" => {
            let Some(name) = name else {
                return Err(UsageError("`keys revoke` needs --name=…".into()));
            };
            Ok(Cli::Keys(KeysCmd::Revoke { name }))
        }
        other => Err(UsageError(format!(
            "unknown `keys` verb {other:?} (expected generate, list, revoke)"
        ))),
    }
}

/// `now` as the canonical wire timestamp (RFC 3339 `Z`).
fn now_rfc3339() -> String {
    planner_server::domain::time::to_rfc3339_z(planner_server::domain::time::now())
}

/// `read,write`-form rendering of a scope list.
fn scopes_csv(scopes: &[planner_server::config::Scope]) -> String {
    scopes
        .iter()
        .map(|scope| match scope {
            planner_server::config::Scope::Read => "read",
            planner_server::config::Scope::Write => "write",
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// Read the key file (missing file → "no keys yet" error with a hint).
fn load_keys(path: &Path) -> Result<KeysFile, ConfigError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(ConfigError::KeysFile {
                path: path.to_path_buf(),
                detail: "file does not exist yet — run `planner-server keys generate` first".into(),
            });
        }
        Err(err) => {
            return Err(ConfigError::KeysFile {
                path: path.to_path_buf(),
                detail: format!("cannot read ({err})"),
            });
        }
    };
    KeysFile::from_json(&text).map_err(|err| ConfigError::KeysFile {
        path: path.to_path_buf(),
        detail: format!("invalid JSON ({err})"),
    })
}

/// Persist the key file: parent directory created if needed, mode `0600`.
fn save_keys(path: &Path, store: &KeysFile) -> Result<(), ConfigError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|err| ConfigError::KeysFile {
            path: path.to_path_buf(),
            detail: format!("cannot create parent directory ({err})"),
        })?;
    }
    fs::write(path, store.to_json()).map_err(|err| ConfigError::KeysFile {
        path: path.to_path_buf(),
        detail: format!("cannot write ({err})"),
    })?;
    // Owner-only: the file contains the pepper that protects every key.
    fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(|err| {
        ConfigError::KeysFile {
            path: path.to_path_buf(),
            detail: format!("cannot set 0600 permissions ({err})"),
        }
    })
}

/// Execute a `keys` subcommand against the key file (used by `main` and
/// tested directly).
fn run_keys(cmd: &KeysCmd, path: &Path) -> Result<(), ConfigError> {
    match cmd {
        KeysCmd::Generate { name, scopes } => {
            let mut store = match load_keys(path) {
                Ok(store) => store,
                Err(ConfigError::KeysFile { detail, .. })
                    if detail.starts_with("file does not exist") =>
                {
                    KeysFile::new_empty()
                }
                Err(err) => return Err(err),
            };
            let plaintext = KeysFile::generate_plaintext();
            store.add(name, scopes.clone(), now_rfc3339(), &plaintext)?;
            save_keys(path, &store)?;
            // The one and only time the plaintext is shown (AGENTS.md §11).
            println!("{plaintext}");
            eprintln!(
                "key {name:?} saved to {} — shown exactly once, store it now",
                path.display()
            );
            Ok(())
        }
        KeysCmd::List => {
            let store = load_keys(path)?;
            if store.keys.is_empty() {
                eprintln!("no keys defined in {}", path.display());
                return Ok(());
            }
            for key in &store.keys {
                let status = key
                    .revoked
                    .as_deref()
                    .map(|at| format!("revoked {at}"))
                    .unwrap_or_else(|| "active".into());
                println!(
                    "{}  {}  created {}  {}",
                    key.name,
                    scopes_csv(&key.scopes),
                    key.created,
                    status
                );
            }
            Ok(())
        }
        KeysCmd::Revoke { name } => {
            let mut store = load_keys(path)?;
            store.revoke(name, now_rfc3339())?;
            save_keys(path, &store)?;
            println!("key {name:?} revoked");
            Ok(())
        }
    }
}

/// Regenerate the OpenAPI 3.1 contract from the utoipa document into
/// `openapi/planner.openapi.yaml`.
fn run_openapi() -> Result<(), String> {
    let doc = planner_server::api::openapi::openapi();
    let yaml = doc
        .to_yaml()
        .map_err(|err| format!("OpenAPI generation failed: {err}"))?;
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("openapi")
        .join("planner.openapi.yaml");
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("cannot create {}: {err}", parent.display()))?;
    }
    std::fs::write(&path, &yaml)
        .map_err(|err| format!("cannot write {}: {err}", path.display()))?;
    println!("wrote {}", path.display());
    Ok(())
}

/// Resolve the configured DSN to a Parquet path. Relative `duckdb:` paths
/// resolve against the data directory; a Postgres DSN is a stub in v1 and is
/// refused here before any credentials are logged.
fn parquet_path(dsn: &Dsn, data_dir: &Path) -> Result<PathBuf, String> {
    match dsn {
        Dsn::DuckDb { path } if path.is_absolute() => Ok(path.clone()),
        Dsn::DuckDb { path } => Ok(data_dir.join(path)),
        Dsn::Postgres { .. } => {
            Err("the postgres backend is a stub; set PLANNER_DSN=duckdb:… for v1".to_string())
        }
    }
}

/// Build the object-safe storage backend selected by the DSN.
fn build_store(cfg: &PlannerConfig) -> Result<Arc<dyn DynTaskStore>, String> {
    fs::create_dir_all(&cfg.data_dir)
        .map_err(|err| format!("cannot create data dir {}: {err}", cfg.data_dir.display()))?;
    let path = parquet_path(&cfg.dsn, &cfg.data_dir)?;
    let store = DuckDbStore::new(&path)
        .map_err(|err| format!("cannot open store {}: {err}", path.display()))?;
    Ok(Arc::new(store))
}

/// Compose the API state from validated configuration (AGENTS.md §6).
fn build_state(cfg: &PlannerConfig) -> Result<TaskApiState, String> {
    let keys = load_keys(&cfg.keys_file).map_err(|err| err.to_string())?;
    let limiter = RateLimiter::new(cfg.rate_limit.rps as f64, cfg.rate_limit.burst as f64);
    Ok(TaskApiState::with_backend(
        keys,
        limiter,
        build_store(cfg)?,
        Arc::new(AuditLog::new(&cfg.data_dir)),
    ))
}

/// Assemble the router, adding HSTS only when this server is the TLS edge.
fn build_app(cfg: &PlannerConfig, state: TaskApiState) -> axum::Router {
    let app = router_with_state(state);
    if cfg.exposure == Exposure::Direct {
        app.layer(SetResponseHeaderLayer::overriding(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=63072000"),
        ))
    } else {
        app
    }
}

/// Load PEM material and build a TLS 1.3-only server config. Missing or
/// malformed files produce a clean error; credentials are never logged.
fn load_tls_config(cfg: &PlannerConfig) -> Result<Option<rustls::ServerConfig>, String> {
    let (cert_path, key_path) = match &cfg.tls {
        TlsConfig::Plaintext => return Ok(None),
        TlsConfig::Certs { cert, key } => (cert, key),
    };
    let cert_file = fs::File::open(cert_path)
        .map_err(|err| format!("cannot read certificate {}: {err}", cert_path.display()))?;
    let certs = rustls_pemfile::certs(&mut BufReader::new(cert_file))
        .collect::<Result<Vec<CertificateDer<'static>>, _>>()
        .map_err(|err| format!("invalid certificate PEM: {err}"))?;
    if certs.is_empty() {
        return Err("the certificate file contains no certificates".to_string());
    }
    let key_file = fs::File::open(key_path)
        .map_err(|err| format!("cannot read private key {}: {err}", key_path.display()))?;
    let key = rustls_pemfile::private_key(&mut BufReader::new(key_file))
        .map_err(|err| format!("invalid private key PEM: {err}"))?
        .ok_or_else(|| "the private key file contains no key".to_string())?;
    // The `tls12` rustls feature is deliberately disabled in Cargo.toml, so
    // the builder's supported-version set contains TLS 1.3 only (RFC 8446).
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|err| format!("invalid certificate/key pair: {err}"))?;
    Ok(Some(config))
}

/// A TCP listener that completes a TLS handshake before handing the stream to
/// axum. Failed handshakes are logged and skipped; they do not kill the server.
struct TlsListener {
    inner: TcpListener,
    acceptor: TlsAcceptor,
}

impl axum::serve::Listener for TlsListener {
    type Io = tokio_rustls::server::TlsStream<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            let (stream, addr) = match self.inner.accept().await {
                Ok(pair) => pair,
                Err(err) => {
                    tracing::warn!("accept error: {err}");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    continue;
                }
            };
            match self.acceptor.accept(stream).await {
                Ok(stream) => return (stream, addr),
                Err(err) => tracing::debug!("TLS handshake failed from {addr}: {err}"),
            }
        }
    }

    fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.inner.local_addr()
    }
}

/// Resolve on SIGINT (Ctrl-C) or SIGTERM so deployments can stop gracefully.
async fn shutdown_signal() {
    let mut terminate =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = async {
            match terminate.as_mut() {
                Some(stream) => { stream.recv().await; }
                None => std::future::pending::<()>().await,
            }
        } => {}
    }
}

/// Structured stdout logging; G5c adds the secret-redaction layer.
fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .with_writer(RedactingMakeWriter)
        .init();
}

/// Serve the API on the configured address, over TLS 1.3 when certs are
/// configured and plaintext otherwise (dev/test, or loopback behind a proxy).
async fn run_serve(cfg: PlannerConfig) -> Result<(), String> {
    let addr: SocketAddr = cfg
        .addr
        .parse()
        .map_err(|err| format!("invalid listen address {:?}: {err}", cfg.addr))?;
    let app = build_app(&cfg, build_state(&cfg)?);
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|err| format!("cannot bind {addr}: {err}"))?;
    let shutdown = shutdown_signal();

    match load_tls_config(&cfg)? {
        Some(config) => {
            let tls = TlsListener {
                inner: listener,
                acceptor: TlsAcceptor::from(Arc::new(config)),
            };
            let local = tls.local_addr().map_err(|err| err.to_string())?;
            tracing::info!("listening on https://{local} (TLS 1.3 only)");
            axum::serve(tls, app)
                .with_graceful_shutdown(shutdown)
                .await
                .map_err(|err| format!("server error: {err}"))
        }
        None => {
            tracing::info!("listening on http://{addr} (plaintext; dev/test only)");
            axum::serve(listener, app)
                .with_graceful_shutdown(shutdown)
                .await
                .map_err(|err| format!("server error: {err}"))
        }
    }
}

#[tokio::main]
async fn main() {
    init_tracing();
    let cli = match parse_args(std::env::args().skip(1)) {
        Ok(cli) => cli,
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(2);
        }
    };
    match cli {
        Cli::Serve => {
            // Fail fast on a misconfigured deployment (validated config).
            let cfg = match planner_config() {
                Ok(cfg) => cfg,
                Err(err) => {
                    eprintln!("error: {err}");
                    std::process::exit(1);
                }
            };
            let exposure = match cfg.exposure {
                Exposure::Proxy => "proxy",
                Exposure::Direct => "direct",
            };
            // Never print the DSN: a Postgres URL may contain credentials.
            let store = match cfg.dsn {
                Dsn::DuckDb { .. } => "duckdb",
                Dsn::Postgres { .. } => "postgres",
            };
            tracing::info!(
                version = env!("CARGO_PKG_VERSION"),
                exposure,
                store,
                "starting planner-server"
            );
            if let Err(err) = run_serve(cfg).await {
                eprintln!("error: {err}");
                std::process::exit(1);
            }
        }
        Cli::OpenApi => {
            if let Err(err) = run_openapi() {
                eprintln!("error: {err}");
                std::process::exit(1);
            }
        }
        Cli::Keys(cmd) => {
            let path = keys_file_path(&|key: &str| std::env::var(key).ok());
            if let Err(err) = run_keys(&cmd, &path) {
                eprintln!("error: {err}");
                std::process::exit(1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, header};
    use planner_server::config::{Environment, RateLimit};
    use std::os::unix::fs::PermissionsExt;
    use tower::ServiceExt;

    fn test_config(exposure: Exposure, tls: TlsConfig) -> PlannerConfig {
        PlannerConfig {
            env: Environment::Dev,
            addr: "127.0.0.1:0".to_string(),
            tls,
            data_dir: std::path::PathBuf::from("/tmp/planner-test"),
            keys_file: std::path::PathBuf::from("/tmp/planner-test/keys.json"),
            dsn: Dsn::DuckDb {
                path: std::path::PathBuf::from("tasks.parquet"),
            },
            exposure,
            rate_limit: RateLimit {
                rps: 50,
                burst: 100,
            },
        }
    }

    fn test_app(cfg: &PlannerConfig) -> (axum::Router, tempfile::TempDir) {
        let temp = tempfile::tempdir().unwrap();
        let state = TaskApiState::with_backend(
            KeysFile::new_empty(),
            RateLimiter::new(50.0, 100.0),
            Arc::new(DuckDbStore::new(&temp.path().join("tasks.parquet")).unwrap()),
            Arc::new(AuditLog::new(temp.path())),
        );
        (build_app(cfg, state), temp)
    }

    #[tokio::test]
    async fn hsts_is_sent_only_for_direct_exposure() {
        let direct = test_config(Exposure::Direct, TlsConfig::Plaintext);
        let (app, _temp) = test_app(&direct);
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/healthz")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            response
                .headers()
                .get(header::STRICT_TRANSPORT_SECURITY)
                .and_then(|value| value.to_str().ok()),
            Some("max-age=63072000")
        );

        let proxy = test_config(Exposure::Proxy, TlsConfig::Plaintext);
        let (app, _temp) = test_app(&proxy);
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/healthz")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(
            response
                .headers()
                .get(header::STRICT_TRANSPORT_SECURITY)
                .is_none()
        );
    }

    #[test]
    fn tls_config_plaintext_needs_no_material() {
        let cfg = test_config(Exposure::Proxy, TlsConfig::Plaintext);
        assert!(load_tls_config(&cfg).unwrap().is_none());
    }

    #[test]
    fn missing_tls_material_is_a_clean_error() {
        let cfg = test_config(
            Exposure::Proxy,
            TlsConfig::Certs {
                cert: std::path::PathBuf::from("/tmp/planner-test/no-cert.pem"),
                key: std::path::PathBuf::from("/tmp/planner-test/no-key.pem"),
            },
        );
        let err = load_tls_config(&cfg).unwrap_err();
        assert!(err.contains("certificate"), "{err}");
    }

    fn argv(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|s| s.to_string()).collect()
    }

    fn key_path(dir: &std::path::Path) -> std::path::PathBuf {
        dir.join("config").join("keys.json")
    }

    #[test]
    fn parquet_path_resolves_relative_dsn_against_the_data_dir() {
        let dsn = Dsn::DuckDb {
            path: std::path::PathBuf::from("tasks.parquet"),
        };
        let data_dir = std::path::PathBuf::from("/var/lib/planner");
        assert_eq!(
            parquet_path(&dsn, &data_dir).unwrap(),
            data_dir.join("tasks.parquet")
        );

        let absolute = Dsn::DuckDb {
            path: std::path::PathBuf::from("/tmp/tasks.parquet"),
        };
        assert_eq!(
            parquet_path(&absolute, &data_dir).unwrap(),
            std::path::PathBuf::from("/tmp/tasks.parquet")
        );
    }

    #[test]
    fn no_subcommand_runs_the_server() {
        assert!(matches!(parse_args(argv(&[])).unwrap(), Cli::Serve));
    }

    #[test]
    fn generate_requires_a_name_and_defaults_to_read_write() {
        assert!(parse_args(argv(&["keys", "generate"])).is_err());
        match parse_args(argv(&["keys", "generate", "--name=ci"])).unwrap() {
            Cli::Keys(KeysCmd::Generate { name, scopes }) => {
                assert_eq!(name, "ci");
                assert_eq!(scopes.len(), 2);
            }
            _ => panic!("expected Generate"),
        }
    }

    #[test]
    fn explicit_scopes_are_parsed_and_revalidated() {
        let cli = parse_args(argv(&["keys", "generate", "--name=ci", "--scopes=read"])).unwrap();
        assert!(matches!(
            cli,
            Cli::Keys(KeysCmd::Generate { scopes, .. })
                if scopes == vec![planner_server::config::Scope::Read]
        ));
        assert!(parse_args(argv(&["keys", "generate", "--name=ci", "--scopes=admin"])).is_err());
        assert!(parse_args(argv(&["keys", "generate", "--name=ci", "--scopes="])).is_err());
    }

    #[test]
    fn list_rejects_options_and_revoke_requires_a_name() {
        assert!(parse_args(argv(&["keys", "list"])).is_ok());
        assert!(parse_args(argv(&["keys", "list", "--name=x"])).is_err());
        assert!(parse_args(argv(&["keys", "revoke"])).is_err());
        assert!(parse_args(argv(&["keys", "frobnicate"])).is_err());
        assert!(parse_args(argv(&["serve"])).is_err());
    }

    #[test]
    fn list_on_a_missing_file_is_a_kind_error_not_a_panic() {
        let dir = tempfile::tempdir().unwrap();
        let err = run_keys(&KeysCmd::List, &key_path(dir.path())).unwrap_err();
        let err = err.to_string();
        assert!(err.contains("does not exist"), "{err}");
    }

    #[test]
    fn full_key_lifecycle_file_is_0600_and_plaintext_never_persisted() {
        let dir = tempfile::tempdir().unwrap();
        let path = key_path(dir.path());
        let generate = || KeysCmd::Generate {
            name: "ci".into(),
            scopes: vec![
                planner_server::config::Scope::Read,
                planner_server::config::Scope::Write,
            ],
        };
        run_keys(&generate(), &path).unwrap();

        // Owner-only file, valid JSON, no plaintext material stored.
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "the key file must be 0600");
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"name\": \"ci\""));
        assert!(
            !text.contains("planner_"),
            "the plaintext must never be stored"
        );

        run_keys(&KeysCmd::List, &path).unwrap(); // prints the row

        run_keys(&KeysCmd::Revoke { name: "ci".into() }, &path).unwrap();
        // The name is reusable after revocation…
        run_keys(&generate(), &path).unwrap();
        // …and an unknown revoke target is a clean error.
        assert!(
            run_keys(
                &KeysCmd::Revoke {
                    name: "ghost".into()
                },
                &path
            )
            .is_err()
        );
    }

    #[test]
    fn duplicate_active_name_is_a_clean_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = key_path(dir.path());
        let generate = KeysCmd::Generate {
            name: "ci".into(),
            scopes: vec![planner_server::config::Scope::Read],
        };
        run_keys(&generate, &path).unwrap();
        let err = run_keys(&generate, &path).unwrap_err();
        assert!(err.to_string().contains("ci"));
    }
}
