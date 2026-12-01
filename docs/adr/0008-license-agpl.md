# ADR-0008: AGPL-3.0-or-later project license

- Status: accepted
- Date: 2026-12-31
- Deciders: S. Barbieri

## Context

The project needs a settled license before soliciting external
contributions — the `CONTRIBUTING.md` guide and the issue/PR intake both
presuppose one. AGENTS.md §16#1 had left the choice open (proposed default:
MIT). A permissive license (MIT / Apache-2.0) would let anyone take the
server, embed its task-handling behaviour into a proprietary SaaS, and
re-serve the same product without giving anything back. For a
self-hostable service the maintainer chose strong copyleft: modified
servers that serve users over a network must share their modifications.

## Decision

License the whole repository under **AGPL-3.0-or-later** (SPDX:
`AGPL-3.0-or-later`). The full license text lives in `LICENSE` (GNU's
canonical copy, unmodified); `Cargo.toml` carries the SPDX identifier.
The `-or-later` marker keeps the standard AGPLv3 "any later version"
option open.

Contributors: by submitting a contribution you agree it is licensed under
the same terms (no separate CLA; see `CONTRIBUTING.md`, §License).

## Consequences

- Anyone may run, study, modify, and redistribute the server. A modified
  **network service** must offer source for the modified program
  (AGPL §13) — that is the intended copyleft effect.
- Linking a non-AGPL library into the binary makes the combined work
  AGPL-licensed; the AGPL flows *outward*, so all permissive-licensed
  dependencies remain usable. Any future dependency under an
  incompatible license needs its own ADR, and the dependency audit
  (AGENTS.md §5) stays mandatory.
- Commercial use of the unmodified program is free; proprietary
  derivatives are not. Dual licensing for customers who need other terms
  is left open (a business decision, not ADR territory until an offer
  exists).
- README, AGENTS.md, and `CONTRIBUTING.md` state the license; this ADR
  closes §16#1.