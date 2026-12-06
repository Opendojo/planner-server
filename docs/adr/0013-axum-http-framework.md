# ADR-0013: axum as the HTTP framework

- Status: accepted
- Date: 2026-12-06
- Deciders: S. Barbieri

## Context

AGENTS.md §16#2 left the HTTP framework open (proposed axum). The server
needs a Rust-native framework with strong async/tokio integration, typed
extractors for strict request deserialization, middleware for auth / rate
limiting / audit, and first-class OpenAPI support through utoipa 5
(ADR-0009).

## Decision

Use **axum 0.8** on tokio/hyper/tower. The router is assembled in
`api::router`; cross-cutting concerns are axum middleware; OpenAPI is generated
from `#[utoipa::path]` annotations on the handlers.

## Consequences

- The dependency set stays within the Rust async ecosystem already chosen for
  storage and TLS; no second HTTP stack is introduced.
- Handler signatures use axum extractors (`State`, `Path`, `FromRequest`), so
  validation and error mapping are type-checked at the boundary.
- Replacing the framework is a public-contract rewrite and needs a new ADR.
