# ADR-0020: Keep chrono for v1 despite RUSTSEC-2026-0543

- Status: accepted
- Date: 2026-12-06
- Deciders: S. Barbieri

## Context

`cargo audit` reports **RUSTSEC-2026-0543**: the `chrono` crate is
unmaintained; all versions are affected and there is no patched release. The
advisory is type **INFO**, not a vulnerability, and suggests `jiff` or `time`
as alternatives.

In this repository chrono is used only behind the pure domain time seam
(`domain/time.rs`), plus `domain/task.rs` patches, `domain/validate.rs` and
`store/mapping.rs`. That seam carries locked behavior: canonical RFC 3339 `Z`
timestamps with lossless fractional seconds (ADR-0002, AGENTS.md §16#16) and
lexicographic canonical ordering in Parquet. Replacing it would touch the
domain dependency rule, storage mapping, the wire contract, and most timestamp
tests.

## Decision

Keep **chrono 0.4.45** for v1 and explicitly ignore RUSTSEC-2026-0543 in
`deny.toml` and in the CI `cargo audit` step. Record the ignore with this
rationale and review trigger so it is not mistaken for an oversight.

The separate RUSTSEC-2025-0134 (`rustls-pemfile` unmaintained) is **not**
ignored: it was resolved by removing the crate and decoding PEM through
`rustls-pki-types::pem::PemObject`, which was already in the dependency tree.

## Consequences

- The audit gate stays meaningful: only this one documented INFO advisory is
  suppressed; real vulnerabilities still fail CI.
- Review trigger: a security advisory against chrono, or a need for a feature
  chrono does not provide. At that point migrate to `jiff` or `time` with a new
  ADR, updating ADR-0002 and the timestamp tests in the same PR.
- Re-verify the ignore at each minor release; remove it if upstream status
  changes.
