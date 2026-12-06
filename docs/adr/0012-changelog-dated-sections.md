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

- Replace the `## [Unreleased]` heading and fixed categories with chronological
  release sections, newest first:

  ```
  ## Release [X.Y.Z] - YYYY-MM-DD

  ### [X.Y.Z] YYYY-MM-DD (HH:MM if needed) - one line synthetic title
  ```

  Every user-visible change is released in the same PR: bump `Cargo.toml` to
  `X.Y.Z` and create annotated tag `vX.Y.Z`. **There are no pre-release
  versions** — beta releases use plain SemVer. Early development used `0.0.x`
  before the first release; that history stays as-is. `HH:MM` is used when
  several sections share a date or when the commit time adds useful precision;
  otherwise the date alone is enough. Dates and titles come from git history,
  not guesses.
- A section contains one or more bullets; bullets keep the existing imperative
  style and ADR citations. Nothing is deleted — corrections get a new dated
  release section with the next version.
- SemVer is unchanged. The version in `Cargo.toml`, the CHANGELOG section, and
  the `vX.Y.Z` tag always match (pre-1.0 rules unchanged).
- AGENTS.md §14/§15 and the CHANGELOG preamble are updated in the same PR.
  The build plan that tracked the rollout is archived in `docs/history/`.

## Consequences

- Every user-visible change must date its entry from `git log` (or the current
  date for uncommitted work); agents must not invent an ordering by category.
- Readers get a timeline of what landed, when, and under which released
  version; "what changed in G4" becomes
  `### [0.0.9] 2026-12-06 11:46 - Wire task CRUD through the store`.
- Tooling that assumes the Keep a Changelog category layout needs adjustment;
  no such tooling is configured today.
- Revisiting Keep a Changelog later needs a new ADR and a CHANGELOG migration.
