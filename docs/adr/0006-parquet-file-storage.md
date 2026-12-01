# ADR-0006: Store tasks in one parquet file through DuckDB (default backend)

- Status: accepted
- Date: 2026-12-31
- Deciders: S. Barbieri

## Context

The storage layer (G3) needs a default backend for `Task` rows with these
constraints (AGENTS.md §10): embedded (no separate server process), one
durable artifact whose *copy is the backup*, swappable to PostgreSQL later
via `PLANNER_DSN`, and a column schema shared with the postgres backend
(`src/store/schema.rs` is the single source of truth).

Candidates:

- **DuckDB over a parquet file** (chosen): embedded, in-process, pure Rust
  (`duckdb` crate — the only remaining pure-Rust driver, after sqlite-rs
  lost its `libsqlite3-sys` binding in 0.40 and rsqlite went unmaintained);
  full SQL for filtering/pagination; parquet as the durable format.
- SQLite: also pure-Rust-compatible and file-based — kept as the tracked
  candidate backend (AGENTS.md §16#19) for a later ADR; not needed while the
  two committed backends cover the contract.
- Embedded postgres process: process management + no copy-as-backup.
- Raw `parquet` crate with a hand-rolled query layer: `parquet5` drags in
  ~129 crates (arrow family); building filters/pagination over Arrow
  ourselves would be the bulk of the work DuckDB gives us for free.

## Decision

The default backend is `DuckDbStore`: one in-process DuckDB connection whose
`tasks` table is the in-memory dataset, loaded at startup from
`$PLANNER_DATA_DIR/tasks.parquet` and persisted by it (write strategy:
ADR-0007). Column types are rendered from `src/store/schema.rs` per dialect
(`BLOB`/`uuid`, `VARCHAR`/`text`, …), so DuckDB and PostgreSQL stay in
lockstep.

The file is opened (or created) by the store and is that file's only
writer; a corrupt file is a startup `StoreError`, never a panic.

## Consequences

- Backups = copying one file (README §Storage runbook).
- `duckdb` is the largest dependency in the tree (justified per AGENTS.md
  §13: pure-Rust driver, SQL engine included, single-file deployments).
- Reads are memory-mapped: the dataset must fit in RAM (fine at planner
  scale; a real constraint to revisit if it grows — see ADR-0007).
- `postgres` remains a feature-off stub until G6; the backend contract
  suite (`tests/backend_contract.rs`) runs against DuckDB always and against
  PG when the feature is enabled.
