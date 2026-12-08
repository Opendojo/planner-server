# Planner Server

[![docs](https://img.shields.io/badge/docs-rustdoc-blue)](https://Opendojo.github.io/planner-server/planner_server/)
[![codecov](https://codecov.io/gh/Opendojo/planner-server/branch/main/graph/badge.svg)](https://codecov.io/gh/Opendojo/planner-server)
[![CI workflow](https://github.com/opendojo/planner-server/actions/workflows/ci.yml/badge.svg)](https://github.com/Opendojo/planner-server/actions)

**planner-server** is a secure, standards-first HTTP API server for **planned
tasks**. It stores tasks in one Apache Parquet file through DuckDB and serves
them to a separate front-end over JSON:API 1.1 / OpenAPI 3.1. There is **no
front-end in this repository**.

## Why

Task data needs a small, self-hostable service with a stable contract: a
controlled lifecycle (`PENDING → … → ACTED`), optimistic concurrency so two
clients cannot silently overwrite each other, authenticated and rate-limited
writes, and an append-only audit trail. The server is a single binary with a
single data directory; backups are file copies.

## Features

- Bearer API keys (`planner_…`) with `read` / `write` scopes, stored as
  peppered SHA-256 digests and never logged.
- TLS 1.3 termination via rustls, or plaintext on loopback behind a TLS
  reverse proxy.
- JSON:API resource envelopes, RFC 9457 problem details, `ETag` / `If-Match`
  writes, `409` on illegal status transitions.
- Per-key token-bucket rate limiting with `429` + `Retry-After`.
- Append-only `audit.jsonl` with key names and status transitions — no secrets
  or task free text; a failed audit write fails the request.
- DuckDB + Parquet default storage; the DSN scheme selects the backend at
  startup. The `postgres` feature is reserved for a future backend.

## Quickstart (five minutes)

Requires `curl` and `jq`. Pick one of the two paths; then use the shared
[API walkthrough](#api-walkthrough) below.

### Path A — binary

```bash
cargo build --release
export PLANNER_DATA_DIR=/var/lib/planner
export PLANNER_KEYS_FILE="$PLANNER_DATA_DIR/keys.json"
install -d -m 0700 "$PLANNER_DATA_DIR"

target/release/planner-server keys generate --name=quickstart > quickstart.key
chmod 600 quickstart.key
target/release/planner-server &          # dev mode: http://127.0.0.1:8080
curl -fsS http://127.0.0.1:8080/readyz   # {"status":"ready"}

BASE=http://127.0.0.1:8080               # used by the walkthrough
```

### Path B — Docker / Podman

```bash
cd deploy
docker compose up -d                     # or: podman compose up -d
sleep 10                                 # Caddy's backend health check
docker compose run --rm --entrypoint cat planner /var/lib/planner/local.key > quickstart.key
chmod 600 quickstart.key
curl -kfsS https://localhost:8443/readyz

BASE=https://localhost:8443              # used by the walkthrough
```

The compose stack mints the first key for you; `-k` is needed only because
`localhost` uses a self-signed certificate. See
[Docker Compose with TLS](#docker-compose-with-tls) for details.

### API walkthrough

```bash
KEY=$(cat quickstart.key)
AUTH="Authorization: Bearer $KEY"
JSON='Content-Type: application/vnd.api+json'
# The ETag is "v{version}" and arrives as a response header, not in the body.
etag_of() { tr -d '\r' <<<"$1" | grep -i '^etag:' | cut -d' ' -f2; }

# Create. `-D -` includes the response headers so we can capture the ETag.
RESP=$(curl -fsS -D - -X POST "$BASE/api/v1/tasks" \
  -H "$AUTH" -H "$JSON" \
  -d '{"data":{"type":"tasks","attributes":{"title":"Write the report","priority":1}}}')
ID=$(printf '%s\n' "$RESP" | tail -n1 | jq -r '.data.id')
ETAG=$(etag_of "$RESP")                  # "v1", quotes included

# List. `-g` disables curl's URL globbing for the bracketed pagination keys.
curl -gfsS "$BASE/api/v1/tasks?page[number]=1&page[size]=10" -H "$AUTH" \
  | jq '.data[].attributes.title'

# Patch — PENDING -> NEEDS-ACTION is a legal edge; If-Match carries the ETag.
RESP=$(curl -fsS -D - -X PATCH "$BASE/api/v1/tasks/$ID" \
  -H "$AUTH" -H "$JSON" -H "If-Match: $ETAG" \
  -d "{\"data\":{\"type\":\"tasks\",\"id\":\"$ID\",\"attributes\":{\"status\":\"NEEDS-ACTION\"}}}")
ETAG=$(etag_of "$RESP")                  # "v2"

# Delete — re-use the latest ETag; 204 means it is gone.
curl -fsS -o /dev/null -w '%{http_code}\n' -X DELETE "$BASE/api/v1/tasks/$ID" \
  -H "$AUTH" -H "If-Match: $ETAG"         # 204
```

A stale `If-Match` yields `412`; an illegal status transition yields `409`.
When you are done, stop the binary with `kill %1`, or run
`docker compose -f deploy/compose.yaml down` for the container path. Back up
`tasks.parquet`, `audit.jsonl` and `keys.json` from `$PLANNER_DATA_DIR` (or the
`planner-data` volume) as described under
[Storage and backup](#storage-and-backup).

## Installation

### Prerequisites

- Rust **1.100.1** (pinned in `rust-toolchain.toml`) and `rustup`.
- No system databases: DuckDB is linked into the binary.

### Build

```bash
cargo build --release
install -m 0755 target/release/planner-server /usr/local/bin/planner-server
```

### Server setup

Create the data and config directories. API keys are issued with the CLI —
see [API keys](#api-keys):

```bash
install -d -m 0700 /etc/planner /var/lib/planner
```

Write `/etc/planner/planner.env` (mode `0600`) for a typical reverse-proxy
deployment:

```ini
PLANNER_ENV=production
PLANNER_ADDR=127.0.0.1:8080
PLANNER_EXPOSURE=proxy
PLANNER_DATA_DIR=/var/lib/planner
PLANNER_KEYS_FILE=/etc/planner/keys.json
PLANNER_DSN=duckdb:tasks.parquet
RUST_LOG=info
```

For `PLANNER_EXPOSURE=direct` (this server is the TLS edge), bind the public
interface and add `PLANNER_TLS_CERT` / `PLANNER_TLS_KEY` to the env file.
Production refuses a plaintext listener that is not loopback-only.

A minimal systemd unit:

```ini
[Unit]
Description=Planner Server
After=network.target

[Service]
Type=simple
User=planner
Group=planner
EnvironmentFile=/etc/planner/planner.env
ExecStart=/usr/local/bin/planner-server
Restart=on-failure
NoNewPrivileges=true
ProtectSystem=strict
ReadWritePaths=/var/lib/planner

[Install]
WantedBy=multi-user.target
```

```bash
systemctl daemon-reload
systemctl enable --now planner-server
curl -fsS http://127.0.0.1:8080/readyz   # {"status":"ready"}
```

### Docker

The multi-stage `Dockerfile` builds the binary with Rust 1.100.1, copies the
DuckDB shared library into a slim runtime, and runs as a non-root user. The
dedicated `.github/workflows/docker.yml` builds the image, runs
`script/docker-smoke.sh` against it, and publishes
`ghcr.io/opendojo/planner-server` on pushes to `main` (`latest`) and on `v*`
tags (the version tag).

Create a volume and issue a key through the same image. The plaintext is
printed once — store it in your secret manager:

```bash
docker volume create planner-data
docker run --rm -v planner-data:/var/lib/planner \
  ghcr.io/opendojo/planner-server:latest \
  keys generate --name=ci > ci.key
chmod 600 ci.key
```

Run the service behind your TLS reverse proxy:

```bash
docker run -d --name planner -p 8080:8080 \
  -v planner-data:/var/lib/planner \
  ghcr.io/opendojo/planner-server:latest
```

The image defaults to `PLANNER_ENV=dev` so a plaintext container can be
published with `-p`. For a production proxy hop, either share the proxy's
network namespace and set `PLANNER_ENV=production` with
`PLANNER_ADDR=127.0.0.1:8080`, or use `direct` TLS as below.

For `direct` exposure, mount the certificate pair and override the address:

```bash
docker run -d --name planner -p 8443:8443 \
  -v planner-data:/var/lib/planner \
  -v /etc/planner/certs:/etc/planner/certs:ro \
  -e PLANNER_ENV=production \
  -e PLANNER_EXPOSURE=direct \
  -e PLANNER_ADDR=0.0.0.0:8443 \
  -e PLANNER_TLS_CERT=/etc/planner/certs/cert.pem \
  -e PLANNER_TLS_KEY=/etc/planner/certs/key.pem \
  ghcr.io/opendojo/planner-server:latest
```

The image has a built-in `HEALTHCHECK` on `/readyz`. The named volume holds
`tasks.parquet`, `audit.jsonl` and `keys.json` — back up the volume as
described under [Storage and backup](#storage-and-backup). To build locally
instead of pulling: `docker build -t planner-server .`.

### Podman

The same image works with Podman. Pull the published image as usual:

```bash
podman pull ghcr.io/opendojo/planner-server:latest
```

When **building locally**, use Docker format so the `HEALTHCHECK` is kept —
Podman's default OCI format drops it:

```bash
podman build --format docker -t planner-server .
podman image inspect --format '{{json .}}' planner-server | grep -i healthcheck
```

For rootless containers, add `:U` to mounted volumes so Podman chowns them to
the container user; add `:Z` as well on SELinux systems (Fedora/RHEL):

```bash
podman volume create planner-data
podman run --rm -v planner-data:/var/lib/planner:U,Z \
  ghcr.io/opendojo/planner-server:latest \
  keys generate --name=ci > ci.key

podman run -d --name planner -p 8080:8080 \
  -v planner-data:/var/lib/planner:U,Z \
  ghcr.io/opendojo/planner-server:latest

podman healthcheck run planner
```

The container runs as a non-root user and stops gracefully on SIGTERM. For a
systemd service, use `podman generate systemd --new --name planner` after
creating the container.

### Docker Compose with TLS

[`deploy/compose.yaml`](deploy/compose.yaml) is a one-command deployment with
Caddy as a TLS reverse proxy. Caddy terminates HTTPS; planner-server runs in
`production` mode with a plaintext listener on `127.0.0.1:8080`. Both containers
share a network namespace via `network_mode: service:proxy`, so that loopback
port is reachable only by Caddy — no second certificate pair is needed.

```bash
cd deploy
docker compose up -d
sleep 10                                   # Caddy's backend health check
curl -k https://localhost:8443/readyz   # {"status":"ready"}
```

A `keys` service issues the first API key before the server starts. The
plaintext is written **once** to `local.key` inside the data volume (mode
`0600`); copy it out and store it in your secret manager:

```bash
docker compose run --rm --entrypoint cat planner /var/lib/planner/local.key > ci.key
chmod 600 ci.key
```

Issue additional keys through the same compose project (it uses the same data
volume):

```bash
docker compose run --rm planner keys generate --name=ci > ci.key
chmod 600 ci.key
```

Copy `deploy/.env.example` to `deploy/.env` to change the defaults:
`PLANNER_DOMAIN=localhost` uses Caddy's self-signed internal certificate
(hence `curl -k`); set a real DNS name to get a Let's Encrypt certificate, and
`PLANNER_HTTPS_PORT` to change the host port. Service configuration lives in
[`deploy/planner.env`](deploy/planner.env); no secrets go in these files. A
pre-issued `keys.json` can be mounted read-only instead — see the commented
volume line in the compose file. Both services have healthchecks on `/readyz`.

The compose file builds the image locally by default (`planner-server:local`).
To run the published image instead, remove the `build:` block and set
`image: ghcr.io/opendojo/planner-server:latest`. For Podman, use
`podman compose up -d`; on SELinux add `:Z` to the Caddyfile bind mount.

## Configuration

| Variable | Default | Purpose |
|---|---|---|
| `PLANNER_ENV` | `dev` | `dev` / `test` / `production` |
| `PLANNER_ADDR` | `127.0.0.1:8080` | Bind address |
| `PLANNER_EXPOSURE` | `proxy` | `proxy` (TLS terminated upstream) or `direct` |
| `PLANNER_TLS_CERT` / `PLANNER_TLS_KEY` | — | PEM pair; required with `direct` in production |
| `PLANNER_DSN` | `duckdb:tasks.parquet` | Storage; relative paths resolve under `PLANNER_DATA_DIR` |
| `PLANNER_DATA_DIR` | `./data` | `tasks.parquet` and `audit.jsonl` |
| `PLANNER_KEYS_FILE` | `./config/keys.json` | Hashed keys, written `0600` |
| `PLANNER_RATE_LIMIT_RPS` / `_BURST` | `50` / `100` | Per-key token bucket |
| `RUST_LOG` | `info` | Structured log filter |

CLI: `planner-server keys generate|list|revoke --name=…`, and
`planner-server openapi` to regenerate the contract file.

## API keys

Every task request needs a Bearer key. Keys are issued **on the server** by an
operator; clients never create their own. The CLI prints the plaintext
**once**, then stores only a peppered SHA-256 digest in `PLANNER_KEYS_FILE`
(mode `0600`). The plaintext cannot be recovered — generate a new key if it is
lost.

Issue one key per user or client, with the narrowest scope that works:

```bash
# Backend client: reads and writes tasks (default when --scopes is omitted)
planner-server keys generate --name=ci --scopes=read,write

# Dashboard or monitor: reads only
planner-server keys generate --name=dashboard --scopes=read
```

Copy the printed `planner_…` value into your secret manager or deployment
secret immediately. It is the credential clients send:

```bash
curl -sS https://planner.example/api/v1/tasks \
  -H "Authorization: Bearer $PLANNER_API_KEY"
```

| Scope | Allows |
|---|---|
| `read` | `GET` on tasks and the OpenAPI document |
| `write` | `POST` / `PATCH` / `DELETE`; also implies `read` |

A missing or invalid key answers `401` with
`WWW-Authenticate: Bearer realm="planner"`; a valid key without the required
scope answers `403`. Key **names**, never values, appear in `audit.jsonl`, so
use descriptive names.

List and revoke keys on the server:

```bash
planner-server keys list
planner-server keys revoke --name=ci
```

Rotation is generate-new → deploy-new-secret → revoke-old. Revocation takes
effect immediately. Never put keys in source code, browser bundles, or logs;
a revoked key cannot be reused.

## API

| Method | Path | Purpose |
|---|---|---|
| `GET` | `/healthz`, `/readyz` | Liveness; readiness (checks storage) |
| `GET` | `/api/v1/tasks` | List/filter/paginate |
| `POST` | `/api/v1/tasks` | Create → `201` + `Location` + `ETag` |
| `GET` | `/api/v1/tasks/{id}` | Fetch one task + `ETag` |
| `PATCH` | `/api/v1/tasks/{id}` | Partial update; `If-Match` required |
| `DELETE` | `/api/v1/tasks/{id}` | Delete; `If-Match` required → `204` |
| `GET` | `/api/v1/openapi.json` | Generated OpenAPI 3.1 document |

Task payloads use `application/vnd.api+json`. Writes require a matching
`If-Match`; a mismatch is `412`, an illegal status transition is `409`. All
errors are JSON:API `errors` objects with RFC 9457 members. The machine-readable
contract is generated from code into
[`openapi/planner.openapi.yaml`](openapi/planner.openapi.yaml).

Example:

```bash
curl -sS -X POST http://127.0.0.1:8080/api/v1/tasks \
  -H "Authorization: Bearer $(cat /etc/planner/ci.key)" \
  -H 'Content-Type: application/vnd.api+json' \
  -d '{"data":{"type":"tasks","attributes":{"title":"Rotate TLS certificates"}}}'
```

### Filtering and sorting lists

`GET /api/v1/tasks` accepts caller-controlled filters on the stored fields
([ADR-0021](docs/adr/0021-generic-list-filters.md)). Use `curl -g` so brackets
are not treated as shell globs.

| Query key | Meaning |
|---|---|
| `filter[field]=value` | exact match (case-sensitive for text) |
| `filter[field][in]=a,b` | any of the listed values |
| `filter[field][gte]` / `filter[field][lt]` | half-open range (`due`, the other timestamps, `priority`, `version`) |
| `filter[field][none]=true` | only tasks where the column is `NULL` |
| `filter[field][contains]=term` | case-insensitive substring on a text field |
| `q=term1 term2` | offline multi-term search across title, description, assignee and reason |
| `sort=field,-field` | up to three keys, `-` = descending; nulls last |
| `page[number]`, `page[size]` | JSON:API pagination (default 100, max 1000) |

Filters combine with AND; timestamp bounds are RFC 3339 with a `Z` suffix.
`status` and `assignee` remain accepted as aliases. Unknown or conflicting
parameters return `400`. `meta.total` counts the whole filtered set, not just
the current page.

```bash
BASE=http://127.0.0.1:8080
AUTH="Authorization: Bearer $(cat /etc/planner/ci.key)"

# undated tasks assigned to ada
curl -gfsS "$BASE/api/v1/tasks?filter[assignee]=ada&filter[due][none]=true&sort=due" -H "$AUTH"

# active tasks due in a caller-chosen UTC window
curl -gfsS "$BASE/api/v1/tasks?filter[status][in]=PENDING,NEEDS-ACTION,IN-PROCESS&filter[due][gte]=2026-12-08T22:00:00Z&filter[due][lt]=2026-12-15T22:00:00Z&sort=due,-created_at" -H "$AUTH"

# case-insensitive substring in one field
curl -gfsS "$BASE/api/v1/tasks?filter[title][contains]=cert" -H "$AUTH"

# every token must match somewhere in title/description/assignee/reason;
# results are ordered by relevance unless an explicit sort is given
curl -gfsS "$BASE/api/v1/tasks?q=rotate%20certificates&sort=score" -H "$AUTH"
```

Text search needs no DuckDB extension and no network (ADR-0022). `q` accepts
at most 10 tokens of 64 characters each and a 256-character query; `score`
counts how many (token, field) pairs matched.

## Data model

A task has a server-generated UUIDv7 `id`, a required `title`, optional
`description`, `assignee`, `due`, `priority`, `estimated_duration` and `reason`,
plus server-managed `version` and timestamps. Status values are the iCalendar
`VTODO` vocabulary (`PENDING`, `NEEDS-ACTION`, `IN-PROCESS`, `COMPLETED`,
`CANCELLED`, `FAILED`) plus planner extensions `CHECKED` and `ACTED`, with
substates `OK` / `ERROR` / `SUSPENDED`. Only the edges in the transition graph
are legal; `ACTED` is terminal. The binding rules live in
[AGENTS.md §7](AGENTS.md#7-data-model-binding).

## Storage and backup

The dataset lives in memory and is persisted atomically to `tasks.parquet`
(temp file + rename). The audit trail is a separate append-only JSON Lines
file. Back up both, plus the key file:

```bash
systemctl stop planner-server
tar -C /var/lib/planner -cf /backup/planner-$(date +%F).tar tasks.parquet audit.jsonl
cp /etc/planner/keys.json /backup/planner-keys-$(date +%F).json
systemctl start planner-server
```

Restore by stopping the server, putting the files back, and starting it again;
`GET /readyz` must return `200`. No rotation is performed in v1.

## Security

Static API keys are shown once and stored hashed with a per-file pepper;
lookups are constant-time and revoked keys fail immediately. Secrets, key
digests and free-text task content are excluded from logs and audit records by
a redaction writer. Production requires TLS unless the listener is a loopback
hop behind a proxy. See [AGENTS.md §11](AGENTS.md#11-security-rules) for the
binding checklist.

## Development

Binding rules are in [AGENTS.md](AGENTS.md); architecture diagrams in
[ARCHITECTURE.md](ARCHITECTURE.md); contribution process in
[CONTRIBUTING.md](CONTRIBUTING.md).

```bash
./script/ci-local.sh                 # all merge gates, locally
./script/ci-local.sh --cargo-only    # gates not needing extra CLI tools
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test --all-features
cargo doc --no-deps --all-features
cargo run -- openapi                 # regenerate openapi/ (CI fails on drift)
```

Coverage uses `cargo llvm-cov` plus `script/coverage-check.sh`; dependency
policy uses `cargo audit` and `cargo deny` (`deny.toml`). Those are CLI tools,
not Cargo dependencies.

## Releases

Versions follow SemVer and match `Cargo.toml`. Each release has an annotated
git tag (`vX.Y.Z`) and a dated section in [CHANGELOG.md](CHANGELOG.md). The
current release is **v0.2.0**; the historical build checklist is kept in
[`docs/history/TASKS.md`](docs/history/TASKS.md).

## License

AGPL-3.0-or-later — see [LICENSE](LICENSE) and ADR-0008.
