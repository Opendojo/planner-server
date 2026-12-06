#!/usr/bin/env bash
# Smoke-test a built planner-server image with Docker or Podman.
# Usage: script/docker-smoke.sh <docker|podman> <image> [port]
set -euo pipefail

ENGINE=${1:?usage: docker-smoke.sh <docker|podman> <image> [port]}
IMAGE=${2:?usage: docker-smoke.sh <docker|podman> <image> [port]}
PORT=${3:-18080}
NAME="planner-smoke-$$"
VOLUME="planner-smoke-data-$$"

case "$ENGINE" in
    docker | podman) ;;
    *) printf 'unsupported engine: %s\n' "$ENGINE" >&2; exit 2 ;;
esac

cleanup() {
    "$ENGINE" rm -f "$NAME" >/dev/null 2>&1 || true
    "$ENGINE" volume rm -f "$VOLUME" >/dev/null 2>&1 || true
}
trap cleanup EXIT

MOUNT="$VOLUME:/var/lib/planner"
if [ "$ENGINE" = "podman" ]; then
    MOUNT="$MOUNT:U" # rootless: chown the volume to the container user
fi

"$ENGINE" volume create "$VOLUME" >/dev/null
KEY=$("$ENGINE" run --rm -v "$MOUNT" "$IMAGE" keys generate --name=ci 2>/dev/null)
if [ -z "$KEY" ]; then
    printf 'key generation produced no output\n' >&2
    exit 1
fi

"$ENGINE" run -d --name "$NAME" -p "$PORT:8080" -v "$MOUNT" "$IMAGE" >/dev/null

ready=0
for _ in $(seq 1 50); do
    if curl -fsS "http://127.0.0.1:$PORT/readyz" >/dev/null 2>&1; then
        ready=1
        break
    fi
    sleep 0.2
done
if [ "$ready" -ne 1 ]; then
    printf 'container did not become ready\n' >&2
    "$ENGINE" logs "$NAME" >&2 || true
    exit 1
fi

curl -fsS "http://127.0.0.1:$PORT/healthz" | grep -q '"status":"ok"'
curl -fsS -H "Authorization: Bearer $KEY" \
    "http://127.0.0.1:$PORT/api/v1/tasks" | grep -q '"data"'

if [ "$ENGINE" = "podman" ]; then
    "$ENGINE" healthcheck run "$NAME" >/dev/null
fi

printf 'image smoke test passed: %s (%s)\n' "$IMAGE" "$ENGINE"
