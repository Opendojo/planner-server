#!/usr/bin/env bash
# Enforce the per-module coverage targets locked in AGENTS.md §16#9
# (ADR-0015). Run after `cargo llvm-cov --no-report --all-features`.
set -euo pipefail

# `report` exports coverage collected by the earlier
# `cargo llvm-cov --no-report --all-features` step. There is no `export`
# subcommand in cargo-llvm-cov.
cargo llvm-cov report --lcov --output-path target/coverage.lcov

awk -F: '
  /^SF:/ {
    file = $2
    sub(/^.*src\//, "", file)
    split(file, parts, "/")
    dir = parts[1]
  }
  /^LF:/ { lines[dir] += $2 }
  /^LH:/ { hit[dir] += $2 }
  END {
    n = split("domain 90 store 80 api 70 config 80", target, " ")
    failed = 0
    for (i = 1; i <= n; i += 2) {
      d = target[i]; min = target[i + 1]
      if (lines[d] == 0) {
        printf "coverage: no data for %s\n", d
        failed = 1
        continue
      }
      pct = 100 * hit[d] / lines[d]
      printf "coverage %-8s %.1f%% (min %d%%)\n", d, pct, min
      if (pct + 0.0001 < min) failed = 1
    }
    exit failed
  }
' target/coverage.lcov
