# syntax=docker/dockerfile:1
# One image with every service. compose.yml picks the program to run.

FROM rust:1.100.1-slim-trixie AS base
WORKDIR /src
RUN apt-get update \
  && apt-get install -y --no-install-recommends git make pkg-config libdav1d-dev libssl-dev \
  && rm -rf /var/lib/apt/lists/*

# Only the list of packages, so the next stage is reused while it stays the same
FROM base AS manifests
COPY Cargo.toml Cargo.lock ./
COPY crates crates
RUN find crates -type f ! -name Cargo.toml -delete \
  && for manifest in $(find crates -name Cargo.toml); do \
       crate=$(dirname "$manifest"); mkdir -p "$crate/src"; \
       case "$crate" in \
         crates/core/*|crates/common/*) : > "$crate/src/lib.rs" ;; \
         *) echo 'fn main() {}' > "$crate/src/main.rs" ;; \
       esac; \
     done

FROM base AS build
COPY --from=manifests /src ./
RUN cargo build --release
COPY crates crates
RUN find crates -name '*.rs' -exec touch {} + && cargo build --release

FROM debian:trixie-slim AS libraries
RUN apt-get update && apt-get install -y --no-install-recommends libdav1d7 \
  && mkdir /out && cp -a --parents /usr/lib/*-linux-gnu/libdav1d.so.7* /out

FROM gcr.io/distroless/cc-debian13:nonroot
WORKDIR /app
COPY --from=libraries /out /
COPY --from=mwader/static-ffmpeg:7.1.1 /ffmpeg /ffprobe /usr/local/bin/
COPY --from=libraries /usr/bin/uname /usr/bin/uname
COPY --from=build \
  /src/target/release/murphy-delta \
  /src/target/release/murphy-bonfire \
  /src/target/release/murphy-autumn \
  /src/target/release/murphy-january \
  /src/target/release/murphy-crond \
  /src/target/release/murphy-pushd \
  /src/target/release/murphy-voice-ingress \
  ./
# Fewer threads and memory pools: seven programs share one small server
ENV ROCKET_ADDRESS=0.0.0.0 \
  ROCKET_WORKERS=2 \
  TOKIO_WORKER_THREADS=2 \
  MALLOC_ARENA_MAX=2 \
  MALLOC_TRIM_THRESHOLD_=131072
USER nonroot
CMD ["/app/murphy-delta"]
