# ADR-0019: v1 backend scope

- Status: accepted
- Date: 2026-12-06
- Deciders: S. Barbieri

## Context

AGENTS.md §10 planned DuckDB + Parquet as the default backend and a
PostgreSQL cargo feature (stub). The v1 finish plan needed a firm scope so the
release is not blocked by a second storage implementation.

## Decision

Ship **DuckDB + Parquet only** in v1. The `postgres` feature and `PgStore`
remain a stub that fails fast with a clean error; `PLANNER_DSN` still parses
`postgres://…` only when the feature is built. Adding a real backend later
requires its own ADR, driver justification (AGENTS.md §13), and a contract
suite run.

## Consequences

- The backend contract suite runs against DuckDB in CI; the PostgreSQL branch
  stays compile-checked but behaviorally unimplemented.
- Backups remain a copy of the Parquet file plus `audit.jsonl` (README runbook).
- Candidate backends (sqlite, §16#19) are tracked, not pre-built.
