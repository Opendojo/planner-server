# ADR-0012: Changelog with versioned, dated sections instead of categories

- Status: accepted
- Date: 2026-12-06
- Deciders: S. Barbieri

## Context

AGENTS.md §14 required [Keep a Changelog](https://keepachangelog.com/en/1.1.0/)
v1.1.0: an `## [Unreleased]` heading with fixed `### Added` / `### Changed` /
… categories. That shape sorts changes by *kind*, which loses the concrete
date and forces agents to decide whether a decision, a docs sync, or an API
wiring change is "Added" or "Changed". The repository's git history already
has precise, human-readable commit dates and titles (for example
`2026-12-06T11:46 api: wire task CRUD through the store`), so the same
information can be presented as a chronological record with a one-line
synthetic title per date.

This changes a documented standard (AGENTS.md §8 keeps Keep a Changelog /
SemVer in the standards table), so §2.2 requires an ADR.

## Decision

- Replace the `## [Unreleased]` heading with **`## Pre-release`**. The current
  stream of not-yet-released changes lives there.
- Replace the fixed categories with chronological, **versioned** sections,
  newest first:

  ```
  ### [x.y.z] YYYY-MM-DD (HH:MM if needed) - one line synthetic title
  ```

  Pre-release sections use `0.0.x` development versions before the first
  release (earliest: `[0.0.1]`). After a release, post-release work uses a
  SemVer prerelease of the next version, e.g. `[0.1.1-prerelease.1]`, so it
  sorts after the released tag. `HH:MM` is used
  when several sections share a date or when the commit time adds useful
  precision; otherwise the date alone is enough. Dates and titles come from
  git history (commit timestamps and messages), not guesses.
- A section contains one or more bullets; bullets keep the existing imperative
  style and ADR citations. Nothing is deleted — corrections get a new dated
  section with the next `0.0.x` version.
- SemVer is unchanged. A **released** section bears the version from
  `Cargo.toml`; releasing renames `## Pre-release` to
  `## [X.Y.Z] - YYYY-MM-DD`, adds a fresh empty `## Pre-release` above it,
  bumps `Cargo.toml`, and tags `vX.Y.Z` (pre-1.0 rules unchanged).
- AGENTS.md §14/§15 and the CHANGELOG preamble are updated in the same PR.
  The build plan that tracked the rollout is archived in `docs/history/`.

## Consequences

- Every user-visible change must date its entry from `git log` (or the current
  date for uncommitted work); agents must not invent an ordering by category.
- Readers get a timeline of what landed, when, and under which development
  version; "what changed in G4" becomes
  `### [0.0.9] 2026-12-06 11:46 - Wire task CRUD through the store`.
- Tooling that assumes the Keep a Changelog category layout needs adjustment;
  no such tooling is configured today.
- Revisiting Keep a Changelog later needs a new ADR and a CHANGELOG migration.
