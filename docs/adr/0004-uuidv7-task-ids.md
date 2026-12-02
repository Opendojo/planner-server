# ADR-0004: UUIDv7 (RFC 9562) for task identifiers

- Status: accepted (reconstructed 2026-12-02 — original document lost)
- Date: unknown (original era: scaffold → G1)
- Deciders: S. Barbieri

## Context

JSON:API requires a string `id` per resource; the natural choice is a UUID.
The version matters for two reasons: **ordering** (list endpoints sort by
creation; `created_at` tie-breaking wants a total order) and **generation**
(backfilled or concurrently written data must not collide).

- **v4** (random): unguessable, but carries no time — ordering must come
  from the `created_at` column and ties are arbitrary.
- **v7** (RFC 9562): millisecond timestamp prefix + random suffix —
  lexicographic order of the canonical form ≈ chronological creation order,
  zero coordination, and the common JSON:API id choice.

## Decision

- Task IDs are **UUIDv7** (`uuid::Uuid::now_v7()`), generated
  **server-side only** at creation. A client-supplied `id` member is
  rejected with `400` (AGENTS.md §8) — this prevents spoofing, collisions,
  and client-clock skew.
- **Wire form** (AGENTS.md §16 #15): the canonical **lower-case 36-character
  string** in JSON (serde_json is always "human-readable", even `to_vec`).
  The **16-byte** column mapping is a store-layer concern
  (`src/store/mapping.rs`) in the shared schema — `BLOB` in parquet, `uuid`
  in postgres — so backends stay in lockstep.
- The embedded timestamp makes IDs sortable; the id may serve as a cheap
  creation-time proxy, and `created_at` tie-breaking in list endpoints may
  fall back to id order.

## Consequences

- The `uuid` crate with v7 generation; no client can pin or predict an id.
- One representation seam: the domain holds `TaskId` (a UUID newtype), the
  wire is a string, storage is 16 bytes — every backend round-trips through
  the same mapping, pinned by `tests/backend_contract.rs`.
- IDs are opaque to clients (documentation says "treat as an opaque token");
  the time-ordering property is an implementation detail, not a contract.

## Provenance (reconstruction)

This ADR was **reconstructed on 2026-12-02**; the original document was lost
with the wiped worktree and no copy survives. The content is re-derived from
AGENTS.md §8 (UUID row: "v7; generated server-side only (v1 rejects client
IDs)"), §16 #15, the CHANGELOG G1 entry ("UUIDv7 (RFC 9562) ids"), and
`src/domain/id.rs`.
