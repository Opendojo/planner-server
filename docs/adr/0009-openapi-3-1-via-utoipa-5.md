# ADR-0009: OpenAPI 3.1 via utoipa 5 for the machine-readable contract

- Status: accepted
- Date: 2026-12-31
- Deciders: S. Barbieri

## Context

AGENTS.md §8 mandates OpenAPI as the machine-readable contract: the document
lives in `openapi/planner.openapi.yaml`, is **generated from code**
(`cargo run -- openapi`), is served at `GET /api/v1/openapi.json`, and CI
fails on drift. The standard row read 3.2 (3.2.1) with the generator left as
"utoipa — TODO confirm". G4 (the API layer) needs both questions locked:

1. **Spec version.** 3.2 is new: third-party tooling (validators, linters,
   client generators, UI renderers) is still catching up, and utoipa only
   gained 3.2 support in 6.0 (September 2026, about two months old at the
   time of this decision). 3.1 (v3.1.0, March 2024; JSON Schema 2020-12
   based) has the ecosystem maturity. The planned surface (~5 routes: tasks
   CRUD, health, openapi; simple object schemas; one Bearer security scheme;
   query parameters; page pagination) uses no 3.2-only features, so this is
   a tooling-maturity choice, not an expressiveness one. Maintainer's
   guiding principle: prefer the older, well-tested spec over the newest
   protocol.
2. **Generator.** The standard requires code-generated output. Candidates:
   - **utoipa 5** — the de-facto Rust OpenAPI generator: ~10M
     downloads/month, ~3,000 dependent crates, 98 contributors, an active
     5.x line (5.3.1 Jan 2025 → 5.5.0 May 2026). Framework-agnostic core
     (`#[utoipa::path]`, `ToSchema`, `OpenApi`); `yaml` feature
     (serde_norway) for the committed YAML.
   - **rustapi-openapi 0.2.3** (maintainer's proposal) — 3.1, but a
     documentation component **of the RustAPI framework** (its own docs:
     "used internally by rustapi-rs to provide the `.docs()` method"):
     ~78 downloads/month, 10 dependent crates (8 its own siblings),
     2 contributors, 0.x churn (52 releases in a year), codegen tied to
     RustAPI route macros (off-label for an axum app), no YAML output. It
     fails the same "well-tested, existing foundation" test, from the other
     side.
   - **Hand-maintained document** (raw serde/serde_yml) — violates the
     "generated from code" standard and carries the highest drift risk.

## Decision

- The standard is **OpenAPI 3.1** (v3.1.0). AGENTS.md §1/§8/§13/§16 and the
  README standards are updated in the same PR.
- The document is generated with **utoipa 5** (`features = ["yaml"]`),
  **core only**: `#[utoipa::path]` with explicit params, `ToSchema` on the
  wire types, `OpenApi` derive. We deliberately skip the `utoipa-axum`
  binding (five releases in 22 months; 0.3.0 targets utoipa 6) — with ~5
  routes it buys little.
- JSON:API specifics (custom `application/vnd.api+json` content types, the
  `errors` member) are expressed with utoipa 5's response content types;
  whatever is not expressible is assembled from utoipa's openapi 3.1 types
  at runtime — still code-generated, never hand-maintained YAML.
- The `openapi` CLI subcommand writes `openapi/planner.openapi.yaml`; the CI
  drift gate is unchanged. YAML byte-stability (deterministic key/path
  ordering for the drift diff) is verified in G4.
- The decision is framework-agnostic; the HTTP framework question (AGENTS
  §16 #2, proposed axum) is tracked separately.

## Consequences

- `Cargo.toml` gains `utoipa = { version = "5.5", features = ["yaml"] }`
  (the §13 one-paragraph justification lands with the G4 code: replaces
  hand-rolled spec serialization; utoipa-gen + serde_norway + indexmap;
  the most-maintained OpenAPI library in the Rust ecosystem).
- OpenAPI 3.1 models everything we need cleanly: `type` arrays for nullable
  fields, `oneOf` for the status vocabulary, JSON Schema 2020-12 for the
  tri-state patch members.
- Revisiting 3.2 later (tooling maturity, a needed feature) requires a new
  ADR — it is a public contract change.
