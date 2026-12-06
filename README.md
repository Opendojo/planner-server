# Planner Server

[![docs](https://img.shields.io/badge/docs-rustdoc-blue)](https://Opendojo.github.io/planner-server/planner_server/)
[![codecov](https://codecov.io/gh/Opendojo/planner-server/branch/main/graph/badge.svg)](https://codecov.io/gh/Opendojo/planner-server)

**planner-server** is a secure, standards-first HTTP API server that stores
**planned tasks** and exposes them to a separate front-end application.

> **Implementation status:** see [TASKS.md](TASKS.md) — the single source of
> truth for what is done, what remains, and the per-step checkboxes. This
> README describes the project, its API, deployment and operation.
> Development follows the binding rules in [AGENTS.md](AGENTS.md).

- **No front-end** — a separate project consumes this API.
- **Storage** — a single Apache Parquet file queried through DuckDB
  (default), swappable to PostgreSQL by changing one configuration value.
- **Security by default** — API-key authentication (RFC 6750 Bearer),
  mandatory TLS 1.3, strict input validation, rate limiting, ETag-based
  optimistic concurrency, audit logging.

![CI workflow](https://github.com/opendojo/planner-server/actions/workflows/ci.yml/badge.svg)

## Table of contents

- [Planner Server](#planner-server)
  - [Table of contents](#table-of-contents)
  - [Architecture](#architecture)
  - [Standards \& compliance](#standards--compliance)
  - [Data model](#data-model)
    - [Task fields](#task-fields)
    - [Status vocabulary](#status-vocabulary)
  - [API overview](#api-overview)
  - [Storage](#storage)
    - [Backup and restore](#backup-and-restore)
  - [Deployment](#deployment)
    - [Behind a reverse proxy (`PLANNER_EXPOSURE=proxy`, the default)](#behind-a-reverse-proxy-planner_exposureproxy-the-default)
    - [Directly on the network (`PLANNER_EXPOSURE=direct`)](#directly-on-the-network-planner_exposuredirect)
  - [Security](#security)
  - [Installation](#installation)
  - [Usage](#usage)
  - [Development](#development)
  - [Contributing](#contributing)
  - [License](#license)
  - [Related documents](#related-documents)

## Architecture

The project is a single Cargo **package** (library + binary) organized as a
**module tree** — one module per concern, using the modern `foo.rs` + `foo/`
directory layout (binding rules: [AGENTS.md §6](AGENTS.md#6-architecture-rules)):

```
src/main.rs                 service: CLI, config, TLS, wiring, serve (no business logic)
src/lib.rs                  crate root: `pub mod domain, store, api, config`
├── src/domain.rs           pure business core (no I/O, no async)
│   └── src/domain/  task  status  id  time  validate  error
├── src/store.rs            TaskStore trait + backends
│   └── src/store/   backend  schema  duckdb  postgres  mapping  error
├── src/api.rs              HTTP: routes, auth, rate limit, JSON:API, errors, OpenAPI
│   ├── src/api/  router  auth  rate_limit  jsonapi  error  openapi
│   └── src/api/handlers.rs → src/api/handlers/  tasks  health
└── src/config.rs           env parsing, key files, typed config
    └── src/config/  server  env  keys
```

| Module | Responsibility |
|---|---|
| `domain` (`src/domain.rs`) | The `Task` model, status vocabulary + transition rules, validation, IDs, time rules. **Pure Rust — no I/O, no async, no frameworks.** |
| `store` (`src/store.rs`) | Async `TaskStore` trait; DuckDB + Parquet backend (default); PostgreSQL backend (cargo feature, stub for now). |
| `api` (`src/api.rs`) | HTTP layer: JSON:API resource envelope, Bearer auth, rate limiting, error mapping, OpenAPI document. |
| `config` (`src/config.rs`) | Typed configuration from environment variables / files; API-key storage; secret handling. |
| `main.rs` | Process entry only: config loading, TLS termination, composition, graceful shutdown, CLI (`keys`, `openapi`). No business logic. |

> **Layout decision:** one package with a module tree rather than a
> workspace of crates — one `Cargo.toml`, one build. The one-way module
> dependency rule is enforced in review (AGENTS.md §6); `src/lib.rs`
> exists so the integration tests in `tests/` can import the modules
> directly.

## Standards & compliance

This project builds on published standards instead of inventing conventions.
Normative keywords (MUST, SHOULD, …) follow **BCP 14** (RFC 2119, RFC 8174).
The same list, plus the binding rules for implementation, is in
[AGENTS.md §8](AGENTS.md#8-standards-normative).

| Standard | Reference | Used for |
|---|---|---|
| JSON | [RFC 8259] | all request/response bodies |
| HTTP semantics | [RFC 9110] | methods, status codes, `ETag`/`If-Match` preconditions, `Retry-After` |
| HTTP/1.1 | [RFC 9112] | transport (HTTP/2 per RFC 9113 where negotiated) |
| TLS 1.3 | [RFC 8446] | mandatory transport encryption |
| JSON:API | [JSON:API v1.1] | resource envelope (`data`/`attributes`/`links`), error objects, page pagination; media type `application/vnd.api+json`; strict unknown-field rejection |
| OpenAPI | [OpenAPI 3.1] | machine-readable public contract, generated from code into `openapi/planner.openapi.yaml` (ADR-0009) |
| Problem Details | [RFC 9457] | error members inside the JSON:API `errors` object: `type` URI, `title`, numeric `status` (ADR-0010), `detail`, `instance` |
| UUIDs | [RFC 9562] (obsoletes RFC 4122), version 7 | time-ordered task identifiers |
| Date/Time | [RFC 3339] | all timestamps (UTC, `Z` suffix) |
| iCalendar — `VTODO` | [RFC 5545] §3.8.1.11, as redefined by [RFC 10051] §11.2 | the task **status** vocabulary |
| Task Extensions to iCalendar | [RFC 10051] (Oct 2026) | `SUBSTATE`, `REASON`, `ESTIMATED-DURATION`, task status lifecycle |
| OAuth 2.0 / Bearer tokens | [RFC 6749] / [RFC 6750] | API-key authentication |
| OAuth 2.0 security BCP | [RFC 8725] | key storage / handling rules |
| JSON Patch | [RFC 6902] | reference only — not accepted in v1; `PATCH` takes the JSON:API envelope (ADR-0011) |
| JSON Merge Patch | [RFC 7386] | reference only — not accepted in v1 (ADR-0011) |
| Sunset | [RFC 8594] | emitted only when a version is actually deprecated; none in v1 (ADR-0011) |
| Apache Parquet | [Parquet spec] | on-disk storage format |
| SQL | ISO/IEC 9075 | PostgreSQL-compatible access layer |
| Changelog | ADR-0012 + SemVer 2.0.0 | `CHANGELOG.md`: versioned dated sections under `## Pre-release` (`0.0.x` pre-release; released version matches `Cargo.toml`) |

**Standards profile (ADR-0011):** JSON:API 1.1 is the binding wire contract,
with RFC 9457 problem-detail members inside its `errors` object and a
numeric `status` (ADR-0010). Rows marked "reference only" describe standards
we track but do not implement in v1; the generated OpenAPI document, not the
prose table, is the machine-readable contract.

[JSON:API v1.1]: https://jsonapi.org/format/
[OpenAPI 3.1]: https://spec.openapis.org/oas/v3.1.html (3.1.0, 2024-03)
[Parquet spec]: https://parquet.apache.org/docs/

> **Why iCalendar for a task API?** RFC 5545 (iCalendar) defines `VTODO` —
> the IETF's standard structured task — with a controlled `STATUS`
> vocabulary (`NEEDS-ACTION`, `IN-PROCESS`, `COMPLETED`, `CANCELLED`).
> **RFC 10051, “Task Extensions to iCalendar”** (October 2026) extends
> `VTODO` for real project/process use: the statuses `PENDING` and
> `FAILED`, a `SUBSTATE` qualifier (`OK` / `ERROR` / `SUSPENDED`), a
> `REASON` URI, `ESTIMATED-DURATION`, and date-stamped status history
> (the `VSTATUS` component). Planner adopts this status model 1:1 into JSON
> and adds two team-specific extensions (`CHECKED`, `ACTED`).

## Data model

### Task fields

| Field | Type | Required | Standard analogue | Notes |
|---|---|---|---|---|
| `id` | UUIDv7 string | server | RFC 9562 | generated server-side, time-ordered |
| `title` | string, 1–200 chars | ✅ | `VTODO SUMMARY` | not blank |
| `description` | string ≤ 20 000 chars | — | `VTODO DESCRIPTION` | plain text |
| `assignee` | string | — | `VTODO ORGANIZER` / `ATTENDEE` | free-form name; reference model: open decision §16#4 |
| `status` | enum, see below | ✅ (default `PENDING`) | RFC 5545 / 10051 `STATUS` | controlled vocabulary |
| `substate` | `OK` \| `ERROR` \| `SUSPENDED` | — (default `OK`) | RFC 10051 `SUBSTATE` | qualifier, e.g. blocked / suspended mid-work |
| `reason` | URI or string | — | RFC 10051 `REASON` | expected when substate is `ERROR` / `SUSPENDED` |
| `priority` | integer 1–9 | — (default 5) | `VTODO PRIORITY` | 1 = most urgent, 5 = medium, 9 = low |
| `due` | RFC 3339 date-time | — | `VTODO DUE` | UTC |
| `estimated_duration` | ISO 8601 duration | — | RFC 10051 `ESTIMATED-DURATION` | e.g. `PT2H` |
| `version` | integer ≥ 1 | server | `ETag` (RFC 9110) | optimistic concurrency |
| `created_at` / `updated_at` / `completed_at` | RFC 3339 | server | `CREATED` / `LAST-MODIFIED` / `COMPLETED` | UTC |

Not every field is mandatory: only `title` (and `status`, defaulted
server-side) are required on create.

### Status vocabulary

Standard values (RFC 5545, as redefined by RFC 10051) plus planner
extensions. Wire values are case-insensitive iCalendar tokens; JSON uses the
canonical uppercase form.

| Status | Source | Meaning |
|---|---|---|
| `PENDING` | RFC 10051 — **default for new tasks** | created, accepted, not yet planned / started |
| `NEEDS-ACTION` | RFC 5545 | planned: scheduled, waiting to start |
| `IN-PROCESS` | RFC 5545 | actively in progress |
| `COMPLETED` | RFC 5545 | done |
| `CANCELLED` | RFC 5545 | will not be done |
| `FAILED` | RFC 10051 | cannot be completed; needs follow-up |
| `CHECKED` | **planner extension** | output verified by a reviewer |
| `ACTED` | **planner extension** | the task's resulting action was dispatched; terminal |

> Extension values follow the iCalendar extension pattern: they MUST be
> registered in the OpenAPI document and in AGENTS.md §7 before use, and
> MUST NOT collide with IANA-registered values.

**Transition graph (confirmed — ADR-0003, AGENTS.md §16#3):**

```
PENDING → NEEDS-ACTION → IN-PROCESS → COMPLETED → CHECKED → ACTED (terminal)
    │           │              │             │
    ↓           ↓              ↓             ↓
CANCELLED    CANCELLED      FAILED ←───────┘ (reopen: back to NEEDS-ACTION)
```

Rules: only the edges above are legal; entering `COMPLETED` or `FAILED` MUST
set `completed_at`; any transition MAY carry a `reason` (RFC 10051);
`ACTED` is terminal.

## API overview

The API is versioned under **`/api/v1`**. The machine-readable contract is
generated from the code into `openapi/planner.openapi.yaml` (OpenAPI 3.1,
[ADR-0009](docs/adr/0009-openapi-3-1-via-utoipa-5.md)) and served at
`GET /api/v1/openapi.json`; CI fails on drift. The table below is a human
preview.

| Method | Path | Auth | Description |
|---|---|---|---|
| `GET` | `/healthz` | no | liveness probe |
| `GET` | `/readyz` | no | readiness probe (storage reachable) |
| `GET` | `/api/v1/tasks` | ✅ | list: `?status=`, `?assignee=`, `?page[number]=`, `?page[size]=`, `?sort=` |
| `POST` | `/api/v1/tasks` | ✅ | create → `201` + `Location` |
| `GET` | `/api/v1/tasks/{id}` | ✅ | single task; response carries `ETag` |
| `PATCH` | `/api/v1/tasks/{id}` | ✅ | partial update; `If-Match` **required**; status changes validated against the graph |
| `DELETE` | `/api/v1/tasks/{id}` | ✅ | `If-Match` required → `204` |
| `GET` | `/api/v1/openapi.json` | no | OpenAPI document |

**Create a task:**

```bash
curl -X POST http://localhost:8080/api/v1/tasks \
  -H "Authorization: Bearer $PLANNER_API_KEY" \
  -H "Content-Type: application/vnd.api+json" \
  -H "Accept: application/vnd.api+json" \
  -d '{
    "data": {
      "type": "tasks",
      "attributes": {
        "title": "Rotate staging TLS certificates",
        "assignee": "scips",
        "status": "NEEDS-ACTION",
        "due": "2026-12-01T09:00:00Z",
        "priority": 2
      }
    }
  }'
```

```http
HTTP/1.1 201 Created
Location: /api/v1/tasks/0198f3c2-e7a1-7d3c-9f2a-1b2c3d4e5f60
Content-Type: application/vnd.api+json

{
  "data": {
    "type": "tasks",
    "id": "0198f3c2-e7a1-7d3c-9f2a-1b2c3d4e5f60",
    "attributes": {
      "title": "Rotate staging TLS certificates",
      "description": null,
      "assignee": "scips",
      "status": "NEEDS-ACTION",
      "substate": "OK",
      "priority": 2,
      "due": "2026-12-01T09:00:00Z",
      "estimated_duration": null,
      "version": 1,
      "created_at": "2026-11-28T15:02:11Z",
      "updated_at": "2026-11-28T15:02:11Z",
      "completed_at": null
    },
    "links": { "self": "/api/v1/tasks/0198f3c2-e7a1-7d3c-9f2a-1b2c3d4e5f60" }
  }
}
```

**Errors** are JSON:API error objects whose members follow RFC 9457
(problem details): `type` is a URI, `title` a short human sentence,
`detail` the specifics, `status` the HTTP status as a **number**
([ADR-0010](docs/adr/0010-numeric-error-status.md)), and `instance` the
request URI.

```json
{ "errors": [ {
  "type": "https://planner.example/errors/precondition-failed",
  "status": 412,
  "code": "conflict/etag-mismatch",
  "title": "Precondition Failed",
  "detail": "Version mismatch (If-Match)",
  "instance": "/api/v1/tasks/0198f3c2-e7a1-7d3c-9f2a-1b2c3d4e5f60"
} ] }
```

| Status code | Meaning |
|---|---|
| `201` / `200` / `204` | created / updated / deleted |
| `400` | malformed body, invalid value, unknown field, missing `If-Match` |
| `401` | missing or invalid API key |
| `403` | key lacks the required scope |
| `404` | unknown task id |
| `409` | illegal status transition |
| `412` | `If-Match` does not match the current `ETag` |
| `429` | rate limit exceeded (plus `Retry-After`) |
| `5xx` | unexpected — the body never contains stack traces, paths, or SQL |

## Storage

Default backend: **DuckDB** (embedded, in-process) over a single
**Apache Parquet** file:

- File: `$PLANNER_DATA_DIR/tasks.parquet` (default `./data/`)
- `data/` is git-ignored; a backup is a plain file copy

All backends implement one async `TaskStore` trait (`store` module), so
switching storage is a **configuration change, not a code change** — one
`PLANNER_DSN` variable, and the **scheme selects the backend**:

```
PLANNER_DSN=duckdb:tasks.parquet                          # default
PLANNER_DSN=duckdb:/var/lib/planner/tasks.parquet         # absolute path
PLANNER_DSN=postgres://user:pass@host:5432/planner        # --features postgres; stub (status: TASKS.md)
```

Relative paths resolve against `PLANNER_DATA_DIR`; in-memory `duckdb:` is
refused (data loss). A Postgres URL may contain credentials — it is never
logged, and a build without the `postgres` feature fails fast at startup
with a clean error.

Writes are **atomic** (ADR-0007): the whole dataset lives in memory and is
persisted as `tasks.parquet.tmp` + an atomic rename — a reader never sees a
partially written file, and a backup is a plain file copy.

### Backup and restore

The durable state of a v1 server is two files in `PLANNER_DATA_DIR`:
`tasks.parquet` and `audit.jsonl`.

1. **Back up:** stop the server (or send SIGTERM and wait for it to exit), then
   copy both files to a snapshot directory outside `PLANNER_DATA_DIR`. Stopping
   first avoids a snapshot whose task data and audit trail disagree.
2. **Restore:** stop the server, copy both files back into `PLANNER_DATA_DIR`,
   then start it again. The key file (`PLANNER_KEYS_FILE`) is *not* part of the
   data snapshot — back it up separately with mode `0600`.
3. **Verify:** `GET /readyz` must answer `200` after a restore; the audit file
   should remain parseable JSON Lines.

No rotation is performed in v1. Snapshots are plain files, so standard
filesystem backup tooling suffices.

The column layout is deliberately SQL-compatible so the two backends stay in
lockstep (single source of truth: `src/store/schema.rs`). All string
columns are untyped `VARCHAR`/`text` — length and vocabulary checks are
enforced by the domain layer, not the database. Timestamps are stored as
canonical RFC 3339 `Z` strings (ADR-0002), so comparison is lexicographic:

| Column | Parquet | PostgreSQL |
|---|---|---|
| `id` | `BLOB(16)` | `uuid` |
| `title` | `VARCHAR` | `text` |
| `description` | `VARCHAR` | `text` |
| `assignee` | `VARCHAR` | `text` |
| `status` | `VARCHAR` | `text` |
| `substate` | `VARCHAR` | `text` |
| `reason` | `VARCHAR` | `text` |
| `priority` | `INTEGER` | `smallint` |
| `due` | `VARCHAR` (RFC 3339) | `text` |
| `estimated_duration` | `VARCHAR` (ISO 8601) | `text` |
| `version` | `BIGINT` | `bigint` |
| `created_at` / `updated_at` / `completed_at` | `VARCHAR` (RFC 3339) | `text` |

A shared **contract test suite** (`tests/backend_contract.rs`) runs against
every backend — this is what guarantees the switch stays safe (see
[AGENTS.md §12](AGENTS.md#12-testing-policy-tdd)). The v1 write strategy is
settled: atomic whole-file rewrite inside one transaction
([ADR-0007](docs/adr/0007-atomic-whole-file-rewrite.md)) — a compaction /
rotation policy is a later ADR, triggered only if the dataset outgrows it.

## Deployment

Two supported shapes. Both validate at startup and refuse to start on an
insecure combination — the invariant: **in production, a plaintext
listener may only bind to loopback**.

### Behind a reverse proxy (`PLANNER_EXPOSURE=proxy`, the default)

**Same host or same pod** — plaintext hop over loopback; the proxy is the
only client:

```
PLANNER_ENV=production
PLANNER_ADDR=127.0.0.1:8080
```

**Separate infrastructure** — wide bind plus **internal** TLS certificates
(the edge proxy still terminates the *user's* TLS; your certificates only
encrypt the hop between the proxy and the server):

```
PLANNER_ENV=production
PLANNER_ADDR=0.0.0.0:8080
PLANNER_TLS_CERT=/run/planner/internal-cert.pem
PLANNER_TLS_KEY=/run/planner/internal-key.pem
```

Requirements on the **proxy** side (the classic breakages):

- **Do not cache** `/api/v1/…` responses — a cached `ETag` silently breaks
  the `412` optimistic-lock semantics (the server sends
  `Cache-Control: no-store`).
- **Body limit** ≥ 20 KB plus the JSON:API envelope (maximum `description`).
- **`/healthz` / `/readyz`** are unauthenticated by design — point your
  probes there; every other route needs the `Authorization` header
  (forwarded by default). `HSTS` belongs at the edge.

Caddy:

```
https://planner.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

nginx:

```nginx
server {
    listen 443 ssl http2;
    server_name planner.example.com;
    ssl_certificate     /etc/nginx/certs/planner.crt;
    ssl_certificate_key /etc/nginx/certs/planner.key;
    add_header Strict-Transport-Security "max-age=63072000" always;

    client_max_body_size 64k;

    location / {
        proxy_pass http://127.0.0.1:8080;
        proxy_set_header Host $host;
        add_header Cache-Control "no-store";
    }
}
```

### Directly on the network (`PLANNER_EXPOSURE=direct`)

This server **is** the TLS edge: `PLANNER_ENV=production`,
`PLANNER_TLS_CERT` / `PLANNER_TLS_KEY` (a CA-signed pair), and bind the
interface you actually expose. The server sends HSTS in this shape. Keys,
rate limits, audit and storage are unchanged by the shape.

## Security

Threat model: a team-internal service reachable on a network.

- **Authentication** — static API keys as `Authorization: Bearer` tokens
  (RFC 6750). Keys look like `planner_…base64url(32+ bytes)`; generated
  with `planner-server keys generate`, **shown once**, stored **hashed
  only** (SHA-256 + pepper, constant-time compare) — per RFC 8725 guidance,
  with `read` / `write` scopes.
- **Transport** — TLS 1.3 (RFC 8446) via rustls. In `production` a
  plaintext listener is legal **only when bound to loopback**
  (`PLANNER_EXPOSURE=proxy` — a local reverse proxy is the only client);
  a wider bind or `PLANNER_EXPOSURE=direct` requires TLS. Plaintext is
  unrestricted in `dev` / `test`.
- **Validation** — all inputs validated in the `domain` module (lengths,
  controlled vocabularies, RFC 3339 dates); unknown JSON fields are
  rejected (`deny_unknown_fields`).
- **Concurrency** — every write requires a matching `If-Match` (ETag,
  RFC 9110); a `version` column guards storage-level races.
- **Rate limiting** — per-key token bucket, 50 rps / burst 100 (locked,
  AGENTS.md §16#8); `429` + `Retry-After` on excess.
- **Error hygiene** — error bodies expose no stack traces, file paths, or
  SQL (see the error mapping in [AGENTS.md §11](AGENTS.md#11-security-rules)).
- **Secrets** — configuration via environment variables or a `0600` key
  file; a redaction layer guarantees keys never reach logs.
- **Audit** — every mutating request appends a structured JSON event to
  `$PLANNER_DATA_DIR/audit.jsonl`: timestamp, key name, method, path, task
  id, old → new status, outcome.
- **Supply chain** — `Cargo.lock` is committed; `cargo audit` +
  `cargo deny` run in CI; new dependencies require justification
  ([AGENTS.md §13](AGENTS.md#13-code-style)).

**OWASP API Security Top 10 (2023) mapping:**

| Risk | Control |
|---|---|
| API1 broken authentication | API keys, hashed storage, scopes, TLS |
| API2 broken object authorization | single-tenant per key (multi-tenant model: open) |
| API3 broken resource consumption | per-key rate limiting |
| API5 improper asset exposure | strict serializers — only declared fields |
| API8 security misconfiguration | TLS required, secure headers, unknown fields rejected |
| API10 insecure design | TDD + ADRs + contract tests |

## Installation

**Prerequisites**

- Rust **≥ 1.99** with `rustup`. The repository ships a `rust-toolchain.toml`
  (channel `1.99.x`), so rustup picks the exact toolchain automatically.
- **No system packages** — DuckDB links in as a Rust crate.

**Build & run**

```bash
cargo run -p planner-server        # development
cargo build --release              # → target/release/planner-server
```

**Configuration** (environment variables):

| Variable | Default | Meaning |
|---|---|---|
| `PLANNER_ENV` | `dev` | `dev` / `test` / `production` |
| `PLANNER_ADDR` | `127.0.0.1:8080` | bind address |
| `PLANNER_TLS_CERT` / `PLANNER_TLS_KEY` | — | PEM paths; required in `production` unless loopback behind a proxy |
| `PLANNER_EXPOSURE` | `proxy` | `proxy` (behind a TLS-terminating reverse proxy) or `direct` (this server is the TLS edge) |
| `PLANNER_DSN` | `duckdb:tasks.parquet` | storage — the scheme selects the backend (`duckdb:…` / `postgres://…`) |
| `PLANNER_DATA_DIR` | `./data` | parquet (relative DSNs) + audit file location |
| `PLANNER_KEYS_FILE` | `./config/keys.json` | hashed keys, mode `0600` |
| `PLANNER_RATE_LIMIT_RPS` | `50` | per-key sustained rate |
| `RUST_LOG` | `info` | log level |

**First run**

```bash
mkdir -p data config
target/release/planner-server keys generate --name=dev   # prints the key ONCE
export PLANNER_API_KEY=planner_…
target/release/planner-server
```

## Usage

A minimal session (key from the first run above):

```bash
# create
curl -s -X POST localhost:8080/api/v1/tasks \
  -H "Authorization: Bearer $PLANNER_API_KEY" \
  -H "Content-Type: application/vnd.api+json" \
  -d '{"data":{"type":"tasks","attributes":{"title":"Write planner docs","assignee":"scips"}}}'

# list (JSON:API page pagination)
curl -s "localhost:8080/api/v1/tasks?page[size]=50" \
  -H "Authorization: Bearer $PLANNER_API_KEY"

# move to done (requires the ETag returned by the previous GET/PATCH)
curl -s -X PATCH localhost:8080/api/v1/tasks/$ID \
  -H "Authorization: Bearer $PLANNER_API_KEY" \
  -H "If-Match: \"$ETAG\"" -H "Content-Type: application/vnd.api+json" \
  -d '{"data":{"type":"tasks","id":"'$ID'","attributes":{"status":"COMPLETED"}}}'
```

## Development

Binding rules for developers **and** AI coding agents live in
[AGENTS.md](AGENTS.md). The short version:

- **Test-driven**: every behavior change starts with a failing test.
- **Pure domain**: the `domain` module has no I/O and is fully unit-testable.
- **One concern per file**, rustdoc on every `pub` item.

Daily commands:

```bash
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test
cargo doc --no-deps
cargo run -- openapi    # regenerate openapi/ (CI fails on drift)
```

To reproduce every CI gate before pushing, run `./script/ci-local.sh`. It
requires `cargo-audit`, `cargo-deny` and `cargo-llvm-cov` on `PATH` (installed
as CLI tools, **not** Cargo dependencies). Use `./script/ci-local.sh
--cargo-only` to run just the cargo-driven gates when those tools aren't
installed.

## Contributing

1. Anything user-visible starts as an **issue**.
2. Decisions that change architecture, standards, or the API contract get an
   **ADR** in `docs/adr/` **before** code.
3. A PR must: include tests (written first), pass every CI gate, regenerate
   the OpenAPI document if the API changed, update `CHANGELOG.md` (or say
   why not), and keep this README + AGENTS.md in sync.

## License

This project is licensed under the **GNU Affero General Public License v3**
(or, at your option, a later version) — see [LICENSE](LICENSE)
(ADR-0008). Contributions are accepted under the same terms
([CONTRIBUTING.md](CONTRIBUTING.md#license)).

## Related documents

- [AGENTS.md](AGENTS.md) — binding rules for AI coding agents (and humans)
- [TASKS.md](TASKS.md) — the build plan (groups, dependencies, checkpoints)
- `CHANGELOG.md` — notable changes (versioned dated sections, ADR-0012)
- `docs/adr/` — architecture decision records
- `openapi/` — generated, drift-checked API contract artifact (ADR-0009)
