# ADR-0007: Whole-file atomic rewrite as the v1 parquet write strategy

- Status: accepted
- Date: 2026-12-31
- Deciders: S. Barbieri

## Context

Parquet is columnar and append-only: there is no in-place row update. Every
mutation of the `tasks` dataset must therefore be materialized into the
durable file in one of several shapes, and the durable file must never be
observed half-written (AGENTS.md §10 "atomic writes"). A throwaway probe
(`tests/parquet_probe.rs`, since folded into this implementation) recorded
the driver behavior this ADR relies on:

1. `COPY (SELECT …) TO '…' (FORMAT PARQUET)` inside a transaction + `COMMIT`
   via the `duckdb` crate **silently skips the new table** — the file then
   contains pre-transaction data. The transaction must be *closed* (not
   committed through the API) for the `COPY TO` to land.
2. `CREATE TABLE … AS COPY (x) TO '…' (FORMAT PARQUET, COMPRESSION z)` fails
   to parse — the DuckDB 1.x `COPY` statement does not accept a `COMPRESSION`
   keyword (nor a file-extension inference for it); the only working form is
   `CODEC` (column compression).

## Decision

`DuckDbStore` keeps the **entire dataset in memory** (one in-memory `tasks`
table created from `src/store/schema.rs` DDL). Every mutation runs inside a
single connection transaction:

1. sync the affected row(s) into the in-memory table
   (`DELETE` by id + `INSERT` — the driver has no `UPDATE` ergonomics);
2. `CREATE OR REPLACE TABLE tasks AS COPY (tasks) TO '<path>.tmp'
   (FORMAT PARQUET, CODEC UNCOMPRESSED)` — the whole dataset lands in the
   sibling file;
3. `fs::rename('<path>.tmp', '<path>')` — same-filesystem rename is atomic;
   readers only ever see a complete file;
4. close the transaction (see probe finding 1).

`CODEC UNCOMPRESSED` keeps rewrites cheap in CPU; the file's bytes are the
backup unit, and a planner-scale dataset is far below the point where the
decompression cost matters. Startup reads the file in full into the
in-memory table.

Rejected alternatives:

- **Persistent DuckDB database file + per-write `CREATE TABLE AS` merge
  files**: the probe's finding 1 (DDL/`COPY` not committed through the
  transaction API) makes the file silently stale on commit — unacceptable
  for the durable record; the garbage-merge approach also grows a file per
  write.
- **In-memory Arrow buffer + raw `parquet` crate**: re-implements the query
  layer; same atomicity with more code and a 129-crate dependency family.

## Consequences

- Writes are O(dataset size): one full file rewrite per mutation. At the
  planner's scale (hundreds–low thousands of tasks) this is a few ms; the
  contract suite exercises it. When the dataset outgrows that budget, a new
  ADR revisits the strategy (batched compaction / row groups / partitioned
  files) — the `TaskStore` trait boundary keeps that swap local.
- The in-memory table is the process truth; the file is a snapshot. A crash
  between the rename and the transaction close can leave memory ahead of the
  file by at most the mutations of the in-flight transaction — the file is
  never corrupt, and the process is about to die anyway.
- A `.tmp` sibling file can remain after a crash; `DuckDbStore::new`
  ignores it (it is not the record).
- Because the driver's `COPY` omits compression options, the file is
  uncompressed; `CODEC UNCOMPRESSED` is the documented, stable spelling.
