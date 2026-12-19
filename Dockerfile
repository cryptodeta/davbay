# syntax=docker/dockerfile:1.7

FROM rust:1-bookworm AS builder
WORKDIR /usr/src/davbay

COPY Cargo.toml Cargo.lock README.md ./
COPY src ./src
COPY migrations ./migrations

RUN cargo build --release --locked --bin davbay

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system davbay \
    && useradd --system --gid davbay --home-dir /var/lib/davbay --create-home --shell /usr/sbin/nologin davbay

COPY --from=builder /usr/src/davbay/target/release/davbay /usr/local/bin/davbay

USER davbay
WORKDIR /var/lib/davbay

EXPOSE 8082

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8082/health || exit 1

ENTRYPOINT ["davbay"]
CMD ["serve", "--bind", "0.0.0.0:8082"]
