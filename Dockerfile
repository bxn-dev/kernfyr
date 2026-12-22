FROM rust:1-bookworm AS build
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY agent/ agent/
COPY link/ link/
COPY src/ src/
COPY resources/ resources/
COPY database/ database/
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/build/target \
    cargo build --workspace --locked --release && \
    install -D target/release/updater /out/bin/updater && \
    install -D target/release/updater-agent /out/dist/updater-agent

FROM debian:bookworm-slim
RUN apt-get update --error-on=any && \
    apt-get install -y --no-install-recommends libssl3 curl ca-certificates && \
    rm -rf /var/lib/apt/lists/* && \
    install -d -o 10001 -g 10001 -m 700 /app/storage
WORKDIR /app
COPY --from=build /out/ ./
COPY public/ public/
COPY agent/install.sh agent/install.sh
COPY --chmod=755 docker/entrypoint.sh /usr/local/bin/updater
ENV APP_NAME=Updater APP_ENV=production APP_DEBUG=false \
    SERVER_HOST=0.0.0.0 SERVER_PORT=8000 LOG_CHANNEL=stderr \
    SESSION_DRIVER=database CACHE_STORE=database DB_CONNECTION=sqlite \
    DATABASE_URL="sqlite://storage/db.sqlite?mode=rwc&journal_mode=wal"
USER 10001:10001
EXPOSE 8000
HEALTHCHECK --interval=20s --timeout=4s --start-period=10s --retries=3 \
    CMD curl -fsS "http://127.0.0.1:$SERVER_PORT/up" > /dev/null || exit 1
ENTRYPOINT ["updater"]
