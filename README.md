# Exit TikTok

Self-hosted web application that lets users archive selected public TikTok Collections into a single ZIP file with a completely offline, self-contained video viewer.

## Features

- **Simple accounts** — login + password only (6–255 characters, no complexity rules, Argon2id hashing, HTTP-only session cookies, CSRF origin verification, rate limiting).
- **Real public Collection discovery** — discovers public Collections via TikTok profile metadata (`__UNIVERSAL_DATA_FOR_REHYDRATION__`) and `/api/user/collection_list/`, then enumerates and downloads videos using `yt-dlp`'s `tiktok:collection` extractor. No headless Chromium or personal TikTok login required.
- **Encoding profiles, H.264 compatibility mode & hard per-video size limit** — `Original (no compression)` default, `As is`, `Normal`, and `Aggressive` modes, optional **Avoid H.265 (maximum compatibility)** (prefers H.264/AVC and converts HEVC/non-H.264 to H.264 `yuv420p` preserving full resolution and aspect ratio), plus an optional hard per-video ceiling in decimal MB (`1 MB = 1,000,000 bytes`) enforced via FFprobe + audio-priority encoding + byte-size verification.
- **Persistent asynchronous jobs, unified progress & 3-act miner animation** — SQLite-backed worker queue that starts downloading videos and fetching comments as soon as each Collection is discovered (without waiting for all Collections). Unified monotonic progress covers video processing, comment extraction/replies, and ZIP packaging/validation — never reaching `100%` until the final ZIP is written, reopened, validated, and atomically published. Live SSE progress drives an articulated girl miner rig, striped ZIP packaging bar, gold-nugget-to-ZIP morph, and cart-pushing mine exit.
- **Remembered TikTok profiles & accessible autocomplete** — each registered user's valid submitted TikTok profile URLs are normalized, deduplicated, and stored per account in SQLite (up to `MAX_RECENT_PROFILES`, default `20`, most recently used first, cascade-deleted with the account). Focusing the input opens a WAI-ARIA APG combobox (`ArrowUp`/`ArrowDown`/`Enter`/`Escape`/`Tab`) with live filtering, discreet per-entry removal, and inline two-step clear history.
- **WCAG 2.2 AA accessibility hardening** — skip-to-content links, high-contrast dark & light tokens (`>= 4.5:1` text, `>= 3.0:1` control borders), keyboard-operable radio cards & tabs, modal focus trapping & background `inert` in the offline viewer, live status announcements, target-size minimums, `prefers-reduced-motion` support, and full audit report in [docs/ACCESSIBILITY_AUDIT.md](docs/ACCESSIBILITY_AUDIT.md).
- **Built-in Help & Free Software credits** — top-right **Help** guide and footer **This Was Made Possible With Free Software** page with verified official project links and licenses.
- **Streaming ZIP archives** — per-Collection folders, sanitized unique filenames, `manifest.json`, and HTTP Range-capable downloads (`206 Partial Content`).
- **Text comments & replies archiving (enabled by default)** — preserves publicly accessible text comments and nested replies from arbitrary public TikTok videos alongside the videos using a modular pure-Rust `CommentProvider` (`src/comments/`), bounded global `CommentScheduler`, cursor pagination, text-only filtering (omitting image/GIF/sticker attachments and profile pictures), atomic `comments/<video_id>.json` storage, and strict failure isolation so comment errors never fail video downloads.
- **Author profile archiving & ReplicatedBio (`v0.12.0` / `v0.14.0`)** — extracts each unique creator's public TikTok profile once per archive (deduplicated by numeric TikTok user ID or normalized handle via bounded SSRF-safe HTTP), storing biography text, profile URL, public links, and expanded Linktree/Beacons/Bio.site/Carrd links inside centralized `authors/<author_id>.json` and lazy classic `authors/<author_id>.js` scripts without ever failing video downloads on profile/Linktree errors. Clicking any creator name anywhere in LocalApp opens their offline **ReplicatedBio** view, now enriched with structured Linktree platform/category/confidence/domain/group/duplicate badges and SHA-256 provenance.
- **Linktree structured research engine & longitudinal snapshots (`v0.14.0` / `v0.15.0`)** — modular `src/linktree/` package verified live with Rust `reqwest 0.12` (`rustls-tls`) returning `HTTP 200 OK` from Linktree with zero stealth or TLS spoofing. Features 5-strategy parsing (`__NEXT_DATA__`, raw JSON import with schema validation, balanced-brace hydration JSON, JSON-LD `@graph`/`significantLink`/`sameAs`, semantic HTML with script/style stripping & order-independent attributes), explicit completeness diagnostics (`strategies_attempted`, `truncated`, `notes` vs `warnings`, password-protection detection), **full Mozilla Public Suffix List** (`psl = "2"`), 35+ platform classification registry with `CLASSIFIER_VERSION` & offline `reclassify_link_record()`, bounded LRU+TTL cache with singleflight request coalescing & working conditional `ETag`/`Last-Modified` (`304 Not Modified`), 11-state missing-data status model (including `not_found` for `404`/`410`), append-only SQLite tables (`linktree_snapshots` + `linktree_links`), crash-recoverable `job_authors.linktree_status`, single-fetch deduplication, and hardened manual import (`POST /api/linktree/import`). Archives bundle RFC 4180 CRLF formula-safe, pseudonymized-by-default `research/{authors.csv,linktree_profiles.csv,linktree_links.csv,platform_summary.csv,data_dictionary.json,linktree_dataset.json,linktree_dataset.js}` (`schema_version: 4` / `schemaVersion: 3`).
- **Your Statistics dashboard inside LocalApp (`v0.12.0` / `v0.14.0`)** — explores archived Collections completely offline across 8 sections (**Overview**, **Timeline & Activity**, **Authors & Accounts** with Author × Collection heatmap matrix, **Collections**, **Themes & Topics** transparently inferred locally, **Hashtags & Keywords** with co-occurrence pairs, **Content & Storage Insights**, and **Linktree & External Presence** with explicit denominators, missing-data breakdown, platform co-occurrence, position analysis, duplicate retention, longitudinal diffs, and local Blob CSV/JSON/Data-Dictionary exports with pseudonymization ON by default).
- **Fully offline viewer inside every ZIP (automatic zero-click startup)** — extract the ZIP and double-click `index.html`: LocalApp loads `./archive-index.js` directly (no folder picker, no drag-and-drop, no server, no internet) and streams videos directly via relative `<video src="./collections/...">` paths with zero file copying or full-file memory buffering. Comments lazy-load via classic `./comments/<video_id>.js` scripts (`./comments/<video_id>.json` and `manifest.json` are preserved for interoperability). An optional top-right **Menu** (**Open another archive...**, **About this archive**, **Help**) preserves folder selection and drag-and-drop for switching archives or opening older ZIPs.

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
├── users/<user-id>/jobs/<job-id>/{downloads,processed,comments,manifest}/archive.zip
├── temporary/
└── configuration/
```

## Build & Deploy

```bash
# Build local production image (runs Rust unit tests in builder stage)
docker build -t exit-tiktok:0.15.0 .

# Deploy via Portainer using docker-compose.yml (pull_policy: never, no build directive)
```

## Documentation

- [Architecture](docs/ARCHITECTURE.md)
- [Accessibility Audit (WCAG 2.2 AA)](docs/ACCESSIBILITY_AUDIT.md)
- [Encoding & Max File Size](docs/ENCODING.md)
- [User Guide](docs/USER_GUIDE.md)
- [Agent Handoff](TAKEOVER.MD)

## Legal notice

Users must have the necessary rights or authorization to archive the content they select and remain responsible for respecting applicable platform rules and copyright.
