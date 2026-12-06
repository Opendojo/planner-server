#!/usr/bin/env bash
# Fast local mirror of .github/workflows/ci.yml (AGENTS.md §5).
# Default: run every gate. --cargo-only: skip the three gates that require
# separately installed CLI tools (cargo-audit, cargo-deny, cargo-llvm-cov).
set -euo pipefail

cd "$(dirname "$0")/.."

cargo_only=0
case "${1:-}" in
    "")
        ;;
    --cargo-only)
        cargo_only=1
        ;;
    -h | --help)
        printf 'Usage: %s [--cargo-only]\n' "$0"
        printf '  (no args)     run all CI gates locally\n'
        printf '  --cargo-only  skip cargo-audit, cargo-deny and cargo-llvm-cov\n'
        exit 0
        ;;
    *)
        printf 'unknown option: %s\n' "$1" >&2
        exit 2
        ;;
esac

run() {
    printf '\n==> %s\n' "$*"
    "$@"
}

if ((!cargo_only)); then
    for tool in cargo-audit cargo-deny cargo-llvm-cov; do
        if ! command -v "$tool" >/dev/null 2>&1; then
            printf '%s is not installed. Install with e.g.\n' "$tool" >&2
            printf '  cargo binstall cargo-audit cargo-deny cargo-llvm-cov\n' >&2
            printf 'or use --cargo-only to skip the supply-chain/coverage gates.\n' >&2
            exit 1
        fi
    done
fi

run cargo fmt --all --check
run cargo clippy --all-targets --all-features -- -D warnings
run cargo test --all-features
run cargo doc --no-deps --all-features
run cargo run -- openapi
if ! git diff --exit-code -- openapi/planner.openapi.yaml; then
    printf 'OpenAPI drift: run `cargo run -- openapi` and commit the result.\n' >&2
    exit 1
fi

if ((cargo_only)); then
    printf '\nSkipped cargo-audit / cargo-deny / cargo-llvm-cov (--cargo-only).\n' >&2
    exit 0
fi

run cargo audit --ignore RUSTSEC-2026-0543
run cargo deny check
run cargo llvm-cov --no-report --all-features
run bash script/coverage-check.sh

printf '\nAll CI gates passed locally.\n'
