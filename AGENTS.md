# AGENTS.md

Binding instructions for AI coding agents working in this repository
(humans welcome too). Precedence: **the cited standards > this file >
convenience**. The [README](README.md) carries human-oriented context; this
file carries the rules.

## 1. Project

`planner-server` is a Rust HTTP API server that stores **planned tasks**
(title, description, assignee, status, due, priority, …) and serves them to
an **external front-end** through a standards-based API (JSON:API 1.1 +
OpenAPI 3.1). Default storage: one Apache Parquet file through DuckDB,
swappable to PostgreSQL via configuration. There is **no front-end in this
repository**.

This file states the **direction and the rules** only: module layout (§3),
one-way dependencies (§6), binding standards (§8), and decisions (§16).
Release history and the current version live in `CHANGELOG.md` and git tags;
planned work is tracked in GitHub issues. `README.md` is the operator guide.
Do not duplicate status notes here.

## 2. Non-negotiables

1. **Test-driven development.** For every new behavior and every bug fix:
   write the failing test **first**, then the minimal code that passes, then
   refactor. Both land in the same PR.
2. **Standards first.** The standards in §8 are normative. Deviating
   requires an ADR and an update to this file.
3. **Security is a feature.** Every new endpoint MUST be authenticated,
   validated, rate-limited, and audited (§11). Secrets MUST never be logged.
4. **Documentation lives in the code** (Cargo convention): every `pub` item
   gets a rustdoc comment; `lib.rs` has crate-level `//!` docs and every
   module façade has a module doc; `cargo doc` MUST build without warnings.
5. **No `unsafe`** (none is currently justified). **No `panic!` / `unwrap` /
   `expect` in library code** — return `Result`; `expect` is allowed only in
   one-time initialization with a message stating the invariant.
6. **Small files.** One primary type/concern per file; aim for ≤ 200 lines.
   Never produce a 1000-line grab-bag — split it.
7. **Session hygiene.** At session start, run `./script/files-checksum.sh`
   and keep the output as a baseline; prefer it over repeated per-file
   reads/line-counts for building a tree inventory. At session end, re-run
   it and diff against the baseline to report exactly which files changed.

## 3. Repository map

```
planner-server/                  ← single Cargo package (library + binary)
├── Cargo.toml                   [package] planner-server (lib + bin)
├── rust-toolchain.toml          channel = "1.100.1"; components rustfmt, clippy
├── AGENTS.md  README.md  CHANGELOG.md
├── .gitignore                   /target, /data, /config
├── openapi/planner.openapi.yaml ← generated, drift-checked contract artifact
├── docs/adr/                    ADR-0001-….md, one decision per file
├── script/files-checksum.sh     sha256 of every file — integrity snapshot (session hygiene, §2/§5)
├── data/                        runtime: tasks.parquet, audit.jsonl (git-ignored)
├── src/
│   ├── main.rs                  ← service: CLI, config, TLS, wiring, serve (no business logic)
│   ├── lib.rs                   ← crate root: pub mod domain, store, api, config
│   ├── domain.rs                ← PURE: no tokio, no I/O, no network
│   ├── domain/
│   │   ├── task.rs              Task, TaskDraft (create input), TaskPatch
│   │   ├── status.rs            TaskStatus, Substate, transition graph
│   │   ├── id.rs                TaskId = UUIDv7 newtype
│   │   ├── time.rs              RFC 3339 (UTC) helpers
│   │   ├── validate.rs          length/format validation rules
│   │   └── error.rs             DomainError (thiserror)
│   ├── store.rs
│   ├── store/
│   │   ├── backend.rs           TaskStore trait + TaskQuery / TaskPage
│   │   ├── filter.rs            validated filter fields / operators
│   │   ├── search.rs            offline token search (q) + caps
│   │   ├── sort.rs              validated sort keys
│   │   ├── schema.rs            shared column schema (parquet + SQL)
│   │   ├── duckdb.rs            DuckDbStore — default backend
│   │   ├── postgres.rs          PgStore — cargo feature "postgres" (stub)
│   │   ├── mapping.rs           Task ⇄ row
│   │   └── error.rs             StoreError (thiserror)
│   ├── api.rs
│   ├── api/
│   │   ├── router.rs            router assembly
│   │   ├── auth.rs  rate_limit.rs
│   │   ├── jsonapi.rs           envelope / serialization helpers
│   │   ├── error.rs             ApiError → JSON:API error objects
│   │   ├── openapi.rs           OpenAPI document generation
│   │   ├── handlers.rs          ← pub mod tasks, health
│   │   └── handlers/
│   │       ├── tasks.rs
│   │       ├── health.rs
│   │       └── query.rs          strict list-query parser
│   └── config.rs                ← LEAF: no in-repo dependencies
│       └── config/
│           ├── server.rs        PlannerConfig (env, addr, TLS, DSN, exposure, …)
│           ├── env.rs           environment parsing
│           └── keys.rs          API-key storage / lookup
└── tests/                       ← integration tests import the library
    ├── api.rs                   full router + real DuckDB in a tempdir
    └── backend_contract.rs      THE backend contract suite (§12)
```

**Dependency rule (strictly one-way, at module level):** `main →
{api, store, config}` · `api → {domain, store}` · `store → domain` ·
`config → ∅` · `domain → std, serde, thiserror, uuid, chrono`
(**no tokio, no I/O**). No module may `use` a module
that depends on it (transitively) — **no cycles**. Within one package this
graph is a **review-enforced convention** (the compiler does not check
intra-crate module dependencies): flag violations in PR review; if the
codebase outgrows that discipline, split into a crate workspace via ADR
(§16).

## 4. Toolchain

- Rust **1.100.1**, `edition = "2024"` (pinned in `rust-toolchain.toml`).
- Edition-2024 idioms are expected: `let-else`, inline format strings
  (`write!(f, "{}", x)`), unsafe ops inside `unsafe fn` must sit in
  explicit `unsafe` blocks (edition lint `unsafe_op_in_unsafe_fn`),
  `async fn in trait` for the `TaskStore` trait.
- Style: `rustfmt` defaults; `clippy` with `pedantic` and `-D warnings`
  (finalize the allow-list once — TODO).

## 5. Commands

| Task | Command |
|---|---|
| Build | `cargo build --release` |
| Run server | `cargo run` |
| All tests | `cargo test` (or `cargo nextest run`) |
| One test / module | `cargo test domain::status::` |
| Lint | `cargo clippy --all-targets -- -D warnings` |
| Format | `cargo fmt` |
| Docs | `cargo doc --no-deps` |
| Coverage | `cargo llvm-cov` |
| Regenerate API contract | `cargo run -- openapi` |
| Integrity snapshot (session hygiene) | `./script/files-checksum.sh` |
| Dependency audit | `cargo audit && cargo deny check` |
| Git diff (agent-safe) | `git --no-pager diff` (or keep `core.pager = cat`) |
| Local CI mirror | `./script/ci-local.sh` (`--cargo-only` skips the three separately installed CLI gates) |

**CI gates — ALL must pass before merge:** fmt check · clippy · tests ·
`cargo doc` build · OpenAPI drift (regenerate + `git diff --exit-code`) ·
audit. CI provider: GitHub Actions (§16#10).

## 6. Architecture rules

- **Layout (settled)** ([ADR-0001](docs/adr/0001-single-crate-module-tree.md)): one package, module tree — `foo.rs` façade +
  `foo/` submodules (§3); no `mod.rs` files. Module dependencies follow the
  §3 graph, a **review-enforced convention** (no compiler check for
  intra-crate module graphs).
- **`domain` is pure.** No `tokio`, no `std::fs`, no network, no `env`
  access; it MUST NOT `use` anything from `store`, `api`, or `config`.
  Validation, transitions, IDs, and time rules live here and MUST be
  unit-testable without I/O.
- **Storage is a trait** — `store::backend::TaskStore`:

  ```rust
  pub trait TaskStore: Send + Sync {
      async fn create(&self, draft: &TaskDraft) -> Result<Task, StoreError>;
      async fn get(&self, id: &TaskId) -> Result<Option<Task>, StoreError>;
      async fn list(&self, query: &TaskQuery) -> Result<TaskPage, StoreError>;
      async fn update(&self, id: &TaskId, expected_version: u64,
                      patch: &TaskPatch) -> Result<Task, StoreError>;
      async fn delete(&self, id: &TaskId, expected_version: u64)
                      -> Result<(), StoreError>;
      async fn ping(&self) -> Result<(), StoreError>;
  }
  ```

  Version conflicts surface as `StoreError::VersionConflict`; the API layer
  maps it to `412`. Backends are selected at composition time in `main.rs`
  from config — **no backend logic in the `api` module**.
- **`config` is a leaf.** Typed structs + parsing only; only `main` imports it.
- **Errors:** `thiserror` enums per crate; convert with `From`; the API
  layer maps every error kind to a safe JSON:API error (§8) — raw driver
  messages MUST NOT reach clients.
- **Time:** UTC everywhere (`DateTime<Utc>`); serialize as RFC 3339 with a
  `Z` suffix. Clock access goes through one injectable seam so tests can
  fake “now”.

## 7. Data model (binding)

`Task` fields — the human table is in [README §Data model](README.md#data-model).
Normative invariants:

- `title`: 1–200 chars, non-blank. `description` ≤ 20 000 chars.
  `assignee`, `due`, `priority`, `estimated_duration`, `reason` optional.
- `status` ∈ { `PENDING`, `NEEDS-ACTION`, `IN-PROCESS`, `COMPLETED`,
  `CANCELLED`, `FAILED`, `CHECKED`, `ACTED` } (§8). Adding a value
  requires, in one PR: `domain/status.rs` + transition tests + OpenAPI enum +
  this file + README + storage CHECK constraints.
- `substate` ∈ { `OK` (default), `ERROR`, `SUSPENDED` }; `ERROR` /
  `SUSPENDED` SHOULD carry `reason`.
- **Transitions** (confirmed — §16#3 locked, ADR-0003):
  `PENDING → NEEDS-ACTION → IN-PROCESS → COMPLETED → CHECKED → ACTED`;
  `PENDING → CANCELLED`; `NEEDS-ACTION → CANCELLED`;
  `IN-PROCESS → FAILED | CANCELLED`; `COMPLETED → IN-PROCESS` (reopen);
  `FAILED → NEEDS-ACTION` (retry). **Only these edges are legal**; `ACTED`
  is terminal.
- Entering `COMPLETED` / `FAILED` sets `completed_at = now()`.
- A task may be created in any status except the terminal `ACTED` (§16#17).
- `version` increments on every stored mutation; the `ETag` derives
  deterministically from `version` (e.g. `"v{version}"`).

## 8. Standards (normative)

The keywords MUST / SHOULD / MAY follow BCP 14 (RFC 2119 / RFC 8174). The
human summary is in [README §Standards](README.md#standards--compliance).

| Standard | Reference | Rule in this repo |
|---|---|---|
| JSON | RFC 8259 | all bodies; UTF-8 |
| HTTP | RFC 9110 / RFC 9112 | methods & status codes per RFC; `ETag` on task GETs; `If-Match` required on writes (absent → `400`, mismatch → `412`); `Retry-After` on `429` |
| TLS | RFC 8446 | 1.3 only (rustls); plaintext is a dev-only escape hatch, refused in production |
| JSON:API | v1.1 | media type `application/vnd.api+json` for task payloads; resource envelope on all responses; `errors` member for failures; `page[number]` / `page[size]` for pagination; `deny_unknown_fields` on every request envelope (ADR-0011) |
| OpenAPI | 3.1 (3.1.0) | `openapi/planner.openapi.yaml` is the generated, drift-checked contract artifact; generated from code (utoipa 5, [ADR-0009](docs/adr/0009-openapi-3-1-via-utoipa-5.md)); CI fails on drift |
| Problem Details | RFC 9457 | error members inside the JSON:API `errors` object: `type` URI (`https://…/errors/<kebab-name>`), `title`, `status` (**number** — ADR-0010), `detail`, `instance` |
| UUID | RFC 9562 | task IDs are **v7**; generated server-side only (v1 rejects client IDs) |
| Date/Time | RFC 3339 | all timestamps UTC with `Z` suffix |
| iCalendar `VTODO` | RFC 5545 §3.8.1.11, redefined by RFC 10051 §11.2 | status values: `PENDING` (default, 10051), `NEEDS-ACTION`, `IN-PROCESS`, `COMPLETED`, `CANCELLED` (5545), `FAILED` (10051); compare case-insensitively |
| Task Extensions to iCalendar | RFC 10051 | `SUBSTATE` `OK` / `ERROR` / `SUSPENDED`; `REASON` expected with non-`OK` substates; `ESTIMATED-DURATION` as ISO 8601 duration |
| OAuth 2.0 / Bearer | RFC 6749 / RFC 6750 | `Authorization: Bearer planner_…`; `401` + `WWW-Authenticate: Bearer realm="planner"` on bad keys |
| OAuth 2.0 security BCP | RFC 8725 | keys stored hashed (SHA-256 + pepper), constant-time compare, plaintext shown once |
| JSON Patch / Merge Patch | RFC 6902 / RFC 7386 | **reference — not accepted in v1**: `PATCH` takes the JSON:API envelope only; other media types rejected ([ADR-0011](docs/adr/0011-standards-profile.md)) |
| Sunset | RFC 8594 | emitted only when a version is actually deprecated; none in v1 ([ADR-0011](docs/adr/0011-standards-profile.md)) |
| Changelog / SemVer | ADR-0012 / 2.0.0 | `CHANGELOG.md`: dated `## Release [x.y.z]` sections (plain SemVer, version = `Cargo.toml`); no fixed categories (rules: §14) |

The binding / reference status of each row is defined by
[ADR-0011](docs/adr/0011-standards-profile.md): JSON:API-first wire contract,
problem-detail members inside the `errors` object, and no unimplemented
patch-format or deprecation promises.

## 9. API contract (rules)

Routes (full table: [README §API overview](README.md#api-overview)):
`/healthz`, `/readyz`, `/api/v1/tasks`, `/api/v1/tasks/{id}`,
`/api/v1/openapi.json`.

- Every task route requires a valid Bearer key → missing/bad key = `401`
  JSON:API error plus `WWW-Authenticate: Bearer realm="planner"`.
- `GET` on a single task: response carries `ETag`.
- `PATCH` / `DELETE`: `If-Match` required — absent → `400`, mismatch →
  `412`.
- Status changes validate against the §7 graph → `409` on an illegal edge;
  `reason` is optional.
- List filters use the closed `filter[field][op]` grammar from
  [ADR-0021](docs/adr/0021-generic-list-filters.md): exact/`in` on whitelisted
  columns, half-open `[gte]`/`[lt]` ranges on numbers/timestamps (RFC 3339
  `Z`), `[none]` for `NULL`; filters are ANDed, `sort` is an ordered field
  list with an `id` tie-break. Legacy `status` / `assignee` aliases stay.
- Text search uses `[contains]` on individual text fields and `q` for
  offline multi-term search across text fields, with relevance ordering
  ([ADR-0022](docs/adr/0022-offline-text-search.md)); no extension or network.
- Unknown query parameters / JSON fields → `400` (never silently ignored).
- All 4xx/5xx bodies are JSON:API `errors`; 5xx details are generic
  (“Internal error”) — specifics go to logs, never to the client.
- API versioning: URI prefix `/api/v1`. Breaking changes ⇒ new major
  version in parallel + `Sunset` header on the old one. No v1 version is
  deprecated, so no headers are sent now (ADR-0011).

## 10. Storage rules

- Default backend: DuckDB over `$PLANNER_DATA_DIR/tasks.parquet`.
  Backends are selected by `PLANNER_DSN` — the DSN **scheme** picks the
  backend (`duckdb:…` default; `postgres://…` requires the `postgres`
  feature); postgres is a stub and out of scope for v1.
- **Atomic writes** ([ADR-0007](docs/adr/0007-atomic-whole-file-rewrite.md)): the
  whole dataset is rewritten to `tasks.parquet.tmp` inside the
  transaction, then `rename`d over the original. No partially written
  file is ever visible.
- The column schema lives **once** in `src/store/schema.rs` and
  feeds both the parquet writer and the SQL DDL — parquet and postgres MUST
  stay in lockstep (types table: [README §Storage](README.md#storage)).
- `postgres` is a cargo feature (`--features postgres`), **off by default**;
  its implementation is a stub (§16#22). CI runs the contract suite against
  postgres only when the feature is enabled.
- Backups = copying the parquet file; the runbook lives in the README.

## 11. Security rules

Checklist for every new / changed endpoint:

- [ ] Authenticated (Bearer key; scopes `read` / `write` — locked via [ADR-0005](docs/adr/0005-api-key-storage.md))
- [ ] Input deserialized with `deny_unknown_fields` + domain validation
- [ ] Rate-limited (per-key token bucket; 50 rps / burst 100 — locked default, §16#8)
- [ ] Audited (`audit.jsonl`: ts, key name, method, path, task id,
      old → new status, outcome; **no** key values, **no** description text)
- [ ] Error mapping picks a safe `detail` per error kind (no paths/SQL/stacks)
- [ ] TLS applies — in production a plaintext listener may only bind to
      loopback (`PLANNER_EXPOSURE=proxy`); `direct` exposure or a wider
      bind requires TLS; health probes may be unauthenticated but MUST stay
      behind TLS

Key handling: `planner-server keys generate --name=…` prints the plaintext
**once**; the keys file (`0600` JSON) stores
`{name, sha256, scopes[], created, revoked?}`; lookups are constant-time;
revoked keys → `401`.

## 12. Testing policy (TDD)

**Red → green → refactor, in one PR.**

| Layer | Location | What |
|---|---|---|
| unit | in-module `#[cfg(test)]` in each module | domain rules, transitions, validation, id/time round-trips, config parsing |
| contract | `tests/backend_contract.rs` | one suite, **every** backend: CRUD, version conflicts, list/filter/paginate, round-trip fidelity. DuckDB always; PG when the feature is on |
| integration | `tests/api.rs` | full router + real DuckDB in a tempdir; assert wire-level facts: media types, `ETag`/`If-Match`, status codes, error shapes |
| e2e | `tests/e2e.rs` | spawn the built binary on a real port (§16#13) |

- The contract suite is **the** guarantee that the postgres switch stays
  safe — a failing backend contract is a blocking CI failure.
- Determinism: injected clock, tempdirs, no network outside the feature-PG
  tests.
- Snapshot and property-test crates are optional: adopt them only when a
  specific test needs them; do not add dependencies speculatively.
- Coverage targets (locked, §16#9; enforced with `cargo llvm-cov` in CI):
  domain ≥ 90% · store ≥ 80% · api ≥ 70% · config ≥ 80%.

## 13. Code style

- rustdoc on every `pub` item; `//!` crate docs in `lib.rs`, module docs
  in each façade (`domain.rs`, …); doc examples must compile and run.
- `thiserror` for error enums; no `Box<dyn Error>` across module
  boundaries.
- `let-else` over match-unwrap patterns; no bare `unwrap()` in lib code.
- Directory modules use the modern layout: `foo.rs` façade + `foo/`
  submodules — **never `foo/mod.rs`** (legacy style); one primary type per
  file.
- Async: `async fn` in traits (edition 2024); runtime = tokio.
- Edits: apply all file changes through the editor tool (`edit` /
  `insert_line` / create); never write file contents via shell heredocs or
  `echo` / `printf` command strings — that is the fragile path to avoid.
- **Dependencies:** every addition needs a one-paragraph PR justification
  (what it replaces, maintenance status, size). Baseline set (confirmed,
  pinned in `Cargo.lock`): `tokio`, `axum`,
  `hyper`, `tower`, `serde` + `serde_json`, `thiserror`, `uuid` (v7),
  `chrono`, `duckdb`, `rustls` + `tokio-rustls`, `tower-http`, `utoipa`
  (ADR-0009), `tracing` + `tracing-subscriber`, `sha2`, `constant_time_eq`.

## 14. Changelog

`CHANGELOG.md` records changes as chronological dated sections, newest first
([ADR-0012](docs/adr/0012-changelog-dated-sections.md)); versions follow
[SemVer](https://semver.org/) (2.0.0) and MUST match `version` in
`Cargo.toml`. This replaces the Keep a Changelog category layout.

Rules:

- Every user-visible change is released in the **same PR**: add a
  `## Release [X.Y.Z] - YYYY-MM-DD` section headed by
  `### [X.Y.Z] YYYY-MM-DD (HH:MM if needed) - one line synthetic title`,
  bump `Cargo.toml` to `X.Y.Z`, and create an annotated tag `vX.Y.Z`. There
  are **no pre-release versions** — beta releases use plain SemVer. Take the
  date/title from `git log` (or today's date for uncommitted work); do not
  invent an ordering by category.
- Bullets keep one imperative fragment per line ("Add Parquet compaction
  policy"); for significant decisions, cite the ADR ("… (ADR-0003)").
- Never rewrite dated sections after release; never delete entries —
  corrections get a new dated release section.
- **Versioning**: pre-1.0 new features → `0.(Y+1).0`, fixes → `0.Y.(Z+1)`; a
  breaking API change before 1.0 MUST be called out in the PR description.
- Pure refactors / test-only / doc-internal changes need no entry — the PR
  description must say "no changelog entry (reason)".

## 15. Definition of Done (every PR)

- [ ] New / changed behavior covered by tests **written first**
- [ ] `cargo fmt --check` · `clippy -D warnings` · `test` · `cargo doc` —
      all green
- [ ] Coverage targets not regressed
- [ ] New `pub` items documented; `cargo doc` warning-free
- [ ] API surface changed ⇒ `openapi/` regenerated; no undocumented
      breaking change
- [ ] §11 security checklist applied to new / changed endpoints
- [ ] Contract / standard changed ⇒ AGENTS.md + README + ADR updated in the
      same PR
- [ ] `CHANGELOG.md` dated `## Release [x.y.z]` section added per §14 — or the
      PR says why not
- [ ] `Cargo.lock` committed; dependency additions justified (§13)

## 16. Decision register

Process: discuss → **ADR** in `docs/adr/` (numbered, short) → update this
file (and the README where the decision is user-visible) → implement
test-first. Status values: locked, open, deferred, or out of scope. Delivery
order is tracked in GitHub issues, not here.

| # | Decision | Default / outcome | Status |
|---|---|---|---|
| 1 | License | AGPL-3.0-or-later (`LICENSE`) | locked — [ADR-0008](docs/adr/0008-license-agpl.md) |
| 2 | HTTP framework | axum (tokio / hyper / tower) | locked — [ADR-0013](docs/adr/0013-axum-http-framework.md) |
| 3 | Final status set + transition graph | §7 table | locked — [ADR-0003](docs/adr/0003-icalendar-status-vocabulary.md) |
| 4 | Assignee model | free-form string; user/ID references later | open |
| 5 | API-key scopes | `read` / `write` | locked — [ADR-0005](docs/adr/0005-api-key-storage.md) |
| 6 | OpenAPI: utoipa-generated vs hand-maintained YAML; 3.1 vs 3.2 | utoipa 5, OpenAPI 3.1 | locked — [ADR-0009](docs/adr/0009-openapi-3-1-via-utoipa-5.md) |
| 7 | Parquet write / compaction strategy | atomic whole-file rewrite | locked — [ADR-0007](docs/adr/0007-atomic-whole-file-rewrite.md) |
| 8 | Rate-limit algorithm + defaults | token bucket 50 rps / burst 100 | locked — [ADR-0014](docs/adr/0014-rate-limit-defaults.md) |
| 9 | Coverage thresholds | domain ≥ 90 / store ≥ 80 / api ≥ 70 / config ≥ 80 | locked — [ADR-0015](docs/adr/0015-coverage-thresholds.md) |
| 10 | CI provider + pipeline | GitHub Actions | locked — [ADR-0018](docs/adr/0018-release-engineering.md) |
| 11 | Docker image / deployment target | — | deferred |
| 12 | Observability | `tracing` → structured stdout; OTLP later | locked — [ADR-0016](docs/adr/0016-observability.md) |
| 13 | E2E test layer (binary over a real port) | include | locked — [ADR-0017](docs/adr/0017-e2e-layer.md) |
| 14 | Changelog release / tag ceremony | §14 process (rename, bump, tag) | locked — [ADR-0018](docs/adr/0018-release-engineering.md) |
| 15 | `TaskId` wire form: canonical UUID **string** in JSON (serde_json is always "human-readable", even `to_vec`); 16-byte column mapping lives in the store layer | [ADR-0004](docs/adr/0004-uuidv7-task-ids.md) | locked |
| 16 | Time wire format: RFC 3339 `Z` suffix + minimal **lossless** fractional seconds (never truncated, round-trip safe) | lossless RFC 3339 `Z` | locked |
| 17 | A task may be **created** in any status except the terminal `ACTED` (creation ≠ a graph edge, but must not skip to terminal) | any non-terminal initial state | locked |
| 18 | `ESTIMATED-DURATION` validation: hand-rolled minimal ISO 8601 (`[+-]P[nW][nD][T[nH][nM][nS]]]`, calendar `Y`/`M` rejected); no `chrono::Duration` dependency in the domain | minimal ISO 8601, no new dependency | locked |
| 19 | **Candidate storage backends** beyond the committed pair (duckdb default, postgres feature): **sqlite** (file-based, inherits the copy-as-backup + atomic-rewrite model) is the most plausible; others (e.g. mysql) open. The extension point is settled (`Dsn` enum + `TaskStore` trait + contract suite); each new backend requires its own ADR + driver-crate justification (§13) + a contract-suite CI run. The `dsn` crate was evaluated and rejected (non-standard `protocol(address)` grammar; we only detect the scheme) | sqlite is the plausible next candidate | open (track, don't pre-build) |
| 20 | JSON:API error `status` member type | JSON number (RFC 9457 style) | locked — [ADR-0010](docs/adr/0010-numeric-error-status.md) |
| 21 | Standards profile | JSON:API 1.1 + current wire practice; patch formats / Sunset deferred | locked — [ADR-0011](docs/adr/0011-standards-profile.md) |
| 22 | PostgreSQL backend in v1 | out of scope — stub stays; DuckDB is the v1 backend | out of scope — [ADR-0019](docs/adr/0019-v1-backend-scope.md) |
| 23 | Changelog layout | dated `## Release [x.y.z] - YYYY-MM-DD` sections, no fixed categories or pre-release versions | locked — [ADR-0012](docs/adr/0012-changelog-dated-sections.md) |
| 24 | chrono unmaintained notice | keep chrono 0.4.45 for v1; ignore the INFO advisory with a review trigger | locked — [ADR-0020](docs/adr/0020-chrono-unmaintained.md) |





