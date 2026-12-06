# Changelog

All notable changes to this project are documented in this file, following
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) (v1.1.0). Version
numbers follow [Semantic Versioning](https://semver.org/) (2.0.0) and MUST
match `version` in `Cargo.toml`. Dates are RFC 3339 (`YYYY-MM-DD`).

Binding maintenance rules: [AGENTS.md §14](AGENTS.md#14-changelog).
No dated sections yet — the first release creates the first dated entry.

## [Unreleased]

### Added

- G4: HTTP API layer — the `api` module with the axum [`Router`](axum::Router):
  unauthenticated liveness (`/healthz`) and readiness (`/readyz`) probes, and
  the `/api/v1/*` task / OpenAPI routes sitting behind Bearer authentication
  (constant-time key lookup, `401` with a JSON:API error envelope) and
  per-key token-bucket rate limiting (`429` + `Retry-After`). The typed
  `ApiError` maps every error kind to a JSON:API + RFC 9457 error object.
  Real task CRUD handlers landed with the G4 follow-ups (store wiring,
  ETag / `If-Match`, `409` mapping, per-method scope enforcement) — task
  routes no longer return `501`.

- G4: `planner-server openapi` — the OpenAPI 3.1 contract regeneration
  subcommand (utoipa 5 with the `yaml` feature) writes the generated document
  to `openapi/planner.openapi.yaml`; `GET /api/v1/openapi.json` serves the
  same compiled document. The document's `paths` / `schemas` are still the
  scaffold — the OpenAPI follow-up (a real task CRUD contract) is tracked in
  [TASKS.md](TASKS.md).

- G4: per-method API-key scope enforcement — a `read` key is rejected on
  `POST` / `PUT` / `PATCH` / `DELETE` with `403` (plus the Bearer challenge);
  a `write` key implicitly retains read. Unauthenticated task-route responses
  carry the `WWW-Authenticate` header (RFC 6750).

- License: AGPL-3.0-or-later — the canonical text in `LICENSE` (ADR-0008,
  closing AGENTS.md §16#1) and a `CONTRIBUTING.md` guide (setup, TDD
  process, PR checklist, review process, license terms).
- G3: storage layer — the async `TaskStore` trait (`create` / `get` /
  `list` / `update` / `delete` / `ping`) with optimistic-concurrency
  versioning, the default DuckDB backend over
  `$PLANNER_DATA_DIR/tasks.parquet` (atomic whole-file rewrite,
  [ADR-0007](docs/adr/0007-atomic-whole-file-rewrite.md)), the shared
  single-source column schema ([ADR-0006](docs/adr/0006-parquet-file-storage.md)),
  the `postgres` cargo feature (stub until G6), and the backend contract
  suite (`tests/backend_contract.rs`, 28 tests) that pins every backend.

- G2: configuration and API-key management — typed `PlannerConfig` from
  `PLANNER_*` environment variables, peppered SHA-256 key storage (RFC
  8725) with constant-time lookup and revocation, the
  `planner-server keys generate|list|revoke` CLI (0600 file, plaintext
  printed once), and the audit-log line format spec (`docs/audit.md`).
- Deployment surface: `PLANNER_DSN` (the DSN scheme selects the storage
  backend; in-memory stores refused, Postgres credentials redacted from
  errors, missing `postgres` feature fails fast) and
  `PLANNER_EXPOSURE=proxy|direct`; production refuses a non-loopback
  plaintext listener. The README documents both shapes (reverse proxy
  with Caddy/nginx examples vs. direct TLS).
- G1: the pure domain core — task model with UUIDv7 IDs (RFC 9562),
  iCalendar-derived status/substate vocabularies (RFC 5545 / RFC 10051)
  and the transition graph, field validation (lengths, RFC 3339,
  ISO 8601 durations, priority 1..=9), versioned patches, and safe
  `thiserror` domain errors — 40 unit tests, all gates green.
- Initial scaffold: `planner-server` Cargo package (Rust 1.99,
  `edition = "2024"`) with a hello-world binary.
- Project documentation: `README.md` (installation, usage, standards,
  security) and `AGENTS.md` (binding rules: module-tree architecture,
  standards baseline, TDD policy, open decisions).
- Standards baseline: JSON:API 1.1, OpenAPI 3.1, iCalendar `VTODO` task
  status (RFC 5545 as extended by RFC 10051), UUIDv7 (RFC 9562), problem
  details (RFC 9457), TLS 1.3 (RFC 8446), Bearer API keys
  (RFC 6749/6750/8725).
- Architecture decision: single Cargo package with a module tree
  (`domain` / `store` / `api` / `config`); DuckDB + Parquet default
  storage, swappable to PostgreSQL by configuration.
- This changelog, maintained per Keep a Changelog.

### Changed

- OpenAPI standard: 3.2 → **3.1** (v3.1.0), generated with **utoipa 5** —
  [ADR-0009](docs/adr/0009-openapi-3-1-via-utoipa-5.md); AGENTS.md §8/§16
  and the README standards updated to match.
