//! End-to-end tests: spawn the built binary on a real loopback port and drive
//! it over HTTP / HTTPS with no in-process axum state (AGENTS.md §12).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream as AsyncTcpStream;

/// Self-signed test certificate for `localhost` / `127.0.0.1`.
const CERT: &str = "\
-----BEGIN CERTIFICATE-----
MIIDBDCCAeygAwIBAgIUYNywYNJCubftD1KTp9Kzr2h5h54wDQYJKoZIhvcNAQEL
BQAwFDESMBAGA1UEAwwJbG9jYWxob3N0MB4XDTI2MTIwNjE0MjM1MloXDTM2MTIw
MzE0MjM1MlowFDESMBAGA1UEAwwJbG9jYWxob3N0MIIBIjANBgkqhkiG9w0BAQEF
AAOCAQ8AMIIBCgKCAQEAuC8Z2RUmgyeJx+WAIeHZoD5d/ZOkczgqQTPM28EMZSwS
+Gu47P5vfR3tzQA9N2q/PFitI2SbdTdGF474J+WomyqFuiPy0Cq+HVX+fccqdB87
3mQhC3xhoGFVugXiiUNffhlr7ATCCY6WLbOAiG+5bdyJdSvoe2+OxzIcFvWmk0uu
8YMeBlhRE9+V3EWODgcnYTFf/Jj3OXn3aMVtX2nZRc60X48iE1jDWHvtimZDHr/Q
O2spO0Lb4D8ZYBnVLGCicmZhQ68kq0+RRaAtNZvLrE36Rh+/wJz9GC/XMPO1b3XO
y+35MuNYTYKJoRYS20vrpnUTR26Mi8MO1Goe+OafSwIDAQABo04wTDAdBgNVHQ4E
FgQU6C1Bs8YXRqSbv4fxaR9hCcvxR0kwDwYDVR0TAQH/BAUwAwEB/zAaBgNVHREE
EzARgglsb2NhbGhvc3SHBH8AAAEwDQYJKoZIhvcNAQELBQADggEBAEo6/+jVMXq5
8B0FP5tNQpTLPCAAPjPJQx9w2yk5AAm9LtcXmT8ft8XmpJzhkzGcvsHeEz/pXLE8
mwcNIMPcEXuqtFmWeJXjHkg6lz3L+T03iuzAbuFMbK3ml/inn7pDXDALadFA3hWA
Jkue9rnpAYce6CEIUURyKW5oock8Uv12V6zlTJ+jrz9I4R0ZF6x+umUHPabMrF8N
l174Vi7x1k0tNtd8HQPPL4cBYSRfV7ApJHcPyf7iC4CpSa+6fEVLtNyid/78U5NR
arTtBswz2z1kqYWqOfOpUsGqL6ONhb930F06ec8dABVagXBaMorTZYkDI8aJX6sv
0iikvO4Twvw=
-----END CERTIFICATE-----
";

/// Private key matching [`CERT`] — test material only, never deployed.
const KEY: &str = "\
-----BEGIN PRIVATE KEY-----
MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC4LxnZFSaDJ4nH
5YAh4dmgPl39k6RzOCpBM8zbwQxlLBL4a7js/m99He3NAD03ar88WK0jZJt1N0YX
jvgn5aibKoW6I/LQKr4dVf59xyp0HzveZCELfGGgYVW6BeKJQ19+GWvsBMIJjpYt
s4CIb7lt3Il1K+h7b47HMhwW9aaTS67xgx4GWFET35XcRY4OBydhMV/8mPc5efdo
xW1fadlFzrRfjyITWMNYe+2KZkMev9A7ayk7QtvgPxlgGdUsYKJyZmFDrySrT5FF
oC01m8usTfpGH7/AnP0YL9cw87Vvdc7L7fky41hNgomhFhLbS+umdRNHboyLww7U
ah745p9LAgMBAAECggEARbiqv7bWb9KBQRba5LiSgarqOInxuB38PNdnho5y6z9+
ZOSeSbRdLs8sDCy5f6dcgfMNg3bbtEj6swNPZAb3RtmXaqmeCngLpJ4/aoyAwRlr
t9lOewMYD7aY1YTRxuUmmlz0MhFxBF4h8mXfU4Z7ep9/t0eqR0OpGDWbVYOjDWF1
4n+zAyui5G1hY5VScP8DAbT19+jThcbQSQz82KWtk6yfYqCqHf+9PpPhWlZ/MeL2
zw8YjEgl6YE1/5U6Tpxt3YOlTGuPiKsLC1L3Bg6B+X7m44vrOMghkY/aF30hNOix
2JYs58/8EAkQtqc1G+4SrWYEh9Eb2Xi4JXv9bUesUQKBgQDjbpcCcespdDye15By
ecweNbfNhwwuKfkkrbxfdgbCfLOSaJSTAfPyP8xLRBiX6nby3lFwkC6ehL7YfSAk
uNFPU405VSGX+m3ZccIMG+83wnIEhOwkFaupO8Cz8Fo5Q60Hdtr1a9YBg8HeDPQn
ksucnnTy3fgSwS/SMD+RJFSUkQKBgQDPUc7VHhdZ7aKq5SpFGCuef+aGH8UU5jk7
8eoVMg2zpuwOfCfjTPTyDVwQ2es621p81CrxV3uCuxRx+fgQrZtx1J+OmGflVui/
kXmRDnj02b9PcsdiY8tdiH6j9qKxWY4wjCwu2B2jpOWW1cnJXPOgyhGY9KEPi6y5
RHX6EbW0GwKBgDkWDy177q0PEhBEx2sUi1mh3irmlPYZbwH34eqMM5IpvuEnAvQL
b3IE9YCG7S1kmsrHZuW8Kxd69nRco+7TvSYOMMqNRcth/qSv2ycy886pLflYa/V6
wwXNi8ces2bgR9Qxzy//C06CBe14juhH/nenhm9Xq+b5Osmldq810U0hAoGAJW62
8qHpQ3J1sXeJJ0qS7Z5YSBVKZ1ieMuWeB0+vS6Wy73aZWSAXBfFFk0FViJ38e5dv
XX4XLeaLbXzdvl0qOOZUHNIFyFHl2ljw4zECw+rg8P5fY7NzD6NKgl5Qx8bMtpVI
kPiyeU6XqaFWOsZOstRpUv2wavckK5th1dIGxcsCgYEAxAZKxkNGlPQCx15qZikD
uLq9nEaeH7yg0s7glE5z/hsBp22DfgyYJrXxiNtYZshbN+Sh5YngFemCx7OvY8iG
u2GhHa3vfIY/LY6o3bH5GDMV3kOooZrsU8gAwRxAR9CKTToN5g3D3Xi1AqN1EOF6
EqrUfaoagirXAtX4wNBYLeg=
-----END PRIVATE KEY-----
";

/// A running server process and its scratch directory.
struct Server {
    child: Child,
    temp: tempfile::TempDir,
    port: u16,
    write_key: String,
    read_key: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Parsed HTTP/1.1 response from a real socket.
#[derive(Debug)]
struct HttpResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl HttpResponse {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

fn generate_key(keys_file: &Path, name: &str, scopes: Option<&str>) -> String {
    let mut command = Command::new(env!("CARGO_BIN_EXE_planner-server"));
    command
        .env("PLANNER_KEYS_FILE", keys_file)
        .arg("keys")
        .arg("generate")
        .arg(format!("--name={name}"));
    if let Some(scopes) = scopes {
        command.arg(format!("--scopes={scopes}"));
    }
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "key generation failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

/// Spawn the built binary; `tls` selects TLS vs plaintext exposure.
fn spawn(tls: bool) -> Server {
    spawn_with_limits(tls, None, None)
}

/// Spawn with optional rate-limit overrides for the 429 e2e case.
fn spawn_with_limits(tls: bool, rps: Option<u32>, burst: Option<u32>) -> Server {
    let temp = tempfile::tempdir().unwrap();
    let keys_file = temp.path().join("keys.json");
    let write_key = generate_key(&keys_file, "ci", None);
    let read_key = generate_key(&keys_file, "reader", Some("read"));
    let port = free_port();

    let mut command = Command::new(env!("CARGO_BIN_EXE_planner-server"));
    command
        .env("PLANNER_KEYS_FILE", &keys_file)
        .env("PLANNER_DATA_DIR", temp.path().join("data"))
        .env("PLANNER_ADDR", format!("127.0.0.1:{port}"))
        .env("PLANNER_DSN", "duckdb:tasks.parquet")
        .env("PLANNER_ENV", "test")
        .env("RUST_LOG", "warn")
        .env("PLANNER_RATE_LIMIT_RPS", rps.unwrap_or(50).to_string())
        .env("PLANNER_RATE_LIMIT_BURST", burst.unwrap_or(100).to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::from(
            std::fs::File::create(temp.path().join("server.err")).unwrap(),
        ));
    if tls {
        let cert = temp.path().join("cert.pem");
        let key = temp.path().join("key.pem");
        std::fs::write(&cert, CERT).unwrap();
        std::fs::write(&key, KEY).unwrap();
        command
            .env("PLANNER_EXPOSURE", "direct")
            .env("PLANNER_TLS_CERT", cert)
            .env("PLANNER_TLS_KEY", key);
    }
    let child = command.spawn().unwrap();
    // Give the binary a moment to bind before the readiness loop starts.
    std::thread::sleep(Duration::from_millis(300));
    let mut server = Server {
        child,
        temp,
        port,
        write_key,
        read_key,
    };
    wait_ready(&mut server, tls);
    server
}

fn wait_ready(server: &mut Server, tls: bool) {
    for _ in 0..80 {
        if tls {
            if TcpStream::connect(("127.0.0.1", server.port)).is_ok() {
                std::thread::sleep(Duration::from_millis(300));
                return;
            }
        } else {
            let probe = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                request(server, "GET", "/healthz", None, None, None, None)
            }));
            if probe.is_ok_and(|response| response.status == 200) {
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("server did not become ready on port {}", server.port);
}

fn buildrequest(
    port: u16,
    method: &str,
    path: &str,
    auth: Option<&str>,
    content_type: Option<&str>,
    if_match: Option<&str>,
    body: Option<&str>,
) -> String {
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nAccept: */*\r\n"
    );
    if let Some(auth) = auth {
        request.push_str(&format!("Authorization: {auth}\r\n"));
    }
    if let Some(content_type) = content_type {
        request.push_str(&format!("Content-Type: {content_type}\r\n"));
    }
    if let Some(if_match) = if_match {
        request.push_str(&format!("If-Match: {if_match}\r\n"));
    }
    if let Some(body) = body {
        request.push_str(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
    } else {
        request.push_str("\r\n");
    }
    request
}

fn parse_response(raw: &[u8]) -> HttpResponse {
    let text = String::from_utf8_lossy(raw);
    let (head, body) = text.split_once("\r\n\r\n").expect("complete HTTP response");
    let mut lines = head.lines();
    let status = lines
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let headers = lines
        .filter_map(|line| {
            line.split_once(": ")
                .map(|(name, value)| (name.to_string(), value.trim().to_string()))
        })
        .collect();
    HttpResponse {
        status,
        headers,
        body: body.to_string(),
    }
}

/// Make a plaintext HTTP/1.1 request with raw sockets.
fn request(
    server: &Server,
    method: &str,
    path: &str,
    auth: Option<&str>,
    content_type: Option<&str>,
    if_match: Option<&str>,
    body: Option<&str>,
) -> HttpResponse {
    let mut stream = TcpStream::connect(("127.0.0.1", server.port))
        .unwrap_or_else(|err| panic!("connect for {method} {path} failed: {err}"));
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream
        .write_all(
            buildrequest(
                server.port,
                method,
                path,
                auth,
                content_type,
                if_match,
                body,
            )
            .as_bytes(),
        )
        .unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    parse_response(&raw)
}

/// Test-only verifier: accept the embedded self-signed certificate.
#[derive(Debug)]
struct AcceptAnyCert;

impl ServerCertVerifier for AcceptAnyCert {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Make an HTTPS request with rustls.
async fn tls_request(port: u16, method: &str, path: &str, auth: Option<&str>) -> HttpResponse {
    let config = rustls::ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AcceptAnyCert))
        .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    let stream = AsyncTcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let name = ServerName::try_from("localhost").unwrap();
    let mut stream = connector.connect(name, stream).await.unwrap();
    stream
        .write_all(buildrequest(port, method, path, auth, None, None, None).as_bytes())
        .await
        .unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    parse_response(&raw)
}

fn json(result: &HttpResponse) -> serde_json::Value {
    serde_json::from_str(&result.body).unwrap()
}

#[test]
fn binary_serves_crud_and_audits_over_real_http() {
    let server = spawn(false);
    let auth = format!("Bearer {}", server.write_key);
    let read_auth = format!("Bearer {}", server.read_key);

    let health = request(&server, "GET", "/healthz", None, None, None, None);
    assert_eq!(health.status, 200);
    assert_eq!(json(&health)["status"], "ok");

    let unauth = request(&server, "GET", "/api/v1/tasks", None, None, None, None);
    assert_eq!(unauth.status, 401);
    assert_eq!(
        unauth.header("www-authenticate"),
        Some("Bearer realm=\"planner\"")
    );

    let forbidden = request(
        &server,
        "POST",
        "/api/v1/tasks",
        Some(&read_auth),
        Some("application/vnd.api+json"),
        None,
        Some(r#"{"data":{"type":"tasks","attributes":{"title":"No"}}}"#),
    );
    assert_eq!(forbidden.status, 403);

    let create = request(
        &server,
        "POST",
        "/api/v1/tasks",
        Some(&auth),
        Some("application/vnd.api+json"),
        None,
        Some(
            r#"{"data":{"type":"tasks","attributes":{"title":"E2E task","description":"not in the audit"}}}"#,
        ),
    );
    assert_eq!(create.status, 201, "{}", create.body);
    assert_eq!(
        create.header("content-type"),
        Some("application/vnd.api+json")
    );
    assert_eq!(create.header("etag"), Some("\"v1\""));
    assert!(create.header("location").is_some());
    let id = json(&create)["data"]["id"].as_str().unwrap().to_string();

    let path = format!("/api/v1/tasks/{id}");
    let get = request(&server, "GET", &path, Some(&auth), None, None, None);
    assert_eq!(get.status, 200);
    assert_eq!(get.header("etag"), Some("\"v1\""));

    let patch_body =
        r#"{"data":{"type":"tasks","id":"PLACEHOLDER","attributes":{"status":"NEEDS-ACTION"}}}"#
            .replace("PLACEHOLDER", &id);
    let patch = request(
        &server,
        "PATCH",
        &path,
        Some(&auth),
        Some("application/vnd.api+json"),
        Some("\"v1\""),
        Some(&patch_body),
    );
    assert_eq!(patch.status, 200, "{}", patch.body);
    assert_eq!(patch.header("etag"), Some("\"v2\""));

    let delete = request(
        &server,
        "DELETE",
        &path,
        Some(&auth),
        None,
        Some("\"v2\""),
        None,
    );
    assert_eq!(delete.status, 204);
    let missing = request(&server, "GET", &path, Some(&auth), None, None, None);
    assert_eq!(missing.status, 404);

    let audit = std::fs::read_to_string(server.temp.path().join("data/audit.jsonl")).unwrap();
    let lines: Vec<serde_json::Value> = audit
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), 7, "one line per task request: {audit}");
    assert!(
        lines.iter().all(|line| {
            matches!(line["key"].as_str(), Some("ci" | "reader")) || line["key"].is_null()
        }),
        "unexpected key names: {audit}"
    );
    assert!(!audit.contains("planner_"));
    assert!(!audit.contains("not in the audit"));
}

#[test]
fn binary_rate_limits_repeated_requests() {
    let server = spawn_with_limits(false, Some(1), Some(2));
    let auth = format!("Bearer {}", server.write_key);
    let mut statuses = Vec::new();
    for _ in 0..4 {
        statuses.push(
            request(
                &server,
                "GET",
                "/api/v1/tasks",
                Some(&auth),
                None,
                None,
                None,
            )
            .status,
        );
    }
    assert_eq!(&statuses[..2], &[200, 200], "{statuses:?}");
    assert_eq!(&statuses[2..], &[429, 429], "{statuses:?}");
    let throttled = request(
        &server,
        "GET",
        "/api/v1/tasks",
        Some(&auth),
        None,
        None,
        None,
    );
    assert!(throttled.header("retry-after").is_some());
    let _ = throttled;
}

#[tokio::test]
async fn binary_serves_tls_with_hsts() {
    let server = spawn(true);
    let response = tls_request(server.port, "GET", "/healthz", None).await;
    assert_eq!(response.status, 200, "{}", response.body);
    assert_eq!(
        response.header("strict-transport-security"),
        Some("max-age=63072000")
    );

    let auth = format!("Bearer {}", server.write_key);
    let tasks = tls_request(server.port, "GET", "/api/v1/tasks", Some(&auth)).await;
    assert_eq!(tasks.status, 200, "{}", tasks.body);
    assert_eq!(
        tasks.header("content-type"),
        Some("application/vnd.api+json")
    );
}
