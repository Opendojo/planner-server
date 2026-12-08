# Changelog

All notable changes to this project are documented here. Sections follow
`### [x.y.z] YYYY-MM-DD (HH:MM if needed) - one line synthetic title`,
newest first, with dates taken from git history. Versions follow
[Semantic Versioning](https://semver.org/) (2.0.0). Every user-visible change
is released in the same PR with a plain SemVer version: beta releases use
`X.Y.Z` (no pre-release suffixes). The version in `Cargo.toml`, this file, and
the `vX.Y.Z` git tag always match.

Binding rules: [AGENTS.md §14](AGENTS.md#14-changelog) and
[ADR-0012](docs/adr/0012-changelog-dated-sections.md).

## Release [0.4.0] - 2026-12-09

### [0.4.0] 2026-12-09 - Add offline text search to task lists

- Added `filter[field][contains]=term`: a case-insensitive substring match on
  `title`, `description`, `assignee`, `reason` and `estimated_duration`.
- Added `q=term1 term2`: offline multi-term search across the free-form text
  fields with a relevance score used for ordering (`sort=score`, ADR-0022).
- Both forms are plain parameterized SQL — no DuckDB extension, index,
  migration or network access — and combine with the ADR-0021 filters.
- Extended unit, backend-contract and wire-level tests; regenerated the
  OpenAPI contract.

## Release [0.3.0] - 2026-12-08

### [0.3.0] 2026-12-08 - Add generic filtering and sorting to task lists

- Added a closed JSON:API query grammar: `filter[field]=value`,
  `filter[field][in]=a,b`, half-open `[gte]`/`[lt]` ranges on timestamps,
  `priority` and `version`, and `[none]` for nullable fields (ADR-0021).
- Callers can now frame tasks by an explicit UTC window (RFC 3339 `Z`) and find
  tasks with no due date; `status` and `assignee` remain supported aliases.
- `sort` now accepts up to three whitelisted fields with an `id` tie-break and
  `NULLS LAST`; the default ordering is unchanged. Legacy `created_at` tokens
  still work, so this is not a breaking change.
- Extended unit, backend-contract and wire-level tests for every operator,
  boundary and null case; regenerated the OpenAPI contract.
- Bumped `serde_json` to 1.0.157 to clear RUSTSEC-2026-0649/0650/0659
  (malformed-input handling); no code changes were needed.

## Release [0.2.1] - 2026-12-06

### [0.2.1] 2026-12-06 - Upgrade the pinned toolchain to Rust 1.100.1

- Bumped the pinned Rust toolchain to 1.100.1 in `rust-toolchain.toml`,
  `Cargo.toml` (`rust-version`), both CI workflows, the Docker builder image
  and the contributor/operator docs; the local Cargo gates (fmt, clippy,
  tests, docs, OpenAPI regeneration) pass on 1.100.1.
- Updated `http` to 1.6.0: 1.5.0 has conflicting `Debug` implementations and
  fails to build after a clean rebuild on both 1.99 and 1.100.1.
- Dropped the redundant `package.homepage` manifest field flagged by Cargo
  1.100; `repository` already carries the same URL.
- Fixed the container build for Cargo 1.100's new build-script directory
  layout: the DuckDB shared library is resolved by name and copied to a
  stable path, restoring the Docker smoke test.
- Updated GitHub Actions in both workflows to Node 24 runtimes, clearing the
  Node 20 deprecation warning on CI and Docker runs.

## Release [0.2.0] - 2026-12-06

### [0.2.0] 2026-12-06 - Publish a container image for easy hosting

- Added a multi-stage `Dockerfile`: pinned Rust 1.99 builder, slim runtime with
  the DuckDB shared library and CA certificates, non-root user, env-driven
  configuration, `/var/lib/planner` volume and a `HEALTHCHECK` on `/readyz`.
- A dedicated `.github/workflows/docker.yml` builds the image, runs
  `script/docker-smoke.sh` against it, and publishes
  `ghcr.io/opendojo/planner-server` on `main` pushes and `v*` tags;
  `.dockerignore` keeps build contexts small.
- README documents pulling, key generation inside the image, proxy/direct
  runs, healthchecks and local builds, including Podman rootless volume flags
  and `--format docker` to retain the healthcheck.
- Image defaults to `PLANNER_ENV=dev` with a publishable plaintext port;
  production is opted into via a loopback proxy hop or direct TLS.
- The image is built with Docker media types (`provenance: false`) so the
  healthcheck survives in images pulled by Podman; the smoke script also runs
  locally with `podman`.
- Added `deploy/compose.yaml` and `deploy/Caddyfile`: one-command HTTPS demo
  with Caddy terminating TLS, a shared network namespace for the loopback-only
  planner listener, env-file configuration and healthchecks. A one-shot `keys`
  service issues the first API key before the server starts; README documents
  the compose workflow, key retrieval and Podman Compose usage.
- Added a verified five-minute quickstart: binary and Docker paths, key
  creation, create/list/patch/delete with `If-Match`, and a backup reminder.

## Release [0.1.2] - 2026-12-06

### [0.1.2] 2026-12-06 - Document API key issuance and rotation

- README now explains how operators issue API keys, the `read` / `write`
  scopes, how clients present them, how to list/revoke/rotate them, and why
  key values must never be stored in code, browser bundles or logs.

## Release [0.1.1] - 2026-12-06

### [0.1.1] 2026-12-06 - Harden dependency policy and CI, clean up docs

- Removed `rustls-pemfile` (RUSTSEC-2025-0134, unmaintained). PEM material is
  now decoded with `rustls-pki-types::pem::PemObject`, already a transitive
  dependency; no TLS behavior changed and the e2e TLS test still passes.
- Documented the informational RUSTSEC-2026-0543 (`chrono` unmaintained, no
  patched version) and added a time-bounded ignore in `deny.toml` and the CI
  audit step. ADR-0020 records the rationale and the review trigger; real
  vulnerabilities still fail the gate.
- Extended the changelog version scheme to SemVer prereleases of the next
  version after a release (ADR-0012), so this section is
  `0.1.1-prerelease.1` rather than a lower `0.1.0-*` version.
- Allowed `CDLA-Permissive-2.0` in `deny.toml` — the permissive license of
  `webpki-roots` 1.0.12, pulled in transitively by rustls.
- Fixed the coverage gate: export via `cargo llvm-cov report --lcov` after the
  `--no-report` run; the previously used `export` subcommand does not exist.
- Added `script/ci-local.sh` as a one-command local mirror of the CI gates,
  with `--cargo-only` for machines without the separately installed
  audit/deny/coverage CLI tools.
- CI now publishes rustdoc to GitHub Pages from green `main` pushes and
  uploads `target/coverage.lcov` to Codecov (repository secret
  `CODECOV_TOKEN`). README shows docs and coverage badges; repository URLs
  now point at `Opendojo/planner-server`.
- Codecov upload now passes an explicit `slug` and verbose diagnostics; the
  repository must be activated in Codecov for the badge to populate.
- Documentation cleaned up: README is now an operator guide (goal, server
  installation, configuration, API, backup, releases); build-process status
  was removed from AGENTS.md/CONTRIBUTING.md and the finished build plan was
  archived under `docs/history/`. Repository URLs use `Opendojo/planner-server`.
- Released as `v0.1.1`: version bumped in `Cargo.toml` and OpenAPI regenerated.

## [0.1.0] - 2026-12-06

### [0.0.16] 2026-12-06 - Add CI gates, coverage policy and the release runbook

- GitHub Actions pipeline runs fmt, clippy, tests, docs, OpenAPI drift,
  `cargo audit`, `cargo deny` and coverage on every push/PR, using the pinned
  1.99 toolchain.
- `deny.toml` defines the dependency policy; `script/coverage-check.sh`
  enforces the per-module targets (domain 90 / store 80 / api 70 / config 80)
  from ADR-0015.
- ADRs 0013–0019 record the decisions that were previously locked without a
  document: axum, rate-limit defaults, coverage thresholds, observability,
  e2e, release engineering and the v1 DuckDB-only backend scope.
- README documents backup and restore for `tasks.parquet`, `audit.jsonl` and
  the separately-backed-up key file.

### [0.0.15] 2026-12-06 - Exercise the built binary end-to-end over HTTP and HTTPS

- Added `tests/e2e.rs`: it spawns the compiled binary on real loopback ports
  (plaintext and TLS), generates keys through the CLI, and drives the API
  with raw HTTP/1.1 sockets and a rustls client.
- Covered create → GET → PATCH → DELETE with `ETag` / `If-Match`, `401` with
  the Bearer challenge, `403` for a read-only key, `429` with `Retry-After`,
  HSTS on the TLS/direct listener, and audit-line presence with no key or
  description leakage.
- Dev-dependency justification (AGENTS.md §13): `tokio` gains `io-util` and
  `net` features so the test can own raw TCP sockets and the async rustls
  stream; no new HTTP client crate was introduced.
- Package version: `0.0.15`; OpenAPI `info.version` follows automatically.

### [0.0.14] 2026-12-06 - Append an audit trail and redact log secrets

- `api::audit` appends one `docs/audit.md` JSON line per task request —
  timestamp, key **name**, method, path, task id, status transition and
  outcome — including authentication and rate-limit failures. Key values,
  pepper, digests and task free text never enter the file. A failed append
  fails the request with `500` instead of dropping the record.
- Auth publishes the authenticated key name in response extensions; task
  handlers publish status `from`/`to`, and the middleware chain was reordered
  (`error_instance → audit → auth → rate_limit`) so identity and failures are
  visible to the audit layer and anonymous calls no longer consume tokens.
- `api::redaction` provides a `tracing` writer that strips `planner_…` tokens,
  `pepper=` / `sha256=` values and Postgres credentials from every log line.
- `docs/audit.md` is now the format reference rather than a design note.
- Package version: `0.0.14`; OpenAPI `info.version` follows automatically.

### [0.0.13] 2026-12-06 - Terminate TLS 1.3, add HSTS and shut down gracefully

- `main` now terminates TLS from `PLANNER_TLS_CERT` / `PLANNER_TLS_KEY` via a
  rustls-backed axum `Listener`. The `tls12` rustls feature is disabled, so
  the negotiated version is TLS 1.3 only (RFC 8446); failed handshakes are
  logged and skipped. Plaintext remains available for dev/test and for a
  loopback proxy hop.
- `PLANNER_EXPOSURE=direct` adds `Strict-Transport-Security: max-age=63072000`
  to every response; `proxy` leaves HSTS to the edge. SIGTERM and SIGINT
  trigger graceful shutdown through `axum::serve::with_graceful_shutdown`.
- Structured stdout logging is initialized from `RUST_LOG` via
  `tracing-subscriber` (G5c adds secret redaction). The startup banner no
  longer prints the DSN, which may contain credentials.
- Dependency justification (AGENTS.md §13): **rustls** is the maintained
  TLS implementation and replaces hand-rolled socket encryption; it is built
  with the `ring` provider and without TLS 1.2, avoiding the larger AWS-LC
  toolchain. **tokio-rustls** adapts it to the tokio listener already in the
  tree; **rustls-pemfile** decodes PEM instead of a hand-rolled base64 parser;
  **tower-http** provides the standard HSTS response layer; **tracing** +
  **tracing-subscriber** replace ad-hoc `eprintln!` diagnostics with filtered
  structured events. No alternative runtime or HTTP server was introduced.
- Package version: `0.0.13`; OpenAPI `info.version` follows automatically.

### [0.0.12] 2026-12-06 - Compose the server from config and serve HTTP on loopback

- `TaskApiState` now has a single explicit constructor; the implicit library
  default (with its `expect` and shared temp path) and the `router()`
  convenience are gone, so tests and runtime inject their own dependencies
  (AGENTS.md §5/§6).
- `main` composes the DuckDB store from `PLANNER_DSN` (relative paths resolve
  under `PLANNER_DATA_DIR`), loads the key file, builds the rate limiter from
  config, and serves the router with `axum::serve`. TLS cert configuration is
  refused until the transport step lands, so a plaintext listener is never
  started with TLS configured.
- `GET /readyz` now calls `TaskStore::ping()` and answers `503` when storage
  is unavailable; the OpenAPI document records that response.
- `tokio` gains `net`, `rt-multi-thread` and `macros` features — the existing
  async runtime already in the tree, extended to own the listener and the
  `#[tokio::main]` entry point rather than adding a second runtime crate.
- Package version: `0.0.12`; OpenAPI `info.version` follows automatically.

### [0.0.11] 2026-12-06 - Apply the JSON:API wire contract and publish a real OpenAPI document

- Task payloads now use `application/vnd.api+json` on both sides of the wire:
  task requests with another `Content-Type` are rejected with `415`, and task
  responses carry the vendor media type.
- Request envelopes reject unknown fields at the `data` level, and a patch
  whose `data.id` disagrees with the path is a `400` (AGENTS.md §9).
- JSON:API errors now include `instance`, stamped from the original request
  URI (including the `/api/v1` prefix) by an outer router layer; `status`
  remains a JSON number (ADR-0010).
- The OpenAPI 3.1 document now contains all task / health / OpenAPI paths,
  task and error schemas, the `bearer_auth` security scheme, and per-operation
  media types. `openapi/planner.openapi.yaml` is regenerated and pinned by a
  unit test; the package version is `0.0.11` (ADR-0009, ADR-0011).

### [0.0.10] 2026-12-06 - Lock the finish plan, standards profile and changelog format

- Locked the v1 finish decisions and documented the remaining plan in
  [AGENTS.md §16](AGENTS.md#16-decision-register) and
  [historical build plan](docs/history/TASKS.md): AGPL-3.0-or-later,
  no PostgreSQL backend in v1, 50 rps / burst 100, tracing → stdout, e2e
  included, GitHub Actions CI, coverage 90/80/70/80, and the §14 release
  ceremony. The status set + graph (ADR-0003) is confirmed.
- Standards profile ([ADR-0011](docs/adr/0011-standards-profile.md)):
  JSON:API 1.1 remains the wire contract; RFC 6902/7386 patch formats and
  RFC 8594 deprecation headers are documented as reference/deferred rather
  than implemented. JSON:API error `status` stays a JSON number
  ([ADR-0010](docs/adr/0010-numeric-error-status.md)) with `instance` added;
  README/AGENTS.md examples and the standards tables now say so.
- Changelog format: replaced the `## [Unreleased]` / `### Added` / `### Changed`
  layout with `## Pre-release` and versioned, dated sections headed
  `### [x.y.z] YYYY-MM-DD (HH:MM if needed) - one line synthetic title`
  ([ADR-0012](docs/adr/0012-changelog-dated-sections.md)); dates are taken
  from git history and pre-release sections use `0.0.x` versions.
- Package version: `Cargo.toml` is now `0.0.10`, matching the newest
  pre-release changelog section; the generated OpenAPI `info.version` derives
  from `CARGO_PKG_VERSION` so the two cannot drift.

### [0.0.9] 2026-12-06 11:46 - Wire task CRUD through the store (ETag/If-Match, 409, scopes)

- G4: HTTP API layer — the `api` module with the axum [`Router`](axum::Router):
  unauthenticated liveness (`/healthz`) and readiness (`/readyz`) probes, and
  the `/api/v1/*` task / OpenAPI routes sitting behind Bearer authentication
  (constant-time key lookup, `401` with a JSON:API error envelope) and
  per-key token-bucket rate limiting (`429` + `Retry-After`). The typed
  `ApiError` maps every error kind to a JSON:API + RFC 9457 error object.
  Real task CRUD handlers landed with the G4 follow-ups (store wiring,
  ETag / `If-Match`, `409` mapping, per-method scope enforcement) — task
  routes no longer return `501`.
- G4: per-method API-key scope enforcement — a `read` key is rejected on
  `POST` / `PUT` / `PATCH` / `DELETE` with `403` (plus the Bearer challenge);
  a `write` key implicitly retains read. Unauthenticated task-route responses
  carry the `WWW-Authenticate` header (RFC 6750).

### [0.0.8] 2026-12-04 19:14 - Regenerate the OpenAPI contract and green the API layer

- G4: `planner-server openapi` — the OpenAPI 3.1 contract regeneration
  subcommand (utoipa 5 with the `yaml` feature) writes the generated document
  to `openapi/planner.openapi.yaml`; `GET /api/v1/openapi.json` serves the
  same compiled document. The document's `paths` / `schemas` are still the
  scaffold — the OpenAPI follow-up (a real task CRUD contract) is tracked in
  [historical build plan](docs/history/TASKS.md).

### [0.0.7] 2026-12-02 09:39 - Adopt OpenAPI 3.1 generated with utoipa 5

- OpenAPI standard: 3.2 → **3.1** (v3.1.0), generated with **utoipa 5** —
  [ADR-0009](docs/adr/0009-openapi-3-1-via-utoipa-5.md); AGENTS.md §8/§16
  and the README standards updated to match.

### [0.0.6] 2026-12-01 13:57 - License the project AGPL-3.0-or-later

- License: AGPL-3.0-or-later — the canonical text in `LICENSE` (ADR-0008,
  closing AGENTS.md §16#1) and a `CONTRIBUTING.md` guide (setup, TDD
  process, PR checklist, review process, license terms).

### [0.0.5] 2026-12-01 11:30 - Add the storage layer with DuckDB and Parquet

- G3: storage layer — the async `TaskStore` trait (`create` / `get` /
  `list` / `update` / `delete` / `ping`) with optimistic-concurrency
  versioning, the default DuckDB backend over
  `$PLANNER_DATA_DIR/tasks.parquet` (atomic whole-file rewrite,
  [ADR-0007](docs/adr/0007-atomic-whole-file-rewrite.md)), the shared
  single-source column schema ([ADR-0006](docs/adr/0006-parquet-file-storage.md)),
  the `postgres` cargo feature (stub), and the backend contract suite
  (`tests/backend_contract.rs`, 28 tests) that pins every backend.

### [0.0.4] 2026-11-30 20:55 - Add the DSN and exposure deployment surface

- Deployment surface: `PLANNER_DSN` (the DSN scheme selects the storage
  backend; in-memory stores refused, Postgres credentials redacted from
  errors, missing `postgres` feature fails fast) and
  `PLANNER_EXPOSURE=proxy|direct`; production refuses a non-loopback
  plaintext listener. The README documents both shapes (reverse proxy
  with Caddy/nginx examples vs. direct TLS).

### [0.0.3] 2026-11-30 12:05 - Add configuration and API-key management

- G2: configuration and API-key management — typed `PlannerConfig` from
  `PLANNER_*` environment variables, peppered SHA-256 key storage (RFC
  8725) with constant-time lookup and revocation, the
  `planner-server keys generate|list|revoke` CLI (0600 file, plaintext
  printed once), and the audit-log line format spec (`docs/audit.md`).

### [0.0.2] 2026-11-30 01:44 - Implement the pure domain core

- G1: the pure domain core — task model with UUIDv7 IDs (RFC 9562),
  iCalendar-derived status/substate vocabularies (RFC 5545 / RFC 10051)
  and the transition graph, field validation (lengths, RFC 3339,
  ISO 8601 durations, priority 1..=9), versioned patches, and safe
  `thiserror` domain errors — 40 unit tests, all gates green.

### [0.0.1] 2026-11-29 20:30 - Create the package scaffold, docs and standards baseline

- Initial scaffold: `planner-server` Cargo package (Rust 1.99,
  `edition = "2024"`) with a hello-world binary.
- Project documentation: `README.md` (installation, usage, standards,
  security) and `AGENTS.md` (binding rules: module-tree architecture,
  standards baseline, TDD policy, decision register).
- Standards baseline: JSON:API 1.1, OpenAPI 3.1, iCalendar `VTODO` task
  status (RFC 5545 as extended by RFC 10051), UUIDv7 (RFC 9562), problem
  details (RFC 9457), TLS 1.3 (RFC 8446), Bearer API keys
  (RFC 6749/6750/8725).
- Architecture decision: single Cargo package with a module tree
  (`domain` / `store` / `api` / `config`); DuckDB + Parquet default
  storage, swappable to PostgreSQL by configuration.
