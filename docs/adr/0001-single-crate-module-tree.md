# ADR-0001: Single Cargo package with a module tree

- Status: accepted (reconstructed 2026-12-02 — original document lost)
- Date: unknown (original era: scaffold, ≈ 2026-04)
- Deciders: S. Barbieri

## Context

`planner-server` is one service: a CLI binary that stores planned tasks and
serves them through a JSON:API / OpenAPI HTTP surface, built from a pure
domain core, a swappable storage layer, a configuration layer, and an API
layer. Two packaging shapes were on the table:

- **Multi-crate workspace** (`domain`, `store`, `api`, `config` as separate
  crates): the compiler then *enforces* the layer boundaries, but a
  four-crate graph for one small service means inter-crate versioning, four
  `Cargo.toml` files, and release ceremony without real gain at this size.
- **Single package** (lib + bin): one `Cargo.toml`, one build, `cargo test`
  covers every layer; the boundaries become **module dependency rules**
  (AGENTS.md §3) instead of crate boundaries.

One caveat decides the rest: the Rust compiler does **not** check intra-crate
module dependencies. A module that `use`s one of its own dependents compiles
fine, so the §3 graph is a **review-enforced convention** — with a workspace
split documented as the escape hatch if that discipline stops working.

## Decision

- One Cargo package, `planner-server`, exposing both a library (`src/lib.rs`:
  `pub mod domain, store, api, config`; integration tests import the library)
  and a binary (`src/main.rs`: CLI, config, TLS, wiring — no business logic).
- The module tree of AGENTS.md §3 with **strictly one-way** dependencies:
  `main → {api, store, config}` · `api → {domain, store}` · `store → domain`
  · `config → ∅` · `domain → {std, serde, thiserror, uuid, chrono}` only —
  **no tokio, no I/O, no network** in `domain`. No cycles; violations are
  flagged in PR review.
- Directory modules use the modern layout: `foo.rs` façade + `foo/`
  submodules; no `mod.rs` files; one primary type per file.

## Consequences

- One build, one lock file, one CI pipeline; every layer is testable with a
  single `cargo test`.
- The §3 graph is binding by review, not by compiler; if the codebase
  outgrows that discipline we split into a workspace via ADR (AGENTS.md §16
  process) — no layer's public API has to change shape to survive the split.
- `domain`'s purity is the strongest rule and the cheapest to verify (grep
  for `tokio` / `fs` / `env` in the module); the other edges are graded by
  the same convention.

## Provenance (reconstruction)

This ADR was **reconstructed on 2026-12-02**. The original document was lost
when the project worktree was wiped and the repository re-initialized; no
copy survives in git history, the Cline checkpoint objects, or any backup.
The decision itself was made and shipped, and this text re-derives it from:
the scaffold-era CHANGELOG entry ("Architecture decision: single Cargo
package with a module tree (`domain` / `store` / `api` / `config`)…"), the
scaffold-era AGENTS.md (preserved in git object `35e8d2a`, §3/§6), the current
AGENTS.md §3/§6, and the implemented repository layout.
