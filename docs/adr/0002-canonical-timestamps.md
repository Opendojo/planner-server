# ADR-0002: Canonical RFC 3339 UTC strings for timestamps in storage

- Status: accepted
- Date: 2026-04-30
- Deciders: S. Barbieri

## Context

`Task` carries four timestamps (`created_at`, `updated_at`, `completed_at`,
`due`). The wire contract is fixed (AGENTS.md §8): RFC 3339, `Z` suffix, UTC.
Storage backends must persist timestamps such that (a) every value round-trips
**losslessly** through any backend, and (b) backends can compare/order them in
SQL without per-backend driver types. Candidates:

- **Fixed-precision epoch integers** (e.g. `BIGINT` milliseconds): simple, but
  truncates the nanosecond precision `chrono` holds (and `created_at`
  tie-breaking relies on the finest resolution available); fractional-second
  reconstruction in every backend is error-prone.
- **Driver timestamp types** (`TIMESTAMP`/`timestamptz`, parquet `NA`): the
  DuckDB and PostgreSQL drivers type these differently (precision, tz
  handling, serde shapes), so the "one column schema" rule
  (`src/store/schema.rs`) would have to fork per backend.

## Decision

All timestamps are stored as **canonical RFC 3339 strings**: `YYYY-MM-DDTHH:MM:SS` +
fractional seconds with **minimal digits** (zero fraction → none; non-zero →
all 9 digits, zero-padded) + `Z`. One `VARCHAR`/`text` column in every
backend. Canonicalization lives in exactly one place,
`src/store/mapping.rs` (`to_canonical` / `from_canonical`), so the wire form
(AGENTS.md §8), the storage form, and the in-memory `chrono` form all derive
from the same rule.

Canonical strings keep lexicographic order identical to chronological order
(fixed width, fixed suffix), so backends may sort/compare timestamps with
plain string comparison.

## Consequences

- Round-trip fidelity is total: the domain's `Rfc3339Z` (minimal fraction)
  expands to 9 digits for storage and contracts back to minimal on read.
- String comparison in SQL must be the backend's byte-wise collation (the
  default in both committed backends); a locale-aware collation would break
  ordering.
- `due` is stored the same way (it is a full instant on the wire; date-only
  inputs are normalized to midnight UTC by the domain).
- A later backend may still use driver timestamp types internally, but it
  must expose this wire format through the mapping layer — the contract
  suite's round-trip tests pin that behavior.
