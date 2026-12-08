# ADR-0022: Offline text search for task lists

- Status: accepted
- Date: 2026-12-09
- Deciders: S. Barbieri

## Context

ADR-0021 deliberately deferred text search. Clients need two levels:
a narrow, case-insensitive substring test on one text column, and a broad
multi-term search across the free-form text of a task. DuckDB's `fts`
extension would give BM25 ranking, but it autoloads from the network on first
use and its index is not updated by our whole-file rewrite unless rebuilt or
maintained with triggers. The planner runs locally and in a container and
must keep working offline, with no extra downloadable artifact.

## Decision

Implement text search with plain, parameterized DuckDB SQL — no extension:

- `filter[field][contains]=term` on `title`, `description`, `assignee`,
  `reason` and `estimated_duration`: case-insensitive substring match using
  `strpos(lower(column), lower(?)) > 0`. Wildcards in the term are literal.
- `q=term1 term2 …`: offline token search over `title`, `description`,
  `assignee` and `reason`. Tokens are split on whitespace, lowercased, and
  each token must match at least one of those fields (AND across tokens).
  A token match is the same case-insensitive substring test, so punctuation
  in stored text does not need tokenization rules.
- Relevance score = the number of (token, field) matches. With `q`, the
  default ordering is `score DESC, id ASC`; an explicit `sort` is used first
  and `score DESC` becomes its tie-break before `id`. `sort=score` is only
  accepted when `q` is present.
- Caps: 256 characters for `q`, at most 10 tokens of at most 64 characters
  each; longer input is `400`. Empty `q` is `400`.
- `q` combines with the ADR-0021 filters via AND; `meta.total` counts the
  full matching set, and every value is bound as a SQL parameter.

## Consequences

- No dependency, network access, extension install, index DDL or migration;
  the Docker image and offline local runs behave identically.
- Search is substring-based, not linguistic: stemming, stopwords, accent
  folding and phrase operators are out of scope. Term frequency affects the
  score only through the number of matched fields, as defined above.
- A future real full-text engine can replace the `q` implementation behind
  the same query contract with a new ADR and contract-suite coverage.
- This is a user-visible feature: README §API, AGENTS.md §9, the OpenAPI
  artifact, a dated changelog entry and a minor version bump ship in the
  same PR.
