#!/usr/bin/env bash
# Exit TikTok — Linux Docker installation helper
# Downloads the official release compose.yaml and .env.example from GitHub
# Releases, pulls the GHCR image, starts the container, and waits for health.
#
# Usage:
#   ./install-linux.sh [VERSION_TAG] [--dir PATH]
# Example:
#   ./install-linux.sh v0.16.0 --dir ./exit-tiktok

set -euo pipefail

REPO="lagraviereScience/tiktokCollectionDownloader"
VERSION="${1:-latest}"
INSTALL_DIR="./exit-tiktok"

shift || true
while [ $# -gt 0 ]; do
  case "$1" in
    --dir)
      INSTALL_DIR="${2:?--dir requires a path}"
      shift 2
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 1
      ;;
  esac
done

echo "==> Checking Docker and Docker Compose..."
if ! command -v docker >/dev/null 2>&1; then
  echo "ERROR: Docker is not installed. Install Docker Engine first: https://docs.docker.com/engine/install/" >&2
  exit 1
fi
if ! docker compose version >/dev/null 2>&1; then
  echo "ERROR: Docker Compose plugin is missing. Install docker-compose-plugin and retry." >&2
  exit 1
fi
if ! docker info >/dev/null 2>&1; then
  echo "ERROR: Docker daemon is not running or current user lacks permission to access it." >&2
  exit 1
fi

mkdir -p "$INSTALL_DIR"
cd "$INSTALL_DIR"

if [ "$VERSION" = "latest" ]; then
  BASE_URL="https://github.com/${REPO}/releases/latest/download"
else
  BASE_URL="https://github.com/${REPO}/releases/download/${VERSION}"
fi

echo "==> Downloading release files from ${BASE_URL}..."
curl -fsSL "${BASE_URL}/compose.yaml" -o compose.yaml
curl -fsSL "${BASE_URL}/.env.example" -o .env.example

if [ ! -f .env ]; then
  cp .env.example .env
  echo "==> Created .env from .env.example"
else
  echo "==> Keeping existing .env"
fi

echo "==> Pulling Exit TikTok container image..."
docker compose pull

echo "==> Starting Exit TikTok..."
docker compose up -d

PORT="$(grep -E '^HOST_PORT=' .env | head -n 1 | cut -d= -f2 || true)"
PORT="${PORT:-8080}"

echo "==> Waiting for health check at http://127.0.0.1:${PORT}/api/health ..."
for _ in $(seq 1 30); do
  if curl -fsS "http://127.0.0.1:${PORT}/api/health" >/dev/null 2>&1; then
    echo "==> Exit TikTok is healthy! Open: http://localhost:${PORT}"
    exit 0
  fi
  sleep 2
done

echo "WARNING: Health check did not pass within 60s. Inspect logs with: docker compose logs -f" >&2
exit 1
