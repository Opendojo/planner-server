# ADR-0016: Observability

- Status: accepted
- Date: 2026-12-06
- Deciders: S. Barbieri

## Context

AGENTS.md §16#12 proposed `tracing` to structured stdout with OTLP later.
The server is deployed as a single binary behind a proxy; external log
infrastructure is not part of v1. Secrets must never reach logs (§11).

## Decision

Use **`tracing` + `tracing-subscriber`** with an `EnvFilter` from `RUST_LOG`,
writing structured events to stdout through a redacting writer
(`api::redaction`). OTLP / remote collectors are deferred, not part of v1.

## Consequences

- Operators get parseable logs without deploying an agent; log rotation is the
  platform's responsibility.
- The audit trail remains a separate append-only file (`docs/audit.md`); it is
  never confused with the ops log.
- Adding an OTLP exporter later needs a new ADR and a secret-handling review.
