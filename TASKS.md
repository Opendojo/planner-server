# Tasks

Implementation checklist for `planner-server`.

**Working protocol**

- **Checkpoints (⏸)**: after each group is complete the agent **asks the
  maintainer to continue** before starting the next group — it never
  jumps across groups on its own (keeps the work reviewable).
- TDD per AGENTS.md §12: failing test first, then minimal code, same PR.
- Every group ends with: gates green (`fmt --check` · `clippy -D warnings`
  · `test` · `cargo doc`), `CHANGELOG.md` `[Unreleased]` updated
  (AGENTS.md §14), and this file updated.
- Open decisions (AGENTS.md §16) are consulted **at the group that needs
  them**, at the preceding ⏸ checkpoint.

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
- [x] gates green; CHANGELOG `[Unreleased]` entry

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
- [x] `docs/audit.md` — audit-log line format (G4 implements it)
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

Needs decisions: **#2** HTTP framework (proposed: axum), **#8** rate-limit
defaults. Closed: #5 scopes (locked in G2) and #6 OpenAPI (utoipa 5 / 3.1 —
[ADR-0009](docs/adr/0009-openapi-3-1-via-utoipa-5.md)).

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
- [ ] OpenAPI document: populate `paths` / `schemas` beyond the scaffold so
      the drift check compares a real contract
- [x] scope enforcement: `read` keys rejected on mutations with `403`;
      `write` keys retain read (ADR-0005)
- ⏸ checkpoint (asks: #8 / #12 defaults? — gate G5)

**G4 core done (2026-12-06).** 138 tests (91 lib + 7 bin + 11 api + 29
contract); all gates green. The OpenAPI paths / schemas follow-up stays open;
G5 starts in the next commit.

## G5 — Server hardening

Needs decisions: **#8** rate limit defaults, **#12** observability,
**#13** e2e layer

- [ ] `main.rs`: TLS 1.3 termination, graceful shutdown, composition root
- [ ] audit log: `audit.jsonl` appender (no secrets, no description text)
- [ ] secret redaction layer for `tracing`
- [ ] `tests/e2e.rs` — built binary on a real port
- [ ] gates green; CHANGELOG
- ⏸ checkpoint (final scope check before G6)

## G6 — Release readiness

Needs decisions: **#1** license, **#9** coverage, **#10** CI, **#11** Docker,
**#14** changelog ceremony

- [ ] `LICENSE` + Cargo metadata
- [ ] CI pipeline (all gates + OpenAPI drift + audit)
- [ ] coverage targets enforced (`cargo llvm-cov`)
- [ ] `cargo audit` + `cargo deny` clean
- [ ] docs pass: `cargo doc` warning-free, examples compile
- [ ] release `0.2.0` (rename Unreleased, bump, tag — §14 ceremony)
- [ ] ADRs filed for every decision locked along the way

## Decisions to lock (mirrors AGENTS.md §16 — which group blocks on them)

| # | Decision | Proposed default | Needed by |
|---|---|---|---|
| 3 | Status set + transition graph | §7 table | G3 |
| 5 | API-key scopes | `read` / `write` | G2 |
| 2 | HTTP framework | axum | G4 |
| 6 | OpenAPI utoipa vs manual; 3.1 vs 3.2 | utoipa 5 / 3.1 | G4 — locked (ADR-0009) |
| 7 | Parquet write / compaction | atomic whole-file rewrite | G3 |
| 8 | Rate limit | token bucket 50 rps / burst 100 | G4 |
| 12 | Observability | tracing → stdout | G5 |
| 13 | E2E test layer | include | G5 |
| 1 | License | MIT | G6 |
| 9 | Coverage thresholds | 90/80/70/80 | G6 |
| 10 | CI provider | GitHub Actions | G6 |
| 11 | Docker image | — | G6 |
| 14 | Changelog ceremony | §14 process | G6 |
