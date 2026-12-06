# Contributing to planner-server

Thank you for getting here! **planner-server** is a standards-first HTTP
API server for planned tasks (JSON:API 1.1, DuckDB + Parquet storage).
We are happy for help in **any** shape: bug reports, documentation,
code, tests, and reviews all move the project forward.

## Table of contents

- [Ways to contribute](#ways-to-contribute)
- [Key resources](#key-resources)
- [Getting set up](#getting-set-up)
- [How we work: test-driven development](#how-we-work-test-driven-development)
- [Code style](#code-style)
- [Making and submitting a pull request](#making-and-submitting-a-pull-request)
- [How your contribution will be reviewed](#how-your-contribution-will-be-reviewed)
- [License](#license)
- [Code of conduct](#code-of-conduct)
- [Who is involved / where to ask for help](#who-is-involved--where-to-ask-for-help)

## Ways to contribute

1. **Report bugs and ask questions** — open an
   [issue](https://github.com/Opendojo/planner-server/issues). Anything
   user-visible starts as an issue; include what you expected, what
   happened, and the smallest reproduction you have.
2. **Improve documentation** — the README, `AGENTS.md`, the ADRs, and
   rustdoc are all fair game; doc fixes need no feature branch ceremony.
3. **Write code** — pick up a task from [TASKS.md](TASKS.md) (the build
   plan) or propose your own in an issue first. Code changes follow the
   [TDD process](#how-we-work-test-driven-development) below.
4. **Review** — reading a PR and asking questions is a real contribution.

## Key resources

| Resource | What it is |
|---|---|
| [README.md](README.md) | what the project is, how to run it, standards, security |
| [AGENTS.md](AGENTS.md) | **the binding rules**: architecture, standards, gates, process — read this before coding |
| [TASKS.md](TASKS.md) | the build plan (G1–G5) with status; unclaimed work lives here |
| [docs/adr/](docs/adr/) | architecture decision records — decisions are written down *before* code |
| [docs/audit.md](docs/audit.md) | the audit-log line format |
| [tests/backend_contract.rs](tests/backend_contract.rs) | the backend contract suite — the safety net for the storage layer |

## Getting set up

**Prerequisites:** [rustup](https://rustup.rs) — that's it. The toolchain
is pinned to Rust **1.99** in `rust-toolchain.toml`; rustup picks it up
automatically on the first `cargo` command. No database, no front-end, no
external services: the default storage is an embedded DuckDB over a Parquet
file.

```sh
git clone https://github.com/Opendojo/planner-server
cd planner-server
cargo build          # build
cargo test           # run everything (unit + integration + contract)
```

**Run it locally:**

```sh
cargo run -- keys generate --name=dev    # prints your API key once; stored 0600
cargo run                                # serves on 127.0.0.1:8080
```

Data lands in `data/` (git-ignored) and API keys in `config/keys.json`
(0600, git-ignored). All configuration is via `PLANNER_*` environment
variables — see the README's Deployment section. All tests are offline and
deterministic (temp dirs, injected clock); `cargo test` needs no network.

Useful commands (full table: AGENTS.md §5):

```sh
cargo fmt --check                             # formatting
cargo clippy --all-targets -- -D warnings     # lints (pedantic)
cargo doc --no-deps                           # rustdoc must build warning-free
```

## How we work: test-driven development

**Red → green → refactor, in one PR** (AGENTS.md §2, §12). For every new
behaviour or bug fix: write the failing test *first*, then the minimal code
that passes, then refactor. Both land together — a PR without the tests
that pin the behaviour is not mergeable, no matter how good the code reads.

Where tests live:

- **unit** — `#[cfg(test)]` inside each module (domain rules, transitions,
  parsing, validation)
- **contract** — `tests/backend_contract.rs`, one suite run against every
  storage backend; a failing contract is a blocking failure
- **integration** — `tests/api.rs`, the full router against a real DuckDB
  in a temp dir; asserts wire-level facts (media types, `ETag`/`If-Match`,
  status codes, error shapes)

## Code style

- `rustfmt` defaults — run `cargo fmt` before pushing.
- `clippy` with `pedantic` and `-D warnings` — no warnings, ever.
- **No `unwrap()` / `expect()` / `panic!` in library code** — return
  `Result` with a `thiserror` error enum; client-safe messages only.
- **Small files**: one primary type/concern per file, aiming ≤ 200 lines.
  If a file grows into a grab-bag, split it.
- **rustdoc on every `pub` item**; `cargo doc` must build warning-free.
- **Module dependencies are one-way** (`main → {api, store, config}`,
  `api → {domain, store}`, `store → domain`, `config → ∅`, `domain → std`
  only) — no cycles; `domain` stays pure (no I/O, no tokio).
- **Dependencies:** every addition needs a one-paragraph justification in
  the PR (what it replaces, maintenance status, size) — AGENTS.md §13.

## Making and submitting a pull request

Branch off `main`, keep the PR **single-purpose** (one behaviour, one
standard, one fix), and make sure:

- [ ] the new/changed behaviour is covered by tests **written first**
- [ ] `cargo fmt --check`, `clippy -D warnings`, `cargo test`, and
      `cargo doc` all pass locally
- [ ] the PR description says: **what** changed, **why**, which issue /
      TASKS item it closes, and which tests pin it
- [ ] `CHANGELOG.md` `## Pre-release` has a versioned dated section
      (`### [x.y.z] YYYY-MM-DD …`) — or the PR says "no changelog entry
      (reason)" (pure refactors / test-only / doc-internal)
- [ ] if a standard, contract, or architecture decision changed: the ADR is
      in `docs/adr/` **and** AGENTS.md + README are updated in the same PR
- [ ] if the API surface changed: `openapi/` is regenerated (no drift)
- [ ] if an endpoint is new/changed: the AGENTS.md §11 security checklist
      is applied (auth, validation, rate limit, audit, safe errors)

## How your contribution will be reviewed

A maintainer reviews every PR. Review is a conversation, not a gate:
expect discussion in the PR thread, and be open to re-scoping a PR that
turned out to hide two decisions.

Before a PR can merge, **every CI gate** is green (AGENTS.md §5): format
check, clippy (`-D warnings`), tests, `cargo doc` build, OpenAPI drift, and
the dependency audit. Behaviour changes without their first-written tests,
or rule changes without their ADR + doc sync, are returned with the reason
— this is the project's quality invariant, not a personal note.

Maintainers: the workflow expects a repository secret named `CODECOV_TOKEN`
(**Settings → Secrets and variables → Actions → New repository secret**) for
the coverage badge. Pushes to `main` also deploy rustdoc to GitHub Pages;
enable **Settings → Pages → Source: GitHub Actions**. Pull requests run all
gates except the Codecov upload and the Pages deploy.

Thanks, in advance, for your patience and for reading the rules first.

## License

planner-server is licensed under the **GNU AGPL v3 (or later)** — see
[LICENSE](LICENSE) (ADR-0008). By submitting a contribution you agree that
your contribution is licensed under the same terms. No separate CLA is
required.

## Code of conduct

Be kind. Contribute and review **as if in the person's presence**; critique
the code, not the contributor. Disagreements stay in the PR/issue thread,
are judged on merit, and defer to the maintainer's final word on project
direction. Report conduct problems to the maintainer (below) rather than
escalating publicly.

## Who is involved / where to ask for help

The project is maintained by **S. Barbieri** (see the repository's
commits). The best way to reach the maintainer is to **open an issue** —
questions, "is this a bug?" reports, and "I'd like to work on X"
announcements all belong there. Small "this is blocking" notes in the
relevant PR/issue thread work too.

