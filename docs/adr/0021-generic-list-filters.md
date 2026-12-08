# ADR-0021: Generic list filters and sorting

- Status: accepted
- Date: 2026-12-08
- Deciders: S. Barbieri

## Context

`GET /api/v1/tasks` originally supported only an exact `status` filter, an
exact `assignee` filter, and `sort=created_at|-created_at`. Real clients —
notably a local MCP/skill client — need caller-controlled time framing (tasks
due in a chosen window), tasks with no due date, and filtering/sorting on the
other stored values (`substate`, `priority`, timestamps, free-form text).

Adding one-off query parameters per field would produce an inconsistent
grammar and force another API change later. A relative-time vocabulary
(`next-week`, `overdue`) would put calendar semantics and a clock dependency
in the server.

## Decision

Adopt one closed, JSON:API-style query grammar for task lists:

- `filter[field]=value` (exact), `filter[field][in]=a,b` (OR within a field),
  `filter[field][gte]` / `filter[field][lt]` (half-open range), and
  `filter[field][none]=true` (`IS NULL`).
- Filters combine with **AND**; a null-presence filter cannot combine with a
  value filter on the same field. Repeated keys, unknown fields/operators,
  malformed values, inverted bounds and more than 20 filters are `400`.
- Filterable fields are whitelisted from `store/schema.rs`; `id` is not
  filterable (use `GET /tasks/{id}`). Ranges are limited to `priority`,
  `version` and the timestamp columns; `[none]` only to nullable columns.
  Text fields support exact/`in` only — `contains` and full-text search are
  deferred to a later ADR.
- Timestamp bounds must be RFC 3339 with a `Z` suffix (ADR-0002 / §16#16),
  normalized to the fixed-width canonical storage form so lexicographic
  comparison is chronological. No relative tokens and no server clock.
- `sort` is a comma-separated list of whitelisted fields, `-` meaning
  descending, at most three keys. Nullable fields sort `NULLS LAST` in both
  directions; an `id` tie-break (in the first key's direction) keeps pages
  stable. The default remains `created_at ASC, id ASC`.
- Legacy `status`, `assignee` and `sort=created_at|-created_at` remain
  supported aliases; mixing an alias with a generic filter on the same field
  is `400`. No Sunset header: nothing is deprecated (ADR-0011).
- Column names and operators come only from server-side enums; every value is
  bound as a SQL parameter.

## Consequences

- All filters truncate `meta.total` consistently: the same `WHERE` clause
  feeds `COUNT(*)` and the page query.
- The parsed query lives in `store/backend.rs` as typed `TaskQuery` data;
  `store/filter.rs` and `store/sort.rs` own the closed vocabularies, and
  `api/handlers/query.rs` owns strict wire parsing.
- The backend contract suite covers every operator, null and boundary case;
  adding a column to `schema.rs` does not automatically expose it — a field
  must be added to the filter/sort enums deliberately.
- `openapi/planner.openapi.yaml` is regenerated; the documented examples use
  literal brackets (`curl -g`) for consistency with `page[number]`.
- Owner/tenant authorization is unchanged: filters do not create per-user
  visibility rules.
