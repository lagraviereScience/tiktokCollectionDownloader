# Exit TikTok

**Exit TikTok** is a self-hosted web application that lets you archive selected public TikTok Collections into a single ZIP file—complete with videos, text comments/replies, creator biographies, Linktree research datasets, and a **100% offline viewer** (`LocalApp`).

All dependencies (Rust backend, Svelte frontend, `yt-dlp`, `ffmpeg`, `ffprobe`) live inside a **Linux Docker container**. You do **not** need to install Rust, Node.js, Python, or FFmpeg on your host machine.

---

## Features

- **Simple accounts** — Login + password (6–255 characters, Argon2id hashing, HttpOnly `SameSite=Lax` cookies, CSRF origin verification, rate limiting).
- **Public Collection discovery & parallel archiving** — Discovers public Collections via profile metadata and downloads videos using `yt-dlp` (no personal TikTok login or headless Chromium required).
- **Encoding options & hard size limits** — Defaults to `Original (no compression)`, with `As is`, `Normal`, `Aggressive`, optional **Avoid H.265 (H.264 compatibility)**, and optional per-video MB ceilings.
- **Comments & replies (enabled by default)** — Archives public text comments and nested replies alongside videos (media-only attachments omitted), running concurrently with downloads.
- **Author profiles & ReplicatedBio** — Deduplicates creators and archives public biographies and expanded link-aggregator pages (Linktree, Beacons, Bio.site, Carrd) with a full Mozilla Public Suffix List (`psl = "2"`) classifier and longitudinal snapshot tracking.
- **Automatic offline viewer & Your Statistics** — Extract the ZIP and double-click `index.html`: Collections, comments, **ReplicatedBio**, and 8 interactive statistics sections load automatically from `./archive-index.js` with zero internet connection and zero external CDNs.
- **24-hour artifact retention** — Downloaded files and ZIP archives are automatically cleaned up 24 hours after job completion while preserving your account and job history.
- **Remembered profiles & WCAG 2.2 AA accessibility** — Per-user profile URL autocomplete, dark/light themes, keyboard navigation, and screen-reader support.

---

## Requirements

- **Host OS:** Linux (x86_64 or arm64) or Windows 10/11 (x86_64) with WSL2 + Docker Desktop.
- **Container OS:** Linux containers (`linux/amd64` and `linux/arm64` — multi-arch manifest built and tested natively on GitHub Actions). *There is no native Windows binary; Windows runs the Linux container via Docker Desktop + WSL2.*
- **Software:** Docker Engine + Compose plugin (Linux) or Docker Desktop (Windows).
- **Resources:** 2+ GB RAM recommended (`mem_limit: 4g` default) and sufficient disk space for temporary archives.

> **Note:** Both the repository and the GHCR container image are **public** — no GitHub account or `docker login` is required to install Exit TikTok.

---

## Installation on Linux

### 1. Install Docker Engine & Compose plugin

Follow the official instructions for your distribution: https://docs.docker.com/engine/install/  
Verify Docker is running:

```bash
docker --version
docker compose version
docker info
```

### 2. Quick install (recommended)

```bash
curl -fsSL https://github.com/lagraviereScience/tiktokCollectionDownloader/releases/latest/download/install-linux.sh | bash
```

### 3. Manual Docker Compose install

```bash
mkdir exit-tiktok
cd exit-tiktok

curl -fsSLO https://github.com/lagraviereScience/tiktokCollectionDownloader/releases/latest/download/compose.yaml
curl -fsSL https://github.com/lagraviereScience/tiktokCollectionDownloader/releases/latest/download/env.example -o .env.example

cp .env.example .env
# Review .env if you want to change the port, public URL, or concurrency settings.

docker compose pull
docker compose up -d
docker compose logs -f
```

Open **http://localhost:8080** in your browser.

### Optional NVIDIA GPU acceleration (Linux)

CPU encoding (`libx264`) works out of the box with no GPU required. To enable optional hardware `h264_nvenc` encoding on supported NVIDIA GPUs:

1. Install **NVIDIA Container Toolkit** on the Linux host: https://docs.nvidia.com/datacenter/cloud-native/container-toolkit/latest/install-guide.html
2. In `compose.yaml`, uncomment `runtime: nvidia`, `NVIDIA_VISIBLE_DEVICES: "all"`, and `NVIDIA_DRIVER_CAPABILITIES: "compute,video,utility"`.
3. In `.env`, set `ENABLE_GPU_ENCODING=true`.
4. Recreate the container: `docker compose up -d`.

If NVENC is unavailable or fails at runtime, Exit TikTok falls back automatically to CPU `libx264`.

---

## Installation on Windows (PowerShell + WSL2 + Docker Desktop)

Exit TikTok runs inside a **Linux container** using Docker Desktop on WSL2. No development tools are needed on Windows.

### 1. Enable WSL2 & install Docker Desktop

1. Open **PowerShell as Administrator** and run (if WSL2 is not yet installed):
   ```powershell
   wsl --install
   ```
   Restart Windows if prompted.
2. Install **Docker Desktop for Windows**: https://docs.docker.com/desktop/install/windows-install/
3. Open Docker Desktop, confirm **Settings → General → Use the WSL 2 based engine** is enabled, and verify it is running **Linux containers** (right-click the tray icon — it should show *Switch to Windows containers…*).

### 2. Quick install (recommended)

```powershell
Invoke-WebRequest -Uri "https://github.com/lagraviereScience/tiktokCollectionDownloader/releases/latest/download/install-windows.ps1" -OutFile install-windows.ps1
.\install-windows.ps1
```

### 3. Manual PowerShell install

```powershell
New-Item -ItemType Directory -Force -Path .\exit-tiktok | Out-Null
Set-Location .\exit-tiktok

Invoke-WebRequest -Uri "https://github.com/lagraviereScience/tiktokCollectionDownloader/releases/latest/download/compose.yaml" -OutFile compose.yaml
Invoke-WebRequest -Uri "https://github.com/lagraviereScience/tiktokCollectionDownloader/releases/latest/download/env.example" -OutFile .env.example

Copy-Item .env.example .env
docker compose pull
docker compose up -d
docker compose logs -f
```

Open **http://localhost:8080** in your browser.

### GPU support on Windows

NVENC inside Docker Desktop + WSL2 has **not** been tested on a real Windows host for Exit TikTok. Leave `ENABLE_GPU_ENCODING=false` (the default in `compose.yaml`) so encoding uses reliable CPU `libx264` fallback.

---

## Configuration

Every environment variable is documented inline in [compose.yaml](compose.yaml), [.env.example](.env.example), and [docker-compose.example.yml](docker-compose.example.yml) (reverse-proxy/Traefik template).

Key settings:

| Variable | Default | Purpose |
|---|---|---|
| `EXIT_TIKTOK_VERSION` | `0.16.3` | GHCR image version tag to pull |
| `BIND_HOST` / `HOST_PORT` | `127.0.0.1` / `8080` | Localhost-only binding by default |
| `COOKIE_SECURE` | `false` (`compose.yaml`) / `true` (HTTPS) | Set `true` behind HTTPS |
| `PUBLIC_ORIGIN` | `http://localhost:8080` | Exact URL users visit (CSRF protection) |
| `ENABLE_GPU_ENCODING` | `false` (`compose.yaml`) | Optional NVIDIA NVENC encoding |
| `MAX_CONCURRENT_COMMENTS` | `4` (range `1..=32`) | Global concurrent comment extractions |
| `COMMENT_START_INTERVAL_MS` | `250` | Global gap (ms) between comment API requests |

---

## Starting, Stopping, Updating & Backups

```bash
# View logs
docker compose logs -f

# Stop / restart
docker compose stop
docker compose up -d

# Check health & running version
curl http://127.0.0.1:8080/api/health

# Update to a newer release
# 1. Update EXIT_TIKTOK_VERSION in .env (e.g., 0.16.1)
docker compose pull
docker compose up -d
```

**Persistent data & backups:**
- By default, `compose.yaml` stores data in the Docker named volume `exit_tiktok_data` mounted at `/data` (contains `database/exit-tiktok.db`, user workspaces, and archives).
- To back up the named volume cleanly:
  ```bash
  docker compose stop
  docker run --rm -v exit-tiktok_exit_tiktok_data:/data -v "$(pwd):/backup" alpine \
    tar czf /backup/exit-tiktok-backup.tar.gz -C /data .
  docker compose start
  ```

---

## Troubleshooting

- **Browser won't stay logged in over plain HTTP:** Ensure `COOKIE_SECURE=false` and `PUBLIC_ORIGIN` matches the exact URL in your address bar (e.g., `http://localhost:8080`).
- **Port 8080 already in use:** Change `HOST_PORT` (and `PUBLIC_ORIGIN`) in `.env` and run `docker compose up -d`.
- **Docker permission denied on Linux:** Run with `sudo` or add your user to the `docker` group.
- **Windows PowerShell verification:** Installer flow tested end-to-end (mocked Docker CLI) on GitHub's `windows-latest` runner. For a real Windows 10/11 + WSL2 + Docker Desktop check, run `scripts/verify-windows-docker.ps1`.
- **Self-hosted production deployment:** Operators running Exit TikTok on Linux with local Portainer can see [docs/SELF_HOSTED_RUNNER.md](docs/SELF_HOSTED_RUNNER.md).

---

## Releases & Documentation

- [GitHub Releases](https://github.com/lagraviereScience/tiktokCollectionDownloader/releases)
- [Report an Issue](https://github.com/lagraviereScience/tiktokCollectionDownloader/issues)
- [User Guide](docs/USER_GUIDE.md)
- [CI/CD & Releasing](docs/RELEASING.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Encoding & Max File Size](docs/ENCODING.md)
- [Accessibility Audit (WCAG 2.2 AA)](docs/ACCESSIBILITY_AUDIT.md)
- [Agent Handoff](TAKEOVER.MD)

## Legal notice

Users must have the necessary rights or authorization to archive the content they select and remain responsible for respecting applicable platform rules and copyright.
