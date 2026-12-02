# ADR-0005: API keys — peppered SHA-256, constant-time lookup, shown once

- Status: accepted (reconstructed 2026-12-02 — original document lost)
- Date: unknown (original era: G2, ≈ 2026-11-30)
- Deciders: S. Barbieri

## Context

The API authenticates with Bearer keys (RFC 6749 / RFC 6750). Keys are
managed by the CLI and stored in a local JSON file (`0600`); the plaintext
must never be stored. RFC 8725 (OAuth 2.0 Security BCP) shapes the scheme:
a leaked key file must not yield working credentials, comparisons must be
constant-time, and plaintext is shown exactly once.

- **Plaintext in the file** — rejected: any file read is a full credential
  leak.
- **Plain `SHA-256(token)`** — the digest is the only thing protecting the
  API; the file's digests are exactly as secret as the keys themselves.
- **Peppered `SHA-256(pepper ‖ token)`** with a per-file random pepper — the
  digest is keyed to that file: a captured key file alone cannot be replayed
  against the server (a 256-bit token is not recoverable from the digest),
  and rotating the pepper re-keys every record.

## Decision

(As implemented in `src/config/keys.rs` — a pure module; file I/O and the
`0600` mode live in the binary.)

- **Key format:** `planner_` + 128 hex chars — 256 random bits (two v4
  UUIDs). The prefix makes keys identifiable in logs and env files.
- **Storage:** one JSON document with `deny_unknown_fields`:
  `{version: 1, pepper: <32 hex, 16 random bytes>, keys: [{name, sha256,
  scopes, created, revoked?}]}`. `name` is operator-chosen, ≤ 64 chars,
  unique among active keys (a revoked name may be reused); `sha256` is the
  lowercase hex of `sha256(pepper ‖ plaintext)`; `created` / `revoked` are
  RFC 3339 `Z` strings.
- **Lookup:** the presented token is hashed with the file's pepper and
  compared **constant-time** (`constant_time_eq`) against every stored
  digest; revoked keys never authenticate; revocation stamps `revoked` and
  double-revocation fails.
- **Lifecycle:** `planner-server keys generate --name=… --scopes=…` prints
  the plaintext **once**, then discards it. A lost key is recovered by
  re-issuing, never by recovering the file.
- **Scopes:** `read` / `write` (kebab-case on disk; AGENTS.md §16 #5,
  locked); the API layer (G4) enforces them per method.

## Consequences

- Audit logs carry the key **name**, never the token (AGENTS.md §11).
- Pepper rotation invalidates every key (digests are pepper-keyed); the file
  carries a format `version` (1) — a rotated-pepper migration would bump it.
- 256-bit tokens make brute force infeasible even without the pepper; the
  pepper is defense-in-depth for the file's digests, per RFC 8725.

## Provenance (reconstruction)

This ADR was **reconstructed on 2026-12-02**; the original document was lost
with the wiped worktree and no copy survives. The content is re-derived from
AGENTS.md §11 (key-handling paragraph) and §8 (RFC 8725 row), the CHANGELOG
G2 entry, and `src/config/keys.rs`.
