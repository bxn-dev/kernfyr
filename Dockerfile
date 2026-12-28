FROM node:24-bookworm-slim AS assets
WORKDIR /build
COPY .npmrc package.json package-lock.json ./
RUN --mount=type=cache,target=/root/.npm npm ci
COPY vite.config.ts tsconfig.json ./
COPY resources/ resources/
COPY public/ public/
RUN npm run types:check && npm run build

FROM rust:1-bookworm AS build
WORKDIR /build
# Build the guest agents here, without emulating the guests or putting a
# compiler on each host. Only the controller needs the native toolchain.
RUN set -eu; \
    case "$(dpkg --print-architecture)" in \
        amd64) other=arm64; triplet=aarch64-linux-gnu; target=aarch64-unknown-linux-gnu ;; \
        arm64) other=amd64; triplet=x86-64-linux-gnu; target=x86_64-unknown-linux-gnu ;; \
        *) echo "Build the controller on amd64 or arm64" >&2; exit 1 ;; \
    esac; \
    dpkg --add-architecture "$other"; \
    dpkg --add-architecture armhf; \
    apt-get update --error-on=any; \
    apt-get install -y --no-install-recommends \
        "gcc-$triplet" "libc6-dev-$other-cross" "libssl-dev:$other" \
        gcc-arm-linux-gnueabihf libc6-dev-armhf-cross libssl-dev:armhf; \
    rustup target add "$target" arm-unknown-linux-gnueabihf
COPY Cargo.toml Cargo.lock build.rs ./
COPY agent/ agent/
COPY link/ link/
COPY src/ src/
COPY database/ database/
COPY docker/build.sh docker/build.sh
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/build/target \
    sh docker/build.sh

FROM debian:bookworm-slim
RUN apt-get update --error-on=any && \
    apt-get install -y --no-install-recommends libssl3 curl ca-certificates openssh-client snmp && \
    rm -rf /var/lib/apt/lists/* && \
    useradd --system --uid 10001 --user-group --home-dir /app --no-create-home --shell /usr/sbin/nologin kernfyr && \
    install -d -o 10001 -g 10001 -m 700 /app/storage
WORKDIR /app
COPY --from=build /out/ ./
COPY --from=assets /build/public/ public/
COPY resources/views/ resources/views/
COPY --chmod=755 docker/entrypoint.sh /usr/local/bin/updater
ENV APP_NAME=Kernfyr APP_ENV=production APP_DEBUG=false \
    SERVER_HOST=0.0.0.0 SERVER_PORT=8000 LOG_CHANNEL=stderr \
    SESSION_DRIVER=database CACHE_STORE=database DB_CONNECTION=sqlite \
    DATABASE_URL="sqlite://storage/db.sqlite?mode=rwc&journal_mode=wal"
USER 10001:10001
EXPOSE 8000
HEALTHCHECK --interval=20s --timeout=4s --start-period=10s --retries=3 \
    CMD curl -fsS "http://127.0.0.1:$SERVER_PORT/up" > /dev/null || exit 1
ENTRYPOINT ["updater"]
