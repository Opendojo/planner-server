# Architecture

Descriptive companion to [AGENTS.md](AGENTS.md). Division of labour:
**AGENTS.md is prescriptive** (binding rules), **this file is descriptive**
(how the pieces fit together), **README.md is for operators** (install &
use). Where this file and AGENTS.md disagree, AGENTS.md wins; changing a
diagram here requires the AGENTS.md / ADR update that justifies it.

The diagrams are intentionally **light** — a mental model, not a spec.

## System overview

One Cargo package (one binary, one library). There is **no front-end in this
repository**; an external application talks to it over HTTPS.

```mermaid
flowchart LR
    FE["External front-end<br/>(separate project)"]

    subgraph PS["planner-server (single binary)"]
        TLS["TLS 1.3<br/>(rustls)"]
        AUTH["Bearer auth<br/>(hashed keys)"]
        RL["Rate limit<br/>(per key)"]
        API["api module<br/>JSON:API handlers"]
        DOM["domain module<br/>validate · status rules"]
        STORE["store module<br/>TaskStore trait"]
        CFG["config module"]
    end

    PARQ[("tasks.parquet<br/>DuckDB (default)")]
    PGDB[("PostgreSQL<br/>(feature)")]
    AUD[("audit.jsonl")]

    FE -- "HTTPS /api/v1" --> TLS --> AUTH --> RL --> API
    API --> DOM
    API --> STORE
    STORE --> PARQ
    STORE -. "feature: postgres" .-> PGDB
    CFG -. "wired in main.rs" .-> TLS
    CFG -.-> STORE
    API -- "mutating calls" --> AUD
```

## Module dependencies

Strictly one-way, per [AGENTS.md §6](AGENTS.md#6-architecture-rules)
(review-enforced convention inside a single crate — no compiler check):

```mermaid
flowchart TD
    main["main.rs<br/>(composition, CLI)"] --> api["api"]
    main --> store["store"]
    main --> cfg["config"]
    api --> domain["domain (pure: no I/O)"]
    api --> store
    store --> domain
```

File layout (`foo.rs` façade + `foo/` submodules, no `mod.rs`): see the
repository map in [AGENTS.md §3](AGENTS.md#3-repository-map).

## A write request's life

```mermaid
sequenceDiagram
    participant C as Client
    participant S as server (api)
    participant K as keys (config)
    participant D as domain
    participant B as TaskStore (store)
    participant A as audit.jsonl

    C->>S: PATCH /api/v1/tasks/{id}
    Note over S: TLS 1.3 termination
    S->>K: Bearer key
    K-->>S: ok (constant-time) / 401
    S->>S: rate limit → 429 + Retry-After?
    S->>D: validate attributes (lengths, RFC 3339, graph)
    D-->>S: ok / 400 / 409 (illegal transition)
    S->>B: update(id, expected_version, patch)
    B-->>S: task v+1 / 412 (version conflict)
    S->>A: append event (no secrets, no description text)
    S-->>C: 200 JSON:API + ETag
```

## Storage

One async trait, pluggable backends, selected by configuration
([AGENTS.md §10](AGENTS.md#10-storage-rules)):

```mermaid
flowchart LR
    T["TaskStore (trait, store/backend.rs)"]
    T --> DD["DuckDbStore<br/>embedded DuckDB"]
    T --> PG["PgStore<br/>(cargo feature, stub)"]
    DD --> F[("tasks.parquet<br/>atomic rewrite + rename")]
    PG --> S[("PostgreSQL schema")]
    SCHEMA["schema.rs<br/>(single column layout)"] -. feeds .-> F
    SCHEMA -. feeds .-> S
```

The same `tests/backend_contract.rs` suite runs against **every** backend —
that contract is what keeps the DuckDB ⇄ PostgreSQL switch safe
(AGENTS.md §12).

## Deployment shape

- One binary + one data directory (`tasks.parquet`, `audit.jsonl`) + a
  `0600` keys file.
- Backup = copy the files; restore = put them back (runbook: README, TODO).
- External inputs: TLS certificates + environment variables.
