# ADR-0015: Coverage thresholds

- Status: accepted
- Date: 2026-12-06
- Deciders: S. Barbieri

## Context

AGENTS.md §12 proposed coverage targets but left confirmation open (§16#9).
The pure domain and the storage contract carry the highest correctness risk;
the API layer is largely wire mapping, and config is simple parsing.

## Decision

Enforce **domain ≥ 90% · store ≥ 80% · api ≥ 70% · config ≥ 80%** line
coverage in CI via `cargo llvm-cov`, using `script/coverage-check.sh` to
aggregate LCOV data per module directory. A regression below any threshold
blocks the merge.

## Consequences

- Tests must keep the injected clock and tempdir seams so coverage runs stay
  deterministic and offline.
- Raising a threshold is allowed in any PR that meets the new bar; lowering it
  needs a new ADR.
