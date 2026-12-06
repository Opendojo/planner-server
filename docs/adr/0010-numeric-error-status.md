# ADR-0010: Numeric `status` in JSON:API error objects

- Status: accepted
- Date: 2026-12-06
- Deciders: S. Barbieri

## Context

AGENTS.md §8 makes JSON:API 1.1 and RFC 9457 normative for error bodies.
JSON:API v1.1 defines the error object's `status` member as a **string**
(the HTTP status code as text), while RFC 9457 uses a **number**. The G4
implementation already emits a number (`src/api/jsonapi.rs::error_body`) and
the wire tests pin that shape (`tests/api.rs`, `src/api/error.rs`). Numeric
statuses are also the prevailing practice in recent JSON/HTTP APIs, including
many self-described JSON:API services: clients naturally compare an integer
against a status enum, and code generators model it as such.

This is a deliberate deviation from one JSON:API v1.1 member type. AGENTS.md
§2.2 requires an ADR for any deviation, so the choice needs recording before
the OpenAPI contract (G4 follow-up) describes it to clients.

## Decision

Keep `status` as a **JSON number** in every JSON:API error object (for
example `401`, `412`, `500`). The other error members keep their JSON:API /
RFC 9457 shapes: `type` is a URI, `title` and `detail` are strings, and the
`instance` member is added as a string URI (additive, so no client breaks).

This is the **only** deliberate deviation from JSON:API v1.1 in the error
model. The `errors` envelope, media type, resource envelopes, and all other
contract rules stay JSON:API-first. AGENTS.md §8/§9, the README error example,
and the generated OpenAPI schema must all describe the numeric member.

## Consequences

- Clients read `errors[0].status` as an integer; generated clients get an
  integer field. A string-reading client must be fixed before consuming v1.
- The deviation is narrow and documented: changing it later is a breaking API
  contract change and needs a new ADR plus a versioned endpoint (AGENTS.md §9).
- Adding `instance` is backward-compatible and satisfies the RFC 9457 member
  list without changing the JSON:API envelope.
- G4.5 adds tests for the numeric `status` and the `instance` member, then
  publishes both in `openapi/planner.openapi.yaml`.
