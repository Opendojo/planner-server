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
# own output; don't create such files.)
# An empty tree is a natural no-op (find runs sha256sum zero times).
#
# Ordering: find -s visits each directory's entries alphabetically; the
# LC_ALL=C pin makes that byte-wise, so the line order is stable and
# locale-independent. (This is a per-directory order, not a global path
# sort: e.g. src/api/* comes before src/api.rs.)
#
# -exec ... \; spawns one sha256sum per file; at this repo's size (~50
# files) that costs a few tens of milliseconds. If the tree ever grows
# large, use the batched form `-exec sha256sum {} +` instead (one
# process per ARG_MAX batch — the old xargs behaviour, minus xargs).
set -euo pipefail

LC_ALL=C find -s . -type f \
    -not -path './.git/*' \
    -not -path './target/*' \
    -exec sha256sum {} \;
