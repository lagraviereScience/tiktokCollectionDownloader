# Exit TikTok — Architecture

## Component diagram

```mermaid
flowchart LR
    Browser["User Browser"] -->|HTTPS| Traefik["Traefik Reverse Proxy"]
    Traefik -->|HTTP :8080| Backend["Rust Axum Backend"]
    Backend -->|Serves| SPA["Svelte 5 SPA"]
    Backend -->|Reads/Writes| SQLite[("SQLite /data/database/exit-tiktok.db")]
    Backend -->|Owns| Worker["Persistent Background Worker"]
    Worker -->|Discovers/Downloads| Ytdlp["yt-dlp (tiktok:collection)"]
    Worker -->|Probes/Encodes| FFmpeg["FFmpeg & FFprobe"]
    Worker -->|Streams| ZIP["archive.zip + offline-viewer"]
    ZIP -->|Stored in| Data["/data/users/<id>/jobs/<id>"]
```

## Authentication & Security
- Passwords validated as 6..=255 Unicode scalar values (`chars().count()` on backend, `Array.from().length` on frontend), hashed with Argon2id.
- Random 256-bit session tokens stored as SHA-256 hashes in `sessions`.
- Cookies set `HttpOnly`, `SameSite=Lax`, and `Secure` (production).
- Origin header verified on state-changing requests; sliding-window rate limiter guards `/api/auth/login` and `/api/auth/register`.
- Strict URL allow-listing prevents SSRF and arbitrary URL downloads; `yt-dlp` and `ffmpeg` always invoked via explicit argument lists (no shell).
- Every job and ZIP endpoint filters strictly by `user_id` ownership.

## Persistent Job Lifecycle

```mermaid
stateDiagram-v2
    [*] --> queued
    queued --> discovering
    discovering --> downloading
    downloading --> encoding
    encoding --> downloading
    encoding --> packaging
    packaging --> completed
    packaging --> completed_with_warnings
    discovering --> failed
    downloading --> failed
    encoding --> failed
    packaging --> failed
    queued --> cancelled
    discovering --> cancelled
    downloading --> cancelled
    encoding --> cancelled
```

On container startup, `recover_interrupted_jobs()` resets any job in `discovering`, `downloading`, `encoding`, or `packaging` back to `queued` and resets in-flight videos to `pending`, while keeping already-completed videos intact so work is never duplicated.

## 24-Hour Artifact Retention Policy
- Every terminal job (`completed`, `completed_with_warnings`, `failed`, `cancelled`) persists `artifacts_expire_at = finished_at + 86400s` (UTC, fixed — never reset on login, history view, or ZIP download).
- Cleanup runs once on application startup (catching jobs that expired while offline) and automatically every `RETENTION_CLEANUP_INTERVAL_SECS` (default `600`s / 10 min) independently of user sessions.
- Physical deletion removes only `<DATA_DIR>/users/<user_id>/jobs/<job_id>/` after canonical containment checks and without following symlinks.
- Database job history and user accounts are preserved (`archive_ready = 0`, `artifacts_deleted_at = <utc>`, `artifacts_status = 'deleted'`). Expired downloads return HTTP `410 Gone`.
- Active, queued, and recoverable interrupted jobs are strictly excluded from cleanup.
- Existing terminal jobs without a reliable `finished_at` timestamp are conservatively skipped during backfill migration.

## API Endpoints
- `GET /api/health` — database health probe
- `POST /api/auth/register`, `POST /api/auth/login`, `POST /api/auth/logout`, `GET /api/auth/me`, `DELETE /api/auth/account`
- `POST /api/discover` — public TikTok Collection discovery
- `POST /api/jobs`, `GET /api/jobs`, `GET /api/jobs/:id`, `DELETE /api/jobs/:id`
- `POST /api/jobs/:id/cancel`
- `GET /api/jobs/:id/events` — Server-Sent Events stream
- `GET /api/jobs/:id/archive` — Range-capable ZIP download
