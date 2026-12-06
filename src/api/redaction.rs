//! Secret redaction for structured logs (AGENTS.md §11, G5c).
//!
//! Nothing in our own code logs key material today, but the redaction writer
//! makes that a structural guarantee rather than a convention: every line
//! written through `tracing` passes through [`redact_line`] first.

use std::io::{self, Write};

use tracing_subscriber::fmt::MakeWriter;

/// Replacement text for any redacted value.
const REDACTED: &str = "[REDACTED]";

/// Replace the hex value following a known field prefix (or the `planner_`
/// key prefix) with a fixed marker. Hex is ASCII, so byte and char indices
/// agree here.
fn redact_hex_values(line: &str, prefix: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(index) = rest.find(prefix) {
        let end = index + prefix.len();
        out.push_str(&rest[..end]);
        rest = &rest[end..];
        let count = rest.bytes().take_while(|b| b.is_ascii_hexdigit()).count();
        out.push_str(REDACTED);
        if count > 0 {
            rest = &rest[count..];
        }
    }
    out.push_str(rest);
    out
}

/// Redact `user:pass@` from Postgres URLs while keeping the host and path.
fn redact_dsn(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    for scheme in ["postgres://", "postgresql://"] {
        while let Some(index) = rest.find(scheme) {
            let end = index + scheme.len();
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            match rest.find('@') {
                Some(at) if !rest[..at].contains('/') => {
                    out.push_str(REDACTED);
                    out.push('@');
                    rest = &rest[at + 1..];
                }
                _ => {}
            }
        }
    }
    out.push_str(rest);
    out
}

/// Remove secrets from one formatted log line.
pub fn redact_line(line: &str) -> String {
    let line = redact_dsn(line);
    let line = redact_hex_values(&line, "planner_");
    let line = redact_hex_values(&line, "pepper=");
    redact_hex_values(&line, "sha256=")
}

/// A `Write` adapter that redacts each complete line before forwarding it.
pub struct RedactingWriter<W: Write> {
    inner: W,
    pending: String,
}

impl<W: Write> RedactingWriter<W> {
    /// Wrap a writer.
    pub fn new(inner: W) -> Self {
        Self {
            inner,
            pending: String::new(),
        }
    }
}

impl<W: Write> Write for RedactingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.pending.push_str(&String::from_utf8_lossy(buf));
        while let Some(end) = self.pending.find('\n') {
            let line: String = self.pending.drain(..=end).collect();
            self.inner.write_all(redact_line(&line).as_bytes())?;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if !self.pending.is_empty() {
            let line = std::mem::take(&mut self.pending);
            self.inner.write_all(redact_line(&line).as_bytes())?;
        }
        self.inner.flush()
    }
}

/// `MakeWriter` for `tracing_subscriber::fmt`, writing redacted stdout.
#[derive(Clone, Copy, Debug, Default)]
pub struct RedactingMakeWriter;

impl<'a> MakeWriter<'a> for RedactingMakeWriter {
    type Writer = RedactingWriter<io::Stdout>;

    fn make_writer(&'a self) -> Self::Writer {
        RedactingWriter::new(io::stdout())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_bearer_keys_and_key_material() {
        let line = format!(
            "request Authorization: Bearer planner_{} pepper=abcdef0123456789abcdef0123456789 sha256=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "a".repeat(64)
        );
        let redacted = redact_line(&line);
        assert!(!redacted.contains("planner_a"), "{redacted}");
        assert!(!redacted.contains("abcdef0123456789"), "{redacted}");
        assert!(!redacted.contains("0123456789abcdef"), "{redacted}");
        assert!(redacted.contains("[REDACTED]"));
    }

    #[test]
    fn redacts_postgres_credentials_but_keeps_the_host() {
        let line = "dsn postgres://alice:s3cret@db.internal:5432/planner connected";
        let redacted = redact_line(line);
        assert!(!redacted.contains("s3cret"), "{redacted}");
        assert!(!redacted.contains("alice"), "{redacted}");
        assert!(redacted.contains("db.internal:5432/planner"), "{redacted}");
    }

    #[test]
    fn ordinary_log_lines_are_untouched() {
        let line = "GET /api/v1/tasks 200 in 3ms\n";
        assert_eq!(redact_line(line), line);
    }

    #[test]
    fn writer_redacts_a_complete_line() {
        let mut writer = RedactingWriter::new(Vec::new());
        let line = format!("token planner_{}\n", "b".repeat(64));
        writer.write_all(line.as_bytes()).unwrap();
        writer.flush().unwrap();
        let output = String::from_utf8(writer.inner).unwrap();
        assert!(!output.contains("planner_b"), "{output}");
    }
}
