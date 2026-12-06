# ADR-0017: E2E test layer

- Status: accepted
- Date: 2026-12-06
- Deciders: S. Barbieri

## Context

AGENTS.md §12 listed an e2e layer (binary over a real port) as "confirm".
In-process router tests cannot catch composition, listener, TLS, or CLI
regressions — all of which bit G5.

## Decision

Include **`tests/e2e.rs`**: spawn the compiled binary on real loopback ports,
generate keys through the CLI, and drive both plaintext HTTP and TLS with raw
sockets / a rustls client. No new HTTP client crate is introduced.

## Consequences

- E2E tests are slightly slower (~1s) and use ephemeral ports; they must clean
  up child processes on panic via a guard.
- Any change to CLI flags, config env names, or listener behavior must keep
  these tests green.
