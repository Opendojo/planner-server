# ADR-0014: Rate-limit defaults

- Status: accepted
- Date: 2026-12-06
- Deciders: S. Barbieri

## Context

AGENTS.md §11 requires per-key rate limiting; §16#8 proposed a token bucket at
50 rps / burst 100. A small team-internal service needs enough headroom for
bursty UI and CI traffic without making abuse cheap.

## Decision

Keep the token bucket implemented in `api::rate_limit` with **50 requests per
second sustained and a burst capacity of 100**, configurable via
`PLANNER_RATE_LIMIT_RPS` / `PLANNER_RATE_LIMIT_BURST`. Excess requests get
`429` plus `Retry-After`, and are audited as `rate-limited`.

## Consequences

- Defaults are locked; changing them is a behavior change requiring a
  CHANGELOG entry and tests, not an ADR unless the algorithm changes.
- The limiter is keyed by the authenticated identity, so anonymous calls do
  not consume another caller's tokens (middleware order fixed in G5c).
