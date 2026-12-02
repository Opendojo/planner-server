#!/usr/bin/env bash
# Working-tree integrity snapshot (session hygiene — AGENTS.md).
#
# Prints the SHA-256 of every file in the tree — one `hash  path` line
# per file, stably sorted — excluding .git/ and target/. Run it at session
# start and session end, then diff the two outputs to see exactly which
# files changed.
#
# find hands each filename to sha256sum directly as an exec argument —
# no shell, no word splitting — so names with spaces and other special
# characters are safe. (A filename containing a *newline* would still
# span two output lines: a line-based-format limitation of sha256sum's
# own output, independent of this pipeline; don't create such files.)
# An empty tree is a natural no-op (find runs sha256sum zero times).
#
# -exec ... \; spawns one sha256sum per file; at this repo's size (~50
# files) that costs a few tens of milliseconds. If the tree ever grows
# large, use the batched form `-exec sha256sum {} +` instead (one
# process per ARG_MAX batch — the old xargs behaviour, minus xargs).
set -euo pipefail

find . -type f \
    -not -path './.git/*' \
    -not -path './target/*' \
    -exec sha256sum {} \; \
  | LC_ALL=C sort
