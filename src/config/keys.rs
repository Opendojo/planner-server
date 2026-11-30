//! API-key storage and lookup (AGENTS.md §11; RFC 8725).
//!
//! Keys are `planner_`-prefixed tokens of 128 random bits. The key file
//! (`0600` JSON, written by the binary) stores only `name`, the **peppered
//! SHA-256** digest, scopes, and lifecycle timestamps — never the plaintext.
//! Lookups hash the presented token and compare **constant-time**; a key
//! compares equal only against the pepper used to hash it.
//!
//! This module is pure: it parses and mutates in-memory files. File I/O
//! (read/write, permissions) lives in the binary.

/// Constant-time comparison (RFC 8725): the standard `constant_time_eq`
/// routine over the hex digests. Digest lengths are fixed (64), so the
/// length check leaks nothing.
fn ct_digests_equal(a: &str, b: &str) -> bool {
    constant_time_eq::constant_time_eq(a.as_bytes(), b.as_bytes())
}
use sha2::{Digest, Sha256};

use crate::config::error::ConfigError;

/// A permission scope (AGENTS.md §16#5, locked: `read` / `write`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Scope {
    /// Read access (GETs, list).
    Read,
    /// Write access (create / update / delete).
    Write,
}

/// Parse a `--scopes` / file scope token (case-insensitive).
pub fn parse_scope(token: &str) -> Result<Scope, ConfigError> {
    match token.trim().to_ascii_lowercase().as_str() {
        "read" => Ok(Scope::Read),
        "write" => Ok(Scope::Write),
        other => Err(ConfigError::UnknownScope(other.to_string())),
    }
}

/// One stored API key (file shape per AGENTS.md §11).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyRecord {
    /// Operator-chosen unique name (shown in `keys list` / audit logs).
    pub name: String,
    /// Hex `sha256(pepper ‖ plaintext)` — never the plaintext itself.
    pub sha256: String,
    /// Granted scopes.
    pub scopes: Vec<Scope>,
    /// Creation time, RFC 3339 `Z` (opaque to this module).
    pub created: String,
    /// Revocation time, RFC 3339 `Z`; `None` = active.
    pub revoked: Option<String>,
}

/// The on-disk key store (JSON document written by the binary).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeysFile {
    /// File format version (currently 1).
    pub version: u8,
    /// 32 hex chars (16 random bytes) mixed into every key hash.
    pub pepper: String,
    /// All keys, including revoked ones (audit trail).
    pub keys: Vec<KeyRecord>,
}

/// 16 random bytes as 32 lowercase hex chars (one `Uuid::new_v4()`).
fn random_hex() -> String {
    let uuid = uuid::Uuid::new_v4();
    hex(uuid.as_bytes().iter().copied())
}

/// Hex-encode bytes (lowercase, no separators).
fn hex(bytes: impl Iterator<Item = u8>) -> String {
    let mut s = String::new();
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

impl KeysFile {
    /// A new store with a fresh random pepper and no keys.
    pub fn new_empty() -> Self {
        Self {
            version: 1,
            pepper: random_hex(),
            keys: vec![],
        }
    }

    /// Generate a plaintext key: `planner_` + 64 hex chars (256 random bits
    /// from two v4 UUIDs). Printed **once** by the CLI, then discarded.
    pub fn generate_plaintext() -> String {
        let a = uuid::Uuid::new_v4();
        let b = uuid::Uuid::new_v4();
        let a = a.as_bytes();
        let b = b.as_bytes();
        format!(
            "planner_{}",
            hex(a.iter().copied().chain(b.iter().copied()))
        )
    }

    /// `sha256(pepper ‖ plaintext)` as lowercase hex.
    ///
    /// Keyed per RFC 8725: a captured key file alone cannot be replayed
    /// against the server, and the plaintext is never stored.
    pub fn hash_key(&self, plaintext: &str) -> String {
        let mut digest = Sha256::new();
        digest.update(self.pepper.as_bytes());
        digest.update(plaintext.as_bytes());
        hex(digest.finalize().iter().copied())
    }

    /// Whether an **active** (not revoked) key already uses `name`.
    pub fn has_active_name(&self, name: &str) -> bool {
        self.keys
            .iter()
            .any(|k| k.name == name && k.revoked.is_none())
    }

    /// Register a freshly generated plaintext key under `name`.
    ///
    /// Callers must pass at least one scope and a fresh plaintext (from
    /// [`Self::generate_plaintext`]). Fails on an existing active name.
    pub fn add(
        &mut self,
        name: &str,
        scopes: Vec<Scope>,
        created: String,
        plaintext: &str,
    ) -> Result<KeyRecord, ConfigError> {
        if name.trim().is_empty() || name.chars().count() > 64 {
            return Err(ConfigError::InvalidKeyName(name.to_string()));
        }
        if self.has_active_name(name) {
            return Err(ConfigError::DuplicateKeyName(name.to_string()));
        }
        let record = KeyRecord {
            name: name.to_string(),
            sha256: self.hash_key(plaintext),
            scopes,
            created,
            revoked: None,
        };
        self.keys.push(record.clone());
        Ok(record)
    }

    /// Find the **active** key whose token matches `plaintext`.
    ///
    /// The presented token is hashed with the file's pepper and compared
    /// constant-time against every stored digest; revoked keys never match.
    pub fn find_active(&self, plaintext: &str) -> Option<&KeyRecord> {
        let candidate = self.hash_key(plaintext);
        let mut index: Option<usize> = None;
        for (i, record) in self.keys.iter().enumerate() {
            if ct_digests_equal(&candidate, &record.sha256) {
                index = Some(i);
            }
        }
        index
            .and_then(|i| self.keys.get(i))
            .filter(|k| k.revoked.is_none())
    }

    /// Revoke a key by name, stamping `at` (RFC 3339 `Z`).
    pub fn revoke(&mut self, name: &str, at: String) -> Result<(), ConfigError> {
        for record in self.keys.iter_mut() {
            if record.name == name && record.revoked.is_none() {
                record.revoked = Some(at);
                return Ok(());
            }
        }
        Err(ConfigError::NoActiveKey(name.to_string()))
    }

    /// Serialize to pretty JSON (the binary writes it with mode `0600`).
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self)
            .expect("a KeysFile value cannot fail to serialize to JSON")
    }

    /// Parse a key-file document (unknown fields are rejected).
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }
}

impl KeyRecord {
    /// Whether this key grants `scope` (used by the API layer in G4).
    pub fn has_scope(&self, scope: Scope) -> bool {
        self.scopes.contains(&scope)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file_with(name: &str, scopes: Vec<Scope>) -> (KeysFile, String) {
        let mut f = KeysFile::new_empty();
        let pt = KeysFile::generate_plaintext();
        f.add(name, scopes, "2026-11-29T12:00:00Z".into(), &pt)
            .unwrap();
        (f, pt)
    }

    #[test]
    fn generated_plaintext_shape_and_entropy() {
        let a = KeysFile::generate_plaintext();
        let b = KeysFile::generate_plaintext();
        assert!(a.starts_with("planner_"));
        assert_eq!(a.len(), "planner_".len() + 64);
        assert!(a["planner_".len()..].chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b, "two generated keys must differ");
    }

    #[test]
    fn pepper_changes_the_digest() {
        let mut f = KeysFile::new_empty();
        let pt = KeysFile::generate_plaintext();
        let h1 = f.hash_key(&pt);
        assert_eq!(h1.len(), 64);
        f.pepper = "deadbeefdeadbeefdeadbeefdeadbeef".into();
        assert_ne!(h1, f.hash_key(&pt), "a different pepper must not verify");
    }

    #[test]
    fn find_active_matches_only_the_right_key() {
        let (mut f, pt1) = file_with("ci", vec![Scope::Read]);
        let pt2 = KeysFile::generate_plaintext();
        f.add(
            "deploy",
            vec![Scope::Read, Scope::Write],
            "2026-11-29T13:00:00Z".into(),
            &pt2,
        )
        .unwrap();
        let found = f.find_active(&pt1).unwrap();
        assert_eq!(found.name, "ci");
        assert!(found.has_scope(Scope::Read));
        assert!(!found.has_scope(Scope::Write));
        assert!(f.find_active(&pt2).unwrap().has_scope(Scope::Write));
        assert!(f.find_active(&KeysFile::generate_plaintext()).is_none());
    }

    #[test]
    fn revoked_keys_never_match_and_double_revoke_fails() {
        let (mut f, pt) = file_with("ci", vec![Scope::Read, Scope::Write]);
        f.revoke("ci", "2026-11-30T00:00:00Z".into()).unwrap();
        assert!(
            f.find_active(&pt).is_none(),
            "a revoked key must not authenticate"
        );
        assert!(f.revoke("ci", "2026-11-30T00:00:00Z".into()).is_err());
    }

    #[test]
    fn duplicate_active_name_rejected_but_revoked_name_reusable() {
        let (mut f, pt1) = file_with("ci", vec![Scope::Read]);
        let pt2 = KeysFile::generate_plaintext();
        assert!(f.add("ci", vec![Scope::Write], "t".into(), &pt2).is_err());
        f.revoke("ci", "2026-11-30T00:00:00Z".into()).unwrap();
        let pt3 = KeysFile::generate_plaintext();
        assert!(
            f.add(
                "ci",
                vec![Scope::Write],
                "2026-11-30T01:00:00Z".into(),
                &pt3
            )
            .is_ok()
        );
        let _ = &pt1;
    }

    #[test]
    fn json_round_trip_and_strict_fields() {
        let (f, pt) = file_with("ci", vec![Scope::Read, Scope::Write]);
        let json = f.to_json();
        let back = KeysFile::from_json(&json).unwrap();
        assert_eq!(f, back);
        assert!(back.find_active(&pt).is_some());
        let tampered = json.replace("\"version\": 1", "\"version\": 99, \"extra\": 1");
        assert!(
            KeysFile::from_json(&tampered).is_err(),
            "unknown fields must be rejected"
        );
    }

    #[test]
    fn scope_vocabulary_is_strict() {
        assert_eq!(parse_scope("READ").unwrap(), Scope::Read);
        assert_eq!(parse_scope(" write ").unwrap(), Scope::Write);
        assert!(parse_scope("admin").is_err());
    }
}
