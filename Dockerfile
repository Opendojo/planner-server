# syntax=docker/dockerfile:1

# Multi-stage image for planner-server. The binary links libduckdb.so, so the
# runtime stage must carry the shared library produced by libduckdb-sys.
FROM rust:1.100.1-bookworm AS builder

RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential ca-certificates cmake curl pkg-config unzip \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY src ./src
# Cargo 1.100 moved build-script output to build/<crate>/<hash>/out; resolve
# the library by name so future layout changes cannot silently copy nothing.
RUN cargo build --release --locked \
    && cp "$(find /app/target/release/build -type f -name libduckdb.so -print -quit)" /app/libduckdb.so

FROM debian:bookworm-slim AS runtime

LABEL org.opencontainers.image.source="https://github.com/Opendojo/planner-server"
LABEL org.opencontainers.image.licenses="AGPL-3.0-or-later"

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates curl libstdc++6 \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/target/release/planner-server /usr/local/bin/planner-server
COPY --from=builder /app/libduckdb.so /usr/local/lib/libduckdb.so
RUN ldconfig

RUN groupadd --system planner \
    && useradd --system --gid planner --home-dir /var/lib/planner --shell /usr/sbin/nologin planner \
    && mkdir -p /var/lib/planner \
    && chown -R planner:planner /var/lib/planner

USER planner
WORKDIR /var/lib/planner

# Env-driven configuration; override with --env-file / -e.
# Default to dev so a plaintext container can be published with -p. Production
# must be opted into with TLS (direct) or a loopback proxy in the same network
# namespace; see README "Docker".
ENV PLANNER_ADDR=0.0.0.0:8080 \
    PLANNER_EXPOSURE=proxy \
    PLANNER_DATA_DIR=/var/lib/planner \
    PLANNER_KEYS_FILE=/var/lib/planner/keys.json \
    PLANNER_DSN=duckdb:tasks.parquet \
    RUST_LOG=info

VOLUME ["/var/lib/planner"]
EXPOSE 8080
STOPSIGNAL SIGTERM

HEALTHCHECK --interval=30s --timeout=3s --start-period=10s --retries=3 \
    CMD curl -fsS "http://127.0.0.1:8080/readyz" >/dev/null || exit 1

ENTRYPOINT ["/usr/local/bin/planner-server"]
