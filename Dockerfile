# Stage 1: Build Svelte 5 + TypeScript frontend
FROM node:26-alpine AS frontend-builder
WORKDIR /src/frontend
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY frontend/ ./
RUN npm run build

# Stage 2: Build Rust backend (uses current Rust 1.x for MSRV compatibility)
FROM rust:1-bookworm AS backend-builder
WORKDIR /src
COPY Cargo.toml ./
COPY src/ ./src/
RUN cargo test --release
RUN cargo build --release --bin exit-tiktok

# Stage 3: Minimal production runtime with FFmpeg, FFprobe, and pinned yt-dlp
FROM debian:bookworm-slim AS runtime

ARG VERSION="0.16.0"
ARG REVISION="unknown"
ARG CREATED="unknown"

LABEL org.opencontainers.image.title="Exit TikTok" \
      org.opencontainers.image.description="Self-hosted TikTok Collection archiver with offline LocalApp viewer" \
      org.opencontainers.image.source="https://github.com/lagraviereScience/tiktokCollectionDownloader" \
      org.opencontainers.image.url="https://github.com/lagraviereScience/tiktokCollectionDownloader" \
      org.opencontainers.image.licenses="MIT" \
      org.opencontainers.image.version="${VERSION}" \
      org.opencontainers.image.revision="${REVISION}" \
      org.opencontainers.image.created="${CREATED}"

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    curl \
    ffmpeg \
    python3 \
    python3-venv \
    && rm -rf /var/lib/apt/lists/*

# Install pinned yt-dlp with curl_cffi support in an isolated venv for reproducible builds
RUN python3 -m venv /opt/ytdlp && \
    /opt/ytdlp/bin/pip install --no-cache-dir "yt-dlp[default,curl-cffi]==2026.12.12" "curl-cffi==0.17.1" && \
    ln -s /opt/ytdlp/bin/yt-dlp /usr/local/bin/yt-dlp

RUN groupadd -r -g 1000 exituser && \
    useradd -r -u 1000 -g 1000 -d /app -s /sbin/nologin exituser

WORKDIR /app
COPY --from=backend-builder /src/target/release/exit-tiktok /app/exit-tiktok
COPY --from=frontend-builder /src/frontend/dist /app/frontend/dist
COPY offline-viewer /app/offline-viewer

RUN mkdir -p /data/database /data/users /data/temporary /data/configuration && \
    chown -R 1000:1000 /app /data

USER 1000:1000

ENV BIND_ADDR=0.0.0.0:8080 \
    DATA_DIR=/data \
    FRONTEND_DIR=/app/frontend/dist \
    OFFLINE_VIEWER_DIR=/app/offline-viewer \
    COOKIE_SECURE=true \
    PUBLIC_ORIGIN="" \
    YTDLP_BIN=/usr/local/bin/yt-dlp \
    FFMPEG_BIN=/usr/bin/ffmpeg \
    FFPROBE_BIN=/usr/bin/ffprobe \
    RUST_LOG=exit_tiktok=info,tower_http=info

EXPOSE 8080

HEALTHCHECK --interval=30s --timeout=5s --start-period=15s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8080/api/health || exit 1

ENTRYPOINT ["/app/exit-tiktok"]
