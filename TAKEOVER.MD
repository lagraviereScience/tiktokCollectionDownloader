# Exit TikTok — Project Status & Agent Handoff (`TAKEOVER.MD`)

## A. Project overview
Exit TikTok is a production-deployed, self-hosted web application that archives selected public TikTok Collections into a single ZIP file containing per-Collection folders, `manifest.json`, and a completely offline, self-contained HTML/CSS/JS video viewer.

Mandatory stack implemented:
- Backend: Rust (`axum`, `tokio`, `sqlx`/SQLite, `argon2`, `reqwest`, `zip`)
- Main frontend: Svelte 5 + TypeScript + Vite
- Offline viewer: Self-contained HTML/CSS/JS inside every ZIP (zero external network calls)
- Downloading: `yt-dlp` 2026.12.12 with `curl_cffi` impersonation (`tiktok:collection` extractor)
- Media processing: `ffmpeg` + `ffprobe` (5.1.9 in container)
- Deployment: Multi-stage Docker image (`exit-tiktok:0.4.0`), Docker Compose (`pull_policy: never`, `runtime: nvidia`), Portainer stack `209`, existing Traefik (`https://tiktok.kouskous.stream`)

## B. Current project status
- Overall status: Deployed & live (functional MVP+ complete; see Section J for remaining verification items)
- Current phase: Phase 9 — Final review & documentation
- Main frontend: Implemented & built cleanly
- Backend: Implemented, 12/12 unit tests passing, live E2E smoke tests passing
- Offline application: Implemented & verified zero external URLs
- Docker deployment: Built locally (`exit-tiktok:0.4.0`), deployed via Portainer (stack `209`), container healthy with RTX 4060 Ti NVENC active

## C. Repository information
- Repository location: `/home/mrjay/Desktop/apps/myrepo/tiktokCollectionDownloader`
- Current branch: `main`
- Remote: `origin` (`git@github.com:lagraviereScience/tiktokCollectionDownloader.git`)
- Base commit: `d211a67` (`Initial commit`)
- Latest local commit: `28e88f1` (`feat: implement Exit TikTok backend, frontend, offline viewer, and Docker deployment`)
- Latest pushed commit: see `git log origin/main` (pushes work again as of 2026-12-23)
- Git identity: `JL <noneOfYa@business>` (preserved)
- Working tree: Clean after recording push status

## D. Completed work
- **Backend (`src/`)**:
  - `config.rs`, `errors.rs`, `storage.rs` (path traversal sanitization & case-insensitive unique folder allocation)
  - `database.rs` (SQLite WAL schema: `users`, `sessions`, `jobs`, `job_collections`, `job_videos`)
  - `auth.rs` (Argon2id, exact 6–255 Unicode char password rule, HTTP-only SameSite=Lax Secure cookies, Origin CSRF check, sliding-window rate limiter)
  - `tiktok/discovery.rs` (strict URL/SSRF validation, `__UNIVERSAL_DATA_FOR_REHYDRATION__` parsing, paginated `/api/user/collection_list/`, honest Favorites limitation reporting)
  - `encoding/ffmpeg.rs` (`as_is`, `normal`, `aggressive` modes, FFprobe inspection, audio-priority two-pass bitrate planner with 5% + 64 KiB overhead reserve, 64 kbps AAC floor, iterative safety backoff `[0.94, 0.85, 0.74, 0.62]`, hard byte-size validation)
  - `downloads/ytdlp.rs` (safe explicit-arg `yt-dlp` enumeration & single-video download)
  - `downloads/worker.rs` (DB-backed worker pool, startup recovery of interrupted jobs without re-downloading completed videos, cancellation, SSE broadcast)
  - `archives/zip_builder.rs` (atomic streaming ZIP builder writing `archive.zip.part` -> `archive.zip`, `Stored` compression for MP4, safe archive path checks)
  - `api/{auth,discovery,health,jobs}.rs` + `main.rs` (full REST API, SSE `/api/jobs/:id/events`, HTTP Range ZIP download `/api/jobs/:id/archive`, SPA fallback, security headers)
- **Main frontend (`frontend/`)**:
  - Svelte 5 + TypeScript + Vite SPA with dark/light themes, login/registration, profile discovery, multi-collection selector (select all/deselect all), encoding & max-size controls, review summary, live SSE job progress, failure list, job history, cancel/delete, ZIP download.
- **Offline viewer (`offline-viewer/`)**:
  - Completely self-contained zero-network viewer bundled into every ZIP (`index.html`, `README.txt`, `assets/css/app.css`, `assets/js/app.js`).
  - File System Access API (`showDirectoryPicker`) + `webkitdirectory` fallback, dark/light themes, Collection grid, searchable/sortable table, vertical TikTok-style player (wheel scroll, mobile touch swipe, keyboard controls, `URL.revokeObjectURL` cleanup).
- **Infrastructure & Docs**:
  - `Dockerfile`, `docker-compose.yml`, `README.md`, `docs/ARCHITECTURE.md`, `docs/ENCODING.md`, `docs/USER_GUIDE.md`.

## E. Technical architecture
See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). No headless Chromium is required. Container runs non-root (`1000:1000`), `cap_drop: [ALL]`, `no-new-privileges:true`, persistent `/data` bind mount.

## F. TikTok discovery research (VERIFIED LIVE)
- Verified against `https://www.tiktok.com/@mrjay42__` both during reconnaissance and live through `POST https://tiktok.kouskous.stream/api/discover`:
  - Returned **14 public Collections** (`200 OK`) via `__UNIVERSAL_DATA_FOR_REHYDRATION__` + `/api/user/collection_list/`.
  - `openFavorite: false` on `@mrjay42__`: Favorites cannot be retrieved unauthenticated without TikTok login cookies; application surfaces this honestly via `favorites_note`.
  - `/api/collection/item_list/` returns HTTP 400 directly without TikTok web signatures; `yt-dlp`'s `tiktok:collection` extractor handles enumeration & downloading reliably.

## G. Encoding implementation
See [docs/ENCODING.md](docs/ENCODING.md). Verified inside production container:
- Test 4s 1080×1920 portrait video (`369,209` bytes) → `normal` `111,218` bytes, `aggressive` `78,619` bytes.

## H. Database and storage
Host directory: `/home/mrjay/Desktop/apps/tiktokCollectionDownloader` → `/data` (`database/`, `users/`, `temporary/`, `configuration/`).

## I. Testing status
| Test area | Status | Details |
|---|---|---|
| Backend compilation | Passed | `cargo build --release` in Docker builder stage |
| Backend unit tests | Passed | 12/12 passed via `cargo test --release` in Docker |
| Frontend build | Passed | `npm run build` in `node:22-alpine` |
| Encoding tests | Passed | Unit tests + live FFmpeg portrait test (`normal` & `aggressive`) |
| Download integration | Partial | Live discovery of 14 Collections verified via API & `yt-dlp --flat-playlist`; full multi-video ZIP download job not yet executed end-to-end |
| Offline app | Partial | Static audit confirmed zero external URLs; interactive browser `file://` walkthrough not yet run |
| Security checks | Passed | SSRF blocked (`400`), short password rejected (`400`), 6-char simple password accepted (`201`), HTTP-only cookie verified, `cap_drop: ALL`, non-root user `1000:1000` |
| Docker build | Passed | `exit-tiktok:0.1.0` (`sha256:2f2b9e555bc3c50bb8b8fdceeb3f081eb650c5bdf7f9181e125f08496398c897`, ~713 MB) |
| Portainer deployment | Passed | Stack `209` (`exit-tiktok`), container `Up (healthy)`, `/api/health` returns `{"database":true,"service":"exit-tiktok","status":"ok"}` |

## J. Known bugs and blockers
- **0.4.0 shipped (2026-12-27)**:
  - Default encoding changed to `preserve_source` (NO compression, prefers non-watermarked ≤ 720p H.264/best source).
  - Parallel Collection discovery (`MAX_CONCURRENT_DISCOVERY=4`), measured **3.11× speedup** (`21.29s` → `6.84s` across 4 collections / 606 videos).
  - Adaptive CPU/GPU compression scheduler (`src/encoding/resources.rs`): `/proc/stat` + `nvidia-smi`, EMA smoothing, hysteresis, `0..=8` hard cap, separate `prefer_gpu` guidance.
  - Increased adaptive downloads (`MAX_CONCURRENT_DOWNLOADS=10`, `MAX_CONCURRENT_DOWNLOADS_PER_ORIGIN=6`, `DOWNLOAD_START_INTERVAL_MS=150`, hard ceiling `20`).
  - Original inline SVG + CSS little girl miner mascot (`MinerProgress.svelte`) synced to real progress & stages, dark/light themes, `prefers-reduced-motion` support.
  - Storage audit completed: `24.75 MB` persistent data (`24,745,244` bytes), `2.4 TB` free on `/dev/sdd`.
- **Audio-only TikTok posts failed with `Stream map '0:v:0' matches no streams`**: Resolved in `0.3.1`. Added `has_video` detection and dedicated `process_audio_only()` path (stream-copies compatible AAC or transcodes MP3/oversized audio to AAC MP4 with hard `max_size_bytes` checks and an explicit warning). Verified on `@mrjay42__` `tech` items `7723658654217424142` (`.m4a/aac`) and `7719037706000403733` (`.mp3`).
- **Frontend infinite 404 polling bug**: Resolved in `0.3.0` (`JobProgress.svelte` stops `setInterval` and closes `EventSource` immediately on `404`/`401`/`403`; inline SVG favicon added to eliminate `/favicon.ico` 404s).
- **8x concurrent NVENC session cap**: Measured inside production container on RTX 4060 Ti (driver `550.163.01`) — 6/8 simultaneous `h264_nvenc` sessions succeeded while 2 returned `OpenEncodeSessionEx failed: incompatible client key (21)`. Handled automatically by seamless CPU `libx264` fallback inside the same global compression slot (`active_gpu + active_cpu <= 8`).
- **Cancelled jobs kept encoding**: Resolved in `0.2.1`. Updated in `0.3.0` to use per-job `CancellationToken`s with clean unregister (eliminates cancelled `HashSet` leak).
- **TLS certificate on `tiktok.kouskous.stream`**: Resolved 2026-12-23. The ISP box had stopped forwarding port 80, so ACME HTTP-01 timed out. `myresolver` in Traefik (Portainer stack `7`) now uses TLS-ALPN-01 on port 443. Port 80 is still not forwarded, so plain `http://` URLs do not reach Traefik from the internet.
- **Git push**: SSH authentication to GitHub works again as of 2026-12-23.
- **Full end-to-end video download → encode → ZIP → offline browser playback test** should be executed with a real small Collection to verify every stage together.
- **TikTok Favorites**: Unavailable unauthenticated when `openFavorite` is false or TikTok omits `itemList`.
- **Rust/WASM**: Not added to avoid unnecessary build complexity; can be added later if client-side preview calculations need it.

## K. Deployment status
- Dockerfile: Exists (`Dockerfile`)
- Local image: Built (`exit-tiktok:0.4.0`, `sha256:fce5a0e0c11770cad06b945cf99993cc83e7ef4a07c8f`)
- Compose file: Exists (`docker-compose.yml`, `pull_policy: never`, no `build:` directive)
- Portainer stack: Created (`209`, name `exit-tiktok`, endpoint `6`)
- Traefik: Configured via labels on existing `traefik_public` network (Traefik stack `7` modified 2026-12-23: ACME challenge type only)
- Health: `Up (healthy)` on `127.0.0.1:8080/api/health`
- HTTPS: Valid Let's Encrypt certificate, expires 2027-03-23, renewed automatically by Traefik

## L. Infrastructure constraints
- Portainer URL: `http://localhost:9999` (endpoint `6`)
- Portainer token location: `/home/mrjay/.config/portainer.token` (never print/commit)
- Persistent data dir: `/home/mrjay/Desktop/apps/tiktokCollectionDownloader`
- Source repo: `/home/mrjay/Desktop/apps/myrepo/tiktokCollectionDownloader`
- Target domain: `https://tiktok.kouskous.stream`

## M. Immediate next steps
1. Restore the port 80 forward (TCP 80 to `192.168.1.42:80`) on the ISP box if external HTTP to HTTPS redirection is wanted.
2. Run a full end-to-end archive job with a small public TikTok Collection (including testing a hard max size like `2.0 MB`), download the ZIP, extract it offline, and verify playback & swipe navigation in Chrome and Firefox.
3. Add automated integration tests for worker restart recovery and oversized-video rejection.

## N. Instructions to the next agent
- Read `README.md` and `TAKEOVER.MD` completely.
- Inspect `git status` and latest commits.
- Preserve existing user data (`/home/mrjay/Desktop/apps/tiktokCollectionDownloader`), Portainer stacks, and Git identity.
- Never print or commit `/home/mrjay/.config/portainer.token`.
- Update `TAKEOVER.MD` after any further milestone.

## O. Handoff metadata
- Date: 2026-12-23
- Reason: Core application implemented, tested, built, deployed, and committed
- Credit status: Numerical credit balance not exposed by environment
- Branch: `main`
- Working tree: Clean after final commit
