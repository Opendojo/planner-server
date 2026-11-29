# Changelog

All notable changes to this project are documented in this file, following
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) (v1.1.0). Version
numbers follow [Semantic Versioning](https://semver.org/) (2.0.0) and MUST
match `version` in `Cargo.toml`. Dates are RFC 3339 (`YYYY-MM-DD`).

Binding maintenance rules: [AGENTS.md §14](AGENTS.md#14-changelog).
No dated sections yet — the first release creates the first dated entry.

## [Unreleased]

### Added

- Initial scaffold: `planner-server` Cargo package (Rust 1.99,
  `edition = "2024"`) with a hello-world binary.
- Project documentation: `README.md` (installation, usage, standards,
  security) and `AGENTS.md` (binding rules: module-tree architecture,
  standards baseline, TDD policy, open decisions).
- Standards baseline: JSON:API 1.1, OpenAPI 3.2, iCalendar `VTODO` task
  status (RFC 5545 as extended by RFC 10051), UUIDv7 (RFC 9562), problem
  details (RFC 9457), TLS 1.3 (RFC 8446), Bearer API keys
  (RFC 6749/6750/8725).
- Architecture decision: single Cargo package with a module tree
  (`domain` / `store` / `api` / `config`); DuckDB + Parquet default
  storage, swappable to PostgreSQL by configuration.
- This changelog, maintained per Keep a Changelog.
