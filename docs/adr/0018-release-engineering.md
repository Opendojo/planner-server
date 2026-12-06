# ADR-0018: Release engineering defaults

- Status: accepted
- Date: 2026-12-06
- Deciders: S. Barbieri

## Context

AGENTS.md §16#10 (CI provider) and #14 (changelog release ceremony) were
locked in step 0. A single package with one binary needs one pipeline that
runs every merge gate and one repeatable release ritual.

## Decision

Use **GitHub Actions** with jobs for fmt, clippy, tests, `cargo doc`, OpenAPI
drift, `cargo audit`, `cargo deny`, and coverage (ADR-0015). Releases follow
AGENTS.md §14: add a `## Release [X.Y.Z] - YYYY-MM-DD` section, bump
`Cargo.toml`, tag `vX.Y.Z`; no pre-release versions (beta releases use plain
SemVer), and pre-1.0 new features increment the minor version.

## Consequences

- CI uses the pinned 1.100.1 toolchain from `rust-toolchain.toml`; a local gate
  failure reproduces in the pipeline.
- Tagging is a maintainer action after the CI run is green; the tag is the
  release artifact boundary.
- Switching provider or ceremony requires a new ADR.
