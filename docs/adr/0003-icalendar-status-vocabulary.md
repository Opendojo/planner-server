# ADR-0003: Task status vocabulary from iCalendar (RFC 5545 + RFC 10051)

- Status: accepted (reconstructed 2026-12-02 — original document lost)
- Date: unknown (original era: scaffold → G1)
- Deciders: S. Barbieri

## Context

Every task needs a lifecycle: a coarse `status` and a machine-facing
`substate`. The obvious choice is an ad-hoc enum; the alternative is to
**derive the vocabulary from iCalendar `VTODO`** (RFC 5545) as redefined for
task semantics by **RFC 10051** ("Task Extensions to iCalendar"):

- RFC 5545 provides `PENDING`, `IN-PROCESS`, `COMPLETED`, `CANCELLED` with
  established semantics; RFC 10051 §11.2 redefines them and adds `FAILED`,
  the `SUBSTATE` property (`OK` / `ERROR` / `SUSPENDED`), and the `REASON`
  property.
- Deriving the vocabulary costs nothing internally and buys **interop**: a
  future VTODO import/export maps 1:1, and case-insensitive text comparison
  is the RFC 5545 rule for `STATUS`.

Three planner-specific values are needed that no calendar standard covers:
`NEEDS-ACTION` (waiting on someone or something else), `CHECKED` and the
terminal `ACTED` (an external actor acted on the completed task).

## Decision

- The status set is the eight values of AGENTS.md §7: `PENDING` (default),
  `IN-PROCESS`, `COMPLETED`, `CANCELLED`, `FAILED` (5545 / 10051) plus the
  planner extensions `NEEDS-ACTION`, `CHECKED`, `ACTED`. Comparison is
  **case-insensitive**; the canonical wire form is upper-case.
- `substate` ∈ { `OK` (default), `ERROR`, `SUSPENDED` } per RFC 10051;
  `ERROR` / `SUSPENDED` SHOULD carry `reason`.
- The transition graph is the §7 table: `PENDING → NEEDS-ACTION →
  IN-PROCESS → COMPLETED → CHECKED → ACTED`; `PENDING → CANCELLED`;
  `NEEDS-ACTION → CANCELLED`; `IN-PROCESS → FAILED | CANCELLED`;
  `COMPLETED → IN-PROCESS` (reopen); `FAILED → NEEDS-ACTION` (retry). **Only
  these edges are legal**; `ACTED` is terminal; entering `COMPLETED` /
  `FAILED` stamps `completed_at`.
- The API layer (G4) validates every transition and answers an illegal edge
  with `409`; a task may be created in any status except the terminal
  `ACTED` (§16 #17).

## Consequences

- Adding a status value requires, in one PR: `domain/status.rs` + transition
  tests + the OpenAPI enum + AGENTS.md §7 + README + storage `CHECK`
  constraints (AGENTS.md §7).
- G3 consumed the vocabulary and the proposed graph as-is (DuckDB `CHECK`
  constraints, contract-suite round-trips). The **vocabulary** is locked by
  this ADR; the final confirmation of the complete graph remains
  AGENTS.md §16 #3 (open) — it only changes edge rules, never the set.
- VTODO interop maps the five standard values directly and flags
  `NEEDS-ACTION` / `CHECKED` / `ACTED` as non-standard on export.

## Provenance (reconstruction)

This ADR was **reconstructed on 2026-12-02**; the original document was lost
with the wiped worktree and no copy survives. The strongest evidence that
number 0003 was assigned to this topic is the scaffold-era AGENTS.md, whose
§14 changelog-style example already cited "(ADR-0003)". The content is
re-derived from AGENTS.md §7/§8, the CHANGELOG G1 entry ("iCalendar-derived
status/substate vocabulary (RFC 5545 / RFC 10051) and transition graph"),
and `src/domain/status.rs`.
