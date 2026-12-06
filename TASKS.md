# Tasks

Implementation checklist for `planner-server`. **This file is the single
source of truth for implementation status**: AGENTS.md states the direction
and rules; README.md describes installation, API, deployment and operation.
Every step below carries a `[ ]` / `[x]` marker; do not restate progress in
the other two documents.

**Working protocol**

- **Checkpoints (⏸)**: after each group is complete the agent **asks the
  maintainer to continue** before starting the next group — it never
  jumps across groups on its own (keeps the work reviewable).
- TDD per AGENTS.md §12: failing test first, then minimal code, same PR.
- Every group ends with: gates green (`fmt --check` · `clippy -D warnings`
  · `test` · `cargo doc`), `CHANGELOG.md` `## Pre-release` updated with a
  versioned dated section (AGENTS.md §14), and this file updated.
- Open decisions (AGENTS.md §16) are consulted **at the group that needs
  them**, at the preceding ⏸ checkpoint.

## Finish plan (v1)

Decisions locked 2026-12-06 at step 0 (docs-only, done):

- License: **AGPL-3.0-or-later** (ADR-0008); no MIT fallback.
- **No PostgreSQL backend in v1** — `PgStore` stays a stub (AGENTS.md §16#22).
- Standards profile: JSON:API 1.1 + current wire practice (ADR-0011);
  RFC 6902/7386 are reference-only, `Sunset`/`Deprecation` only on
  deprecation, error `status` stays a JSON number (ADR-0010) and `instance`
  is added.
- Rate limit 50 rps / burst 100; `tracing` → structured stdout; e2e included;
  GitHub Actions CI; coverage 90 / 80 / 70 / 80; §14 changelog ceremony.
- Status set + transition graph confirmed (§16#3, ADR-0003).

- [x] Step 0 (docs-only): ADR-0010 + ADR-0011 and updates to AGENTS.md
      (direction / decision register), README.md (standards + error example),
      TASKS.md (this plan), CHANGELOG.md. No behavior changed.

### Step 1 — G4.5: wire conformance + real OpenAPI

- [x] RED tests for `application/vnd.api+json` on task payloads and request
      `Content-Type`; numeric `status` + `instance` in error bodies; unknown
      `data.*` fields → `400`; patch body `id` must match the path id.
- [x] GREEN: added `deny_unknown_fields` to `CreateData` / `PatchData` in
      `src/api/handlers/tasks.rs`; `PatchData.id` is checked against the path
      (`400` on mismatch); the vendor media type is required on task requests
      (`415` otherwise) and returned on task responses; `instance` is stamped
      from the original request URI by `jsonapi::error_instance`.
- [x] Annotated handlers with utoipa `#[utoipa::path]` + `ToSchema`;
      regenerated `openapi/planner.openapi.yaml` (real paths, task/error
      schemas, `bearer_auth` scheme) and pinned it with a unit test.
- ⏸ checkpoint before G5a.

**`deny_unknown_fields` solution:** `CreateRequest` / `PatchRequest` and the
`TaskDraft` / `TaskPatch` attribute structs already deny unknown fields; only
the middle `data` structs (`CreateData`, `PatchData`) are open. Adding the
attribute there closes the gap. No `flatten` is used — serde cannot combine
`deny_unknown_fields` with `flatten`. The ignored `PatchData.id` becomes a
checked field rather than `_id`.

### Step 2 — G5a: composition root

- [x] Removed `TaskApiState::new()` / `Default` and the `router()` convenience:
      the library default hid an `expect` (AGENTS.md §5) and a shared temp
      path.
- [x] `TaskApiState::with_backend(keys, limiter, store)` is the only
      constructor. `main` builds the store from `cfg.dsn` (relative DuckDB
      paths resolve against the data dir), loads `cfg.keys_file`, and creates
      the limiter from `cfg.rate_limit`.
- [x] Unit / router tests build their own tempdir store; integration tests
      use `tests/api.rs::test_router`.
- [x] `readiness` calls `store.ping()` (`503` when it fails); `main` serves
      plaintext on the configured loopback address via `axum::serve`. With
      TLS configured it fails fast until G5b. Smoke-tested with `cargo run`
      (`/healthz`, `/readyz`, authenticated `/api/v1/tasks` → 200).
- ⏸ checkpoint before G5b.

### Step 3 — G5b: transport + lifecycle

- [x] Added rustls (ring-only, no TLS 1.2 feature → TLS 1.3 only),
      tokio-rustls, rustls-pemfile, tower-http (`set-header`) and
      tracing/tracing-subscriber with §13 justifications in CHANGELOG
      `[0.0.13]`; extended tokio with `signal` and `time`; `Cargo.lock`
      updated.
- [x] TLS 1.3 termination from `TlsConfig::Certs` via a `Listener` wrapper;
      `direct` exposure adds HSTS via tower-http; production exposure rules
      remain validated in `config/env.rs`.
- [x] Graceful shutdown on SIGTERM / SIGINT. Smoke-tested with a self-signed
      cert: HTTPS `/healthz`/`tasks` → 200, HSTS present, SIGTERM exits cleanly.
- ⏸ checkpoint before G5c.

### Step 4 — G5c: audit + secret redaction

- [x] Auth places the key **name** in response extensions; the audit
      middleware appends `docs/audit.md` lines (key name, status transition,
      outcome) for task requests, including `401`/`403`/`429`. No key values,
      pepper, digests or description text are written; a failed append turns
      the response into `500` (no silent loss).
- [x] A `RedactingWriter` for `tracing` strips `planner_…` tokens, `pepper=` /
      `sha256=` values and Postgres credentials from every log line.
- ⏸ checkpoint before G5d.

### Step 5 — G5d: e2e

- [x] `tests/e2e.rs` spawns the built binary on real loopback ports (plaintext
      + TLS with HSTS), exercises create → GET → PATCH → DELETE with ETag,
      401 / 403 / 429 (`Retry-After`), and audit-line presence/no leaks.
- [x] Dev-only tokio features `io-util` / `net` justified in CHANGELOG
      `[0.0.15]` for the raw-socket HTTPS e2e client.
- ⏸ final scope check before G6.

### Step 6 — G6: release readiness

- [x] GitHub Actions (`.github/workflows/ci.yml`): fmt, clippy, tests,
      `cargo doc`, OpenAPI drift, `cargo audit` + `cargo deny`; `deny.toml`
      defines the policy; `script/coverage-check.sh` enforces 90 / 80 / 70 /
      80 per module (ADR-0015); backup/restore runbook in the README.
      Supply-chain binaries run in CI (local `cargo install` of cargo-audit
      failed under the pinned toolchain, so local values come from the CI job).
- [x] Docs pass warning-free; §14 ceremony applied: `## Pre-release` renamed to
      `## [0.1.0] - 2026-12-06`, a fresh empty `## Pre-release` added,
      `Cargo.toml` bumped to `0.1.0`, OpenAPI regenerated; tag `v0.1.0`.

Rough estimate for steps 1–6: **~8–11 PRs / 6–10 focused days**, excluding a
real PostgreSQL backend. Docker, OTLP and other storage backends stay in
AGENTS.md §16, not in this v1 plan.

## G1 — Foundation: package layout + domain core

⏸ checkpoint after this group (asks: lock the §7 status graph? #2/#5/#7
defaults?)

- [x] `ARCHITECTURE.md` with light mermaid diagrams (overview, deps,
      request flow, storage)
- [x] `TASKS.md` (this file) with the checkpoint protocol
- [x] `Cargo.toml`: single package, lib + bin, edition 2024, crate
      metadata, dependencies (`thiserror`, `serde` + `serde_json`, `uuid`
      v7, `chrono`)
- [x] `rust-toolchain.toml`: channel per AGENTS.md §4 (1.99.x)
- [x] `src/lib.rs` (crate docs + `pub mod` tree) + `src/main.rs` (uses the
      library; version banner; no logic)
- [x] domain `id.rs` — `TaskId` UUIDv7 newtype (RFC 9562) + tests
- [x] domain `time.rs` — RFC 3339 / UTC helpers + round-trip tests
- [x] domain `status.rs` — `TaskStatus` + `Substate` + transition graph
      (AGENTS.md §7) + transition tests
- [x] domain `validate.rs` — length / format rules + tests
- [x] domain `task.rs` — `Task`, `TaskDraft`, `TaskPatch` + tests
- [x] domain `error.rs` — `DomainError` (thiserror) + tests
- [x] gates green; CHANGELOG versioned dated entry (`[0.0.2]`)

**G1 done (2026-11-29).** 40 unit tests; fmt / clippy / tests / docs all
green. Decisions recorded: AGENTS.md §16 #15–18 (`TaskId` wire form,
lossless RFC 3339 fractions, creation-state rule, duration validator).
ADRs 0001 (scaffold: single package + module tree), 0003 (status
vocabulary) and 0004 (UUIDv7 TaskId) **reconstructed** 2026-12-02 — their
original documents were lost with the wiped worktree (see their
provenance sections).

## G2 — Config & key management

Needs decision: **#5** key scopes (proposed: `read` / `write`)

- [x] `config/server.rs` — `PlannerConfig` (addr, TLS, data dir, backend,
      rate limit) from env
- [x] `config/keys.rs` — generate / hash (SHA-256 + pepper) /
      constant-time lookup / revoke; `0600` JSON file
- [x] `config/env.rs` — env parsing + validation; production refuses
      plaintext
- [x] `main.rs` CLI: `keys generate --name=…` (prints plaintext once)
- [x] unit tests; gates green; CHANGELOG
- [x] `docs/audit.md` — audit-log line format (implemented in G5c / finish plan step 4)
- ⏸ checkpoint (asks: #7 parquet write strategy? #3 graph final — both
  gate G3)

**G2 done (2026-11-30).** 61 unit tests. §16#5 locked (`read` / `write`).
Production rule: plaintext only on loopback. Deployment surface:
`PLANNER_DSN` + `PLANNER_EXPOSURE`; README §Deployment documents the
reverse-proxy and direct shapes. ADR 0005 (API-key storage: peppered
SHA-256, constant-time lookup, shown once) **reconstructed** 2026-12-02 —
original lost with the wiped worktree (see its provenance section).

## G3 — Storage

Decision **#7** locked via [ADR-0007](docs/adr/0007-atomic-whole-file-rewrite.md)
(atomic whole-file rewrite; dataset lives in memory, `COPY` to tmp + rename,
no merge files). Decision **#3** (status graph) was consumed as proposed —
the graph is the domain's (G1); the database stores plain strings.

- [x] `store/backend.rs` — `TaskStore` async trait + `TaskQuery` /
      `TaskPage`
- [x] `store/schema.rs` — single column layout (feeds parquet + SQL)
- [x] `store/mapping.rs` — `Task` ⇄ row (14 columns, byte-level round-trip)
- [x] `store/duckdb.rs` — `DuckDbStore` (default backend)
- [x] `store/postgres.rs` — stub behind `--features postgres`
- [x] `store/error.rs` — `StoreError` (incl. `VersionConflict`)
- [x] `tests/backend_contract.rs` — the contract suite (28 tests: CRUD,
      version conflicts, filter/paginate, round-trip) against DuckDB
- [x] gates green; CHANGELOG
- [x] ADRs: 0006 (shared schema), 0007 (write strategy); restored the
      missing 0002 (canonical timestamps)
- ⏸ checkpoint (asks: #2 axum? #8 rate limit? — gate G4; #6 utoipa closed
  by ADR-0009)

**G3 done (2026-12-31).** 110 tests (76 lib + 7 integration + 28 contract;
+2 with the `postgres` feature); all gates green in both feature
configurations.

## G4 — API layer

Decisions locked: **#2** axum, **#8** 50 rps / burst 100, **#5** scopes and
**#6** OpenAPI (utoipa 5 / 3.1 —
[ADR-0009](docs/adr/0009-openapi-3-1-via-utoipa-5.md)); see finish plan steps
1–5 for the API implementation.

- [x] ADR-0009 (OpenAPI 3.1 via utoipa 5) + AGENTS/README/CHANGELOG updates
      — docs-only checkpoint, committed before any G4 code
- [x] `tests/api.rs` — wire-level integration (media types, status codes,
      error shapes)
- [x] `api/router.rs` — `/healthz`, `/readyz`, `/api/v1/*`
- [x] `api/auth.rs` — Bearer extraction → key lookup → scopes
- [x] `api/rate_limit.rs` — per-key token bucket → `429` + `Retry-After`
- [x] `api/jsonapi.rs` — resource envelope, `page[]`, error objects
- [x] `api/error.rs` — `ApiError` → JSON:API + RFC 9457 mapping
- [x] `api/handlers/{tasks,health}.rs` — CRUD + ETag/`If-Match`
- [x] `api/openapi.rs` + `openapi/planner.openapi.yaml` (drift check)
- [x] gates green; CHANGELOG
- [x] store wiring: task CRUD handlers dispatch through
      `TaskApiState.store` (list / create / get / patch / delete); the
      `list_task` scaffold returning an empty page was the first RED step
- [x] ETag / `If-Match` end-to-end: single-task `GET` carries `ETag`; `PATCH` /
      `DELETE` require `If-Match` (absent → `400`, mismatch → `412`) and map
      `StoreError::VersionConflict` → `412`
- [x] `409` on an illegal status transition (domain `DomainError` → API `409`)
- [x] OpenAPI document: `paths` / `schemas` populated beyond the scaffold; the drift check compares a real contract (finish plan step 1)
- [x] scope enforcement: `read` keys rejected on mutations with `403`; `write` keys retain read (ADR-0005)
- ⏸ checkpoint (asks: #8 / #12 defaults? — gate G5)

**G4 core done (2026-12-06).** 138 tests (91 lib + 7 bin + 11 api + 29
contract); all gates green. The OpenAPI paths / schemas follow-up is step 1 of
the [finish plan](#finish-plan-v1); the detailed G5/G6 steps are there too.

## G5 — Server hardening

Decisions locked (2026-12-06): **#8** 50 rps / burst 100, **#12** tracing →
stdout, **#13** e2e included — see the finish plan for the ordered steps.

- [x] `main.rs`: TLS 1.3 termination, graceful shutdown, composition root
      (finish plan steps 2–3)
- [x] audit log: `audit.jsonl` appender (no secrets, no description text)
      (step 4)
- [x] secret redaction layer for `tracing` (step 4)
- [x] `tests/e2e.rs` — built binary on a real port (step 5)
- [x] gates green; CHANGELOG versioned dated entries `[0.0.12]`–`[0.0.15]`
- ⏸ checkpoint (final scope check before G6)

## G6 — Release readiness

Decisions locked (2026-12-06): **#1** AGPL (ADR-0008), **#9** coverage
90/80/70/80, **#10** GitHub Actions, **#11** Docker deferred, **#14** §14
ceremony at `0.1.0` — see the finish plan.

- [x] `LICENSE` + Cargo metadata — AGPL-3.0-or-later (ADR-0008)
- [x] CI pipeline (all gates + OpenAPI drift + audit) — see finish plan step 6
- [x] coverage targets enforced (`cargo llvm-cov` + script/coverage-check.sh)
- [x] `cargo audit` + `cargo deny` configured in CI (`deny.toml`); local
      install of cargo-audit failed under the pinned toolchain
- [x] docs pass: `cargo doc` warning-free, examples compile
- [x] release `0.1.0` (renamed to `## [0.1.0] - 2026-12-06`, bumped, tagged —
      §14 ceremony)
- [x] ADRs filed for every locked decision: 0013 axum, 0014 rate limits,
      0015 coverage, 0016 observability, 0017 e2e, 0018 release engineering,
      0019 v1 backend scope, 0020 chrono advisory handling; AGENTS.md §16 +
      this table now link them all.

## Decisions (mirrors AGENTS.md §16 — locked unless noted)

| # | Decision | Default | Needed by / status |
|---|---|---|---|
| 3 | Status set + transition graph | §7 table | G3 — locked (ADR-0003) |
| 5 | API-key scopes | `read` / `write` | G2 — locked (ADR-0005) |
| 2 | HTTP framework | axum | G4 — locked (ADR-0013) |
| 6 | OpenAPI utoipa vs manual; 3.1 vs 3.2 | utoipa 5 / 3.1 | G4 — locked (ADR-0009) |
| 7 | Parquet write / compaction | atomic whole-file rewrite | G3 — locked (ADR-0007) |
| 8 | Rate limit | token bucket 50 rps / burst 100 | G4 — locked (ADR-0014) |
| 12 | Observability | tracing → stdout | G5 — locked (ADR-0016) |
| 13 | E2E test layer | include | G5 — locked (ADR-0017) |
| 1 | License | AGPL-3.0-or-later | G3 — locked (ADR-0008) |
| 9 | Coverage thresholds | 90 / 80 / 70 / 80 | G6 — locked (ADR-0015) |
| 10 | CI provider | GitHub Actions | G6 — locked (ADR-0018) |
| 11 | Docker image | — | deferred — not in v1 |
| 14 | Changelog ceremony | §14 process | G6 — locked (ADR-0018) |
| 20 | Error `status` member | JSON number | ADR-0010 — locked |
| 21 | Standards profile | JSON:API 1.1 + current practice | ADR-0011 — locked |
| 22 | PostgreSQL backend in v1 | out of scope (stub stays) | ADR-0019 — out of scope |
| 23 | Changelog layout | versioned dated sections under `## Pre-release` | ADR-0012 — locked |
| 24 | chrono unmaintained notice | keep chrono for v1; documented ignore | ADR-0020 — locked |
