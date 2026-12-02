#!/usr/bin/env bash
# Working-tree integrity snapshot (session hygiene — AGENTS.md).
#
# Prints the SHA-256 of every file in the tree — one `hash  path` line
# per file, stably sorted — excluding .git/ and target/. Run it at session
# start and session end, then diff the two outputs to see exactly which
# files changed.
#
# The pipeline is NUL-delimited internally, so filenames with spaces and
# other special characters are handled correctly. (A filename containing
# a *newline* is still hashed correctly but would span two output lines —
# a line-based format limitation; don't create such files.)
set -euo pipefail

find . -type f \
    -not -path './.git/*' \
    -not -path './target/*' \
    -print0 \
  | xargs -0 -r sha256sum \
  | LC_ALL=C sort
