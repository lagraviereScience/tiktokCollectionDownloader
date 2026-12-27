# Exit TikTok

Self-hosted web application that lets users archive selected public TikTok Collections into a single ZIP file with a completely offline, self-contained video viewer.

## Features

- **Simple accounts** — login + password only (6–255 characters, no complexity rules, Argon2id hashing, HTTP-only session cookies, CSRF origin verification, rate limiting).
- **Real public Collection discovery** — discovers public Collections via TikTok profile metadata (`__UNIVERSAL_DATA_FOR_REHYDRATION__`) and `/api/user/collection_list/`, then enumerates and downloads videos using `yt-dlp`'s `tiktok:collection` extractor. No headless Chromium or personal TikTok login required.
- **Encoding profiles & hard per-video size limit** — `As is`, `Normal`, and `Aggressive` modes, plus an optional hard per-video ceiling in decimal MB (`1 MB = 1,000,000 bytes`) enforced via FFprobe + audio-priority two-pass FFmpeg encoding + byte-size verification.
- **Persistent asynchronous jobs & live miner progress** — SQLite-backed worker queue that continues after closing the browser (with a reassuring background-job banner) and recovers automatically after container restarts. Live progress via Server-Sent Events (SSE) pairs with an animated girl miner mascot and mining cart that gains one gold nugget per completed video.
- **Built-in Help & Free Software credits** — top-right **Help** guide and footer **This Was Made Possible With Free Software** page with verified official project links and licenses.
- **Streaming ZIP archives** — per-Collection folders, sanitized unique filenames, `manifest.json`, and HTTP Range-capable downloads (`206 Partial Content`).
- **Fully offline viewer inside every ZIP** — zero external requests, zero CDN assets, dark & light themes, File System Access API + `webkitdirectory` fallback, searchable/sortable Collection table, and TikTok-style vertical swipe/scroll/keyboard video player.

## Stack

- Backend: Rust (`axum`, `tokio`, `sqlx`/SQLite, `argon2`, `reqwest`, `zip`)
- Main frontend: Svelte 5 + TypeScript + Vite
- Offline viewer: Self-contained HTML / CSS / JavaScript (zero dependencies)
- Media tools: `yt-dlp` (with `curl_cffi`), `ffmpeg`, `ffprobe`
- Deployment: Docker multi-stage build, Docker Compose (`pull_policy: never`), Portainer, Traefik (`https://tiktok.kouskous.stream`)

## Persistent data

Host directory: `/home/mrjay/Desktop/apps/tiktokCollectionDownloader` mounted at `/data`.

```text
/data/
├── database/exit-tiktok.db
├── users/<user-id>/jobs/<job-id>/{downloads,processed,manifest}/archive.zip
├── temporary/
└── configuration/
```

## Build & Deploy

```bash
# Build local production image (runs Rust unit tests in builder stage)
docker build -t exit-tiktok:0.5.0 .

# Deploy via Portainer using docker-compose.yml (pull_policy: never, no build directive)
```

## Documentation

- [Architecture](docs/ARCHITECTURE.md)
- [Encoding & Max File Size](docs/ENCODING.md)
- [User Guide](docs/USER_GUIDE.md)
- [Agent Handoff](TAKEOVER.MD)

## Legal notice

Users must have the necessary rights or authorization to archive the content they select and remain responsible for respecting applicable platform rules and copyright.
