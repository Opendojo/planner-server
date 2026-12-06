# ADR-0011: Standards profile — JSON:API 1.1 plus current wire practice

- Status: accepted
- Date: 2026-12-06
- Deciders: S. Barbieri

## Context

AGENTS.md §8 lists a wide standards baseline. Some entries are binding wire
rules (JSON, HTTP preconditions, Bearer keys, UUIDv7, RFC 3339, TLS 1.3,
OpenAPI 3.1); others are better read as background or future options rather
than features v1 promises:

- **RFC 6902 / RFC 7386** describe JSON Patch and JSON Merge Patch as
  alternative `PATCH` bodies. The implemented `PATCH` route takes a JSON:API
  envelope; no patch-format parser exists, and adding two more body grammars
  would widen the contract and the test surface for little benefit.
- **RFC 8594** `Sunset` / `Deprecation` only makes sense once a version is
  actually deprecated. v1 is the first version, so there is nothing to sunset.
- The standards table's wording previously read as if every listed document
  were already implemented, which overstated the contract and invited drift
  between the code, the README, and the generated OpenAPI document.

The maintainer's direction: keep what is actually done in mainstream
JSON/HTTP exchange in recent years, avoid unnecessary deviations, and adapt
the documentation to describe the contract honestly.

## Decision

Define a **v1 standards profile**:

1. **Binding contract:** JSON:API 1.1 resource envelope and `errors` member,
   the `application/vnd.api+json` media type on task payloads, strict
   `deny_unknown_fields` on request bodies (unknown fields → `400`),
   `page[number]` / `page[size]` pagination, HTTP `ETag` / `If-Match`,
   Bearer authentication (RFC 6749/6750) with hashed keys (RFC 8725),
   UUIDv7 task ids, RFC 3339 UTC times (ADR-0002/0004), TLS 1.3 (RFC 8446),
   and an OpenAPI 3.1 document generated from code (ADR-0009).
2. **Problem-detail members** (`type`, `title`, `status`, `detail`,
   `instance`, RFC 9457) live inside the JSON:API `errors` object. `status`
   is a JSON number (ADR-0010).
3. **PATCH in v1 accepts only the JSON:API envelope.** RFC 6902 / RFC 7386
   remain listed in the standards tables as *reference — not accepted in v1*;
   other patch media types are rejected rather than silently parsed.
4. **Sunset / Deprecation headers** are emitted only when a version is
   actually deprecated. No v1 version is deprecated.
5. Standards rows describing unimplemented options are annotated in
   AGENTS.md §8 and the README with their status, not deleted, so the
   vocabulary stays traceable. The generated OpenAPI document is the only
   machine-readable contract; `openapi/planner.openapi.yaml` is its
   drift-checked artifact, not a hand-maintained source.

## Consequences

- The docs stop promising patch formats and deprecation headers that the
  server does not implement; the OpenAPI contract can describe the real route
  surface in the G4 follow-up.
- Implementing JSON Patch / Merge Patch, or deprecating `/api/v1`, needs a new
  ADR and a contract change first.
- No runtime behavior changes in this ADR — only documentation and the
  decisions it records. The media type, strict request envelopes, and
  `instance` member land test-first in the G4.5 follow-up.
