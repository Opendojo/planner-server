# Audit log format (design — implementation tracked in TASKS.md G5)

## Why a separate audit trail (and not just the application log)

This is **not** the application log. The server has two distinct output
channels, and they answer different questions:

- The **ops log** (`tracing`, `RUST_LOG` → stdout, §16#12) exists to run
  the system: free-form detail, stack traces, driver messages — it may
  contain anything internal and is rotated away freely.
- This **audit trail** exists to *answer for* the system: who did what to
  which task, with what outcome.

Three properties make it an audit record:

1. **Attribution** — every line carries an authenticated identity and a
   target resource ("key `ci` moved task `0198…` PENDING → NEEDS-ACTION"),
   not just "PATCH 200".
2. **State transitions** — `status_from`/`status_to` + `outcome` let you
   reconstruct what happened to any task.
3. **PII minimization** — operational logs maximize detail; this one
   *minimizes* it on purpose (the "Must never appear" list below).

Because it is an accountability record, it must survive the way **data**
survives: it lives in the data directory (not `/var/log`, where logrotate
would destroy the forensic trail) and is copied by the same backup that
copies the Parquet file. It is append-only and, in v1, never rotated away.

## Format

Append-only JSON Lines at `$PLANNER_DATA_DIR/audit.jsonl`. One object per
authenticated request; each line is self-contained and independently
parseable. Written through an ordered channel; **loss of audit records is
never silently dropped** — a full buffer fails the request.

## Line schema

```json
{
  "ts": "2026-11-30T10:00:00.123456Z",
  "key": "ci",
  "method": "PATCH",
  "path": "/api/v1/tasks/0198f3c2-7a1b-7def-8e5a-2b6f3c9d1e2f",
  "task_id": "0198f3c2-7a1b-7def-8e5a-2b6f3c9d1e2f",
  "status_from": "PENDING",
  "status_to": "NEEDS-ACTION",
  "outcome": "success"
}
```

| Field | Rule |
|---|---|
| `ts` | server time, RFC 3339 `Z` (always present) |
| `key` | the key's **name** — never the plaintext, never the digest |
| `method` / `path` | of the request |
| `task_id` | task UUID, or `null` when the route has none / the id was invalid |
| `status_from` / `status_to` | task status change; `null` when the endpoint doesn't change status |
| `outcome` | `success` \| `auth-failed` \| `rate-limited` \| `version-conflict` \| `invalid-request` \| `not-found` \| `internal-error` |

## Must never appear

- key values, digests, or pepper
- `description`, `reason`, or any free-text task content
- client IPs, user agents, or other client-identifying data (AGENTS.md §11)

## Rotation

v1: single file, no rotation (backups copy it, like the parquet file —
AGENTS.md §10). Size-based rotation lands with observability (§16#12).