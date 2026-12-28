# Exit TikTok — Project Status & Agent Handoff (`TAKEOVER.MD`)

## A. Project overview
Exit TikTok is a production-deployed, self-hosted web application that archives selected public TikTok Collections into a single ZIP file containing per-Collection folders, `manifest.json`, and a completely offline, self-contained HTML/CSS/JS video viewer.

Mandatory stack implemented:
- Backend: Rust (`axum`, `tokio`, `sqlx`/SQLite, `argon2`, `reqwest`, `zip`)
- Main frontend: Svelte 5 + TypeScript + Vite
- Offline viewer: Self-contained HTML/CSS/JS inside every ZIP (zero external network calls)
- Downloading: `yt-dlp` 2026.12.12 with `curl_cffi` impersonation (`tiktok:collection` extractor)
- Media processing: `ffmpeg` + `ffprobe` (5.1.9 in container)
- Deployment: Multi-stage Docker image (`exit-tiktok:0.14.0`), Docker Compose (`pull_policy: never`, `runtime: nvidia`), Portainer stack `209`, existing Traefik (`https://tiktok.kouskous.stream`)

## B. Current project status
- Overall status: Deployed & live (`exit-tiktok:0.14.0` healthy)
- Current phase: v0.14.0 Linktree structured extraction engine, longitudinal snapshots, pseudonymized-by-default research CSV/JSON/Data-Dictionary exports, **Linktree & External Presence** stats tab, and enriched ReplicatedBio deployed and verified live
- Main frontend: Unchanged from `0.10.0` (WCAG 2.2 AA hardened, `impeccable detect` returns `[]`)
- Backend: Added modular `src/linktree/{mod,models,classifier,parser,fetcher,exports}.rs`, `src/api/linktree.rs`, SQLite `linktree_snapshots` & `linktree_links` tables, worker integration, and ZIP `research/` packaging (`schema_version: 4` / `schemaVersion: 3`); `66/66` release unit tests passing
- Offline application: Added `offline-viewer/assets/js/linktree_stats.js` (**Linktree & External Presence** 8th stats tab with explicit denominators, 10-status missing-data chart/table, histogram, platform prevalence/position/co-occurrence/duplicate tables, destination categories, registrable domains, longitudinal diffs, local Blob CSV/JSON/Data-Dictionary exports with pseudonymization ON by default) and enriched `authors.js` ReplicatedBio metadata badges; verified via Node ground-truth tests and Firefox `153.9.0esr` (`file://`, dark/light/mobile)
- Docker deployment: Built locally (`exit-tiktok:0.14.0`, `56a178769e14`, `719MB`), rollback image `exit-tiktok:0.13.0` (`ed6a74a34f8c`, `718MB`), deployed via Portainer stack `209` (`979d4000bff8`), `impeccable doctor` reports `No drift found. Every artifact matches what this version reads.`

## C. Repository information
- Repository location: `/home/mrjay/Desktop/apps/myrepo/tiktokCollectionDownloader`
- Current branch: `main`
- Remote: `origin` (`git@github.com:lagraviereScience/tiktokCollectionDownloader.git`)
- Base commit: `d211a67` (`Initial commit`)
- Previous commits: `4c3f406` (`0.13.0`), `902beb1` (`0.12.0`), `7ede78b` (`0.11.0`), `8e0dd0b` (`0.10.0`), `ac75d42` (`0.9.0`), `ba61b69` (`0.8.0`), `fec8dd9`, `a5e9169` (`0.7.0`), `e72952b` (`0.6.0`), `a045ac5` (`0.5.0`), `c4b96c9` (`0.4.0`), `0a3aaf0` (`0.3.1`), `659a095` (`0.3.0`), `11402b3` (`0.2.1`)
- Latest pushed commit on `origin/main`: synchronized via permanent `~/.ssh/config` `Host github.com` block
- Git identity: `JL <noneOfYa@business>` (preserved)
- Working tree: Clean after committing v0.14.0 changes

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
| Backend unit tests | Passed | 66/66 passed via `cargo test --release` in Docker (`exit-tiktok:0.14.0`) |
| Frontend build | Passed | `npm run build` in `node:22-alpine` |
| Encoding tests | Passed | Unit tests + live FFmpeg portrait test (`normal` & `aggressive`) |
| Download integration | Partial | Live discovery of 14 Collections verified via API & `yt-dlp --flat-playlist`; full multi-video ZIP download job not yet executed end-to-end |
| Offline app | Partial | Static audit confirmed zero external URLs; interactive browser `file://` walkthrough not yet run |
| Security checks | Passed | SSRF blocked (`400`), short password rejected (`400`), 6-char simple password accepted (`201`), HTTP-only cookie verified, `cap_drop: ALL`, non-root user `1000:1000` |
| Docker build | Passed | `exit-tiktok:0.14.0` (`56a178769e14`, `719MB`); rollback `exit-tiktok:0.13.0` (`ed6a74a34f8c`, `718MB`) |
| Portainer deployment | Passed | Stack `209` (`exit-tiktok`), container `Up (healthy)`, `/api/health` returns `{"database":true,"service":"exit-tiktok","status":"ok"}` |

## J. Known bugs and blockers
- **0.14.0 shipped (2026-12-28)**:
  - **Linktree HTTP 403 root-cause finding**: Python `urllib` received `HTTP 403 server=Varnish` even on `robots.txt` with an honest UA, whereas standard `curl` (no stealth, no impersonation, no cookies) received `HTTP 200 OK` (268 KB, `ETag` present) on both `--http1.1` and `--http2` from both host and inside the Docker container. Linktree offers no general-purpose public REST API for reading arbitrary profiles. Accordingly, Exit TikTok uses an honest SSRF-safe `reqwest` client (zero stealth/impersonation/CAPTCHA bypass) plus an authorized manual import endpoint (`POST /api/linktree/import`) for legitimately obtained public HTML/JSON.
  - **Modular `src/linktree/` engine**: 10-state `LinktreeExtractionStatus`, `PlatformConfidence`, embedded common PSL subset + 35+ platform registry (`classifier.rs`), 5-strategy parser (`__NEXT_DATA__`, raw JSON import, generic hydration JSON, JSON-LD, semantic HTML + OG/canonical fallback), duplicate retention (`is_duplicate`/`duplicate_of_id`), conditional `ETag`/`Last-Modified` cache (`304 Not Modified`), per-domain pacing, SHA-256 provenance, RFC 4180 CSV + Data Dictionary exports (`exports.rs`), append-only SQLite tables (`linktree_snapshots` + `linktree_links`), and longitudinal diffs.
  - **Archive & LocalApp**: `ArchiveManifest` `schema_version: 4`, `ArchiveIndex` `schemaVersion: 3`, packs `research/{authors.csv,linktree_profiles.csv,linktree_links.csv,platform_summary.csv,data_dictionary.json,linktree_dataset.json,linktree_dataset.js}` pseudonymized by default. LocalApp gains **Linktree & External Presence** 8th tab inside **Your Statistics** and enriched **ReplicatedBio** badges. Verified via `66/66` release unit tests, Node ground-truth assertions, Firefox `153.9.0esr` `file://` dark/light/mobile screenshots (caught & fixed 10-column table clipping, `≥` typography, and distinct status bar colors), `impeccable detect --json --changed` (`[]`), and `impeccable doctor` (`No drift found`).
  - **Remaining limitations**: `reqwest` (`rustls-tls`) has not yet run an end-to-end archive job against a live TikTok Collection containing Linktree creators; the PSL table covers common ccTLDs/multi-tenant hosting suffixes rather than the full Mozilla PSL; Chrome/Chromium/Edge interactive `file://` checks unavailable on this headless Linux host.
- **0.13.0 shipped (2026-12-28)**:
  - **Independent ECC audits (`security-reviewer` + `rust-reviewer`)**: identified and fixed DNS-rebinding TOCTOU, missing IPv4/IPv6 transition blocks, invalid JSON escape `<\!--` in `escape_json_for_js()`, unknown-author collision (`unknown` / `author-unknown` + `unknownAuthorVideos: 0`), missing DB uniqueness indexes, non-atomic blocking author JSON writes, unchecked `.unwrap()`s, incomplete `validate_archive_zip()`, `handle:` vs `id:` author split, metadata/link merge loss, `decode_basic_entities` double-unescape, un-decoded `href`, unvalidated TikTok handle URLs, `classify_ytdlp_error` bare numeric substring matching, and `parse_publication_date` calendar validation.
  - **SSRF & Archive Hardening**: pinned `SafeDnsResolver` (`reqwest::dns::Resolve`), `.no_proxy()`, IPv6 global-unicast allowlist, full IPv4 reserved blocklist, ports `80`/`443` only, HTTPS→HTTP downgrade block, redirect host allowlist, `Accept-Encoding: identity`, `Content-Type` allowlist, overall deadlines, sanitized user-facing error strings, `\u003c`/`\u003e` valid RFC 8259 JS escaping + round-trip test, `Object.create(null)` wrappers, ZIP `fsync`, duplicate-entry detection, required LocalApp asset checks, and bounded JSON/schema/count validation across manifest, index, stats, authors, and comments.
  - **Statistics & ReplicatedBio Validation**: verified in Node against ground-truth dataset (unique vs. membership dedup, exact timestamp vs. date-only hour exclusion, video-vs-ZIP compression savings wording, numeric column sorting via `aria-sort`, URL safety helpers, `1,000` videos `46.7ms` cold / `5.6ms` warm, `10,000` videos `309.8ms` cold / `15.4ms` warm). Fixed vertical bar chart scaling (`max-height: 240px`) and duplicate integer Y-ticks (`0/1/1` → `0/1`) caught in real Firefox `153.9.0esr` screenshots across all views (dark/light, desktop/390px mobile, XSS bio payload rendered literally as text).
  - **Impeccable setup & doctor**: initial `impeccable doctor` flagged `hook-not-installed [.agents/hooks.json]`. Ran `impeccable hooks on` (creating `.impeccable/config.json`, gitignoring `.impeccable/config.local.json` and `.impeccable/hook.cache.json`). Final `impeccable doctor` reports `No drift found. Every artifact matches what this version reads.` and `impeccable detect --json --changed` returns `[]`.
  - **Remaining limitations**: Linktree may return HTTP 403 without browser TLS impersonation (original URL preserved honestly with `unavailable` status); TikTok does not expose bookmark/save dates; Chrome/Chromium/Edge unavailable on this headless Linux host (verified on Firefox `153.9.0esr`); `Cargo.lock` not committed (existing repo policy); `PRODUCT.md` / `DESIGN.md` not created interactively (`init`/`document` are interactive commands).
- **0.12.0 shipped (2026-12-28)**:
  - **Author profile archiving (`src/authors/`, `src/downloads/ytdlp.rs`, `src/database.rs`, `src/downloads/worker.rs`)**: modular SSRF-safe extractor (`mod.rs`, `ssrf.rs`, `links.rs`, `extractor.rs`), expands `linktr.ee`/`beacons.ai`/`bio.site`/`*.carrd.co` (capped at 2 aggregator pages/author; preserves original link on 403/network errors), deduplicates per archive via numeric `tiktok_user_id` (`id:<uid>`) or `handle:<lowercase>`, fetches each unique author once per job (`MAX_CONCURRENT_AUTHORS=3`, `AUTHOR_START_INTERVAL_MS=300`), preserves non-empty `bio`/`links_json`, never fails video downloads on profile errors, crash-recovers `fetching` → `pending`.
  - **Centralized archive artifacts (`src/archives/zip_builder.rs`)**: `ArchiveManifest` `schema_version: 3`, `ArchiveIndex` `schemaVersion: 2`, emits `authors/<id>.{json,js}` and `statistics/summary.{json,js}`, validated atomically in `validate_archive_zip()`. All files under `jobs/<job_id>/authors/` are automatically removed by the 24-hour retention policy.
  - **ReplicatedBio & Your Statistics (`offline-viewer/assets/js/{authors,stats,app}.js`, `index.html`, `assets/css/app.css`)**: single reusable `ExitTikTokAuthorsUI.createAuthorLink()` helper on every displayed author name; Authors directory; ReplicatedBio view (verified badge, snapshot date, multi-line bio with safe DOM linkification, grouped links, archive KPIs, clickable Collection chips, author's videos table); Your Statistics dashboard (7 sections pairing interactive pure-SVG charts + sortable/filterable/paginated tables, Author × Collection heatmap matrix, transparent rule-based multilingual inferred themes, honest publication-vs-save-date notice, multilingual stop-word keyword extraction, hashtag co-occurrence, global filters, drilldown playback). Backward compatible with `schemaVersion: 1` archives.
  - **Verification**: `56/56` release unit tests, `node --check` on all 3 offline JS files, zero external URLs/CDNs/libraries, `impeccable detect --json --changed` → `[]`, real Mozilla Firefox 153.9.0esr `file://` screenshots inspected across dark & light themes (caught and fixed `heatmap-row-head` `document.createElement` arg, desktop `.table-controls` wrap, and singular/plural note). Live container `9538146ce8c8` verified healthy with RTX 4060 Ti NVENC and SQLite `job_authors` migration complete.
  - **Known limitations**: Linktree returns HTTP 403 to plain HTTP clients without Chrome TLS impersonation (original URL is preserved honestly with `unavailable` status); TikTok does not expose bookmark/save timestamps (Timeline uses publication dates only and reports missing dates explicitly); Chrome/Chromium/Edge interactive `file://` checks unavailable on this headless Linux host.
- **0.11.0 shipped (2026-12-27)**:
  - **Automatic LocalApp loading via `archive-index.js` (`src/archives/zip_builder.rs`)**: every new ZIP emits `archive-index.js` (`window.ExitTikTokArchive = ...;`) derived from `ArchiveManifest` with strictly relative `./collections/...` paths, unique ID checks, safe path checks (rejecting leading `/`, `\`, `\0`, `..`, `:`), and `escape_json_for_js()` escaping `</`, `<!--`, `\u{2028}`, `\u{2029}`.
  - **Lazy classic-script comments (`comments/<video_id>.js`)**: emitted alongside preserved `comments/<video_id>.json` so LocalApp lazy-loads comments on demand under `file://` without `fetch()` or CORS issues, caching up to 25 videos and deleting the temporary global reference + `<script>` node after load.
  - **Direct native video playback & optional top Menu (`offline-viewer/`)**: `index.html` loads `./archive-index.js` before `assets/js/app.js`, validates the index, and streams videos directly via `videoEl.src = toSafeRelativeUrl(video.path)` (zero file copy / Blob / ArrayBuffer). Top-right **Menu** houses **Open another archive...**, **About this archive**, and **Help**. Missing `archive-index.js` (older ZIPs) falls back gracefully to the manual folder loader. Drag-and-drop listeners activate only while the manual loader view is visible.
  - **Real Firefox `file://` visual verification**: tested with `Mozilla Firefox 153.9.0esr --headless --screenshot` under `file://` — confirmed instant auto-load into Collections AND graceful legacy fallback. Visual inspection caught a light-mode dark transition flash on the `Menu` button, fixed with a synchronous `<head>` theme init script; stacked `Favorites` badge above title (`display: table`).
  - **Live production job recovery**: active job `e610a993-c521-4b6d-bac2-38b7ae0bc717` (`3,037/3,039` videos completed, `1,386` comment sets / `381,510` comments completed) cleanly recovered on startup so it will finish its remaining comments and package the final ZIP with the new `0.11.0` automatic `archive-index.js` LocalApp.
  - **Remaining browser checks**: Chrome, Chromium, Edge, and Windows Firefox interactive `file://` playback tests were unavailable on this headless Linux host (only Firefox 153.9.0esr is installed).
- **0.10.0 shipped (2026-12-27)**:
  - **Remembered TikTok profiles (`src/api/recent_profiles.rs`, `src/database.rs`, `src/api/discovery.rs`, `src/config.rs`)**: new `user_recent_profiles` SQLite table (`UNIQUE(user_id, profile_url)`, `ON DELETE CASCADE`), `GET/POST/DELETE /api/profiles/recent` + `DELETE /api/profiles/recent/:id`, strict `validate_profile_url()` normalization/SSRF protection, `MAX_RECENT_PROFILES=20`, most-recently-used ordering, records valid submissions on discovery success and transient `BadGateway`.
  - **Accessible autocomplete (`ProfileUrlCombobox.svelte`)**: WAI-ARIA APG editable combobox with listbox (`role="combobox"`, `aria-activedescendant`, `scrollIntoView`, `ArrowUp`/`ArrowDown`/`Enter`/`Escape`/`Tab`, live client-side filtering on username/URL/display name, no auto-submit on selection, sibling remove buttons, inline confirm clear history).
  - **WCAG 2.2 AA audit & remediation (`docs/ACCESSIBILITY_AUDIT.md`)**: invoked ECC `a11y-architect` subagent + Impeccable detector + exact Python contrast audit; fixed all 3 P0 blockers (keyboard-unreachable encoding radios, `JobHistory` nested interactive `role="button"` + Enter bubbling bug, `offline-viewer` modal focus trap/restore/`inert`), dark `#fff` on `#e56a4f` contrast (`3.23:1` → `--accent-fg: #140b09` `6.02:1`), light `--accent-text` (`>= 5.02:1`), `--border-control` (`>= 3.24:1` SC 1.4.11), `AuthView` APG Tabs + Show/Hide password toggle, skip links, `scroll-padding-top`, live status regions, `<fieldset>`/`<legend>`, `<table caption/scope>` + play buttons, dynamic toggle labels, slider `aria-valuetext`, reply `aria-expanded`/`aria-controls` & target sizes, reduced motion, and 320px reflow. `impeccable detect --json --changed` returns `[]` (0 findings).
  - **Remaining a11y limitations**: live interactive screen-reader testing (Orca/NVDA/VoiceOver) and automated axe/Lighthouse browser runs were not available in this headless Linux environment; video captions are not archived from TikTok.
- **0.9.0 shipped (2026-12-27)**:
  - **Immediate 3-workstream concurrency (`src/downloads/worker.rs`)**: `pipeline_tasks: JoinSet<()>` now starts *before* Collection discovery. As soon as each Collection finishes discovery (and immediately for already-discovered rows on crash recovery), every video spawns `tokio::join!(video_fut, comment_fut)` so downloads, optional compression, and comment/reply extraction overlap from the first discovered Collection.
  - **Accurate active comment counter**: added `comment_video_sem: Arc<Semaphore>` (`MAX_CONCURRENT_COMMENTS`) acquired *before* marking `comment_status = 'fetching'`, leaving queued rows accurately as `'pending'`.
  - **Unified monotonic progress (`compute_unified_progress()` + `src/database.rs` + `src/api/jobs.rs`)**: added `overall_progress`, `video_progress`, `comment_progress`, `packaging_progress`, and `archive_validated` on `jobs` (plus `JobEvent` and `JobSummary`). Weighted `65% / 20% / 15%` with comments enabled (`82% / 18%` without). Switches denominator from `reported_total.max(discovered_total)` during discovery to `discovered_total` once all Collections complete discovery.
  - **Atomic ZIP progress & integrity validation (`src/archives/zip_builder.rs`)**: `build_archive_zip()` streams throttled byte progress (`0..92%`), transitions the job to `'validating'` (`96%`), reopens `archive.zip.part` to validate non-zero size, central directory, valid JSON `manifest.json`, `index.html`, and every video & comment entry before atomic rename, deleting the temp file on any error. `overall_progress` is strictly clamped `<= 99.0` until `archive_ready = 1 AND archive_validated = 1`, and `GET /api/jobs/:id/archive` requires both flags.
  - **Recovery & retention**: `recover_interrupted_jobs()` recovers `'validating'` jobs too, removes orphaned `archive.zip.part`, clears `archive_ready`/`archive_validated`, and resets `packaging_progress = 0`. `retention.rs` excludes `'validating'` automatically.
  - **Frontend (`JobProgress.svelte`, `MinerProgress.svelte`, `JobHistory.svelte`, `types.ts`, `format.ts`)**: switched from video-only percent to backend-authoritative `overallPercent` (never displays `100%` until validated & complete), added compact Videos/Comments/ZIP breakdown chips, animated striped bar during `packaging` & `validating`, honest packaging banner adapted to `include_comments`, miner pushing ZIP icon through `validating` too, and download link gated on `archive_ready && archive_validated`.
  - **Fixed `sqlx::FromRow` arity limit**: replaced the 18-column tuple in `emit()` with a clean `JobEventRow` struct.
- **0.8.0 shipped (2026-12-27)**:
  - **Articulated 3-act miner rig (`MinerProgress.svelte`)**: fixed the SVG `transform` + CSS `transform-origin` bug that detached the arm/pickaxe by wrapping every rotating joint (`torso`, `head`, `upper-arm`, `forearm`, `wrist`, `back-arm`, `legs`, `wheels`) in an outer `<g transform="translate(x,y)">` with an inner rotating `<g>` at `(0,0)`. The pickaxe shaft passes straight through the gripping fist center rendered over the shaft.
  - **Packaging exit & gold-to-ZIP morph (`MinerProgress.svelte`)**: on backend `status === 'packaging'`, pickaxe tucks behind the backpack, miner flips smoothly left to grip the cart push bar, leans forward, walks with reverse-spinning spoked wheels, and pushes the cart back to the sunlit `EXIT` arch (`x=168`). Simultaneously all accumulated gold nuggets glow, converge to cart center, shrink/merge, and reveal ONE green ZIP icon with zipper detail (preserving real `completed_videos` count). Celebrates at `x=152` on `completed` (green check) or `completed_with_warnings` (amber `!`).
  - **Authoritative packaging progress (`JobProgress.svelte`)**: strictly driven by backend `detail.status === 'packaging'` (not `percent === 100`). Shows full-width animated diagonal striped bar (indeterminate, no fake ZIP percentage) and clear messages for packaging vs ready.
  - **Offline progressive access (`offline-viewer/`)**: silently attempts `fetch('./manifest.json')` first (succeeds only where same-origin relative reads are allowed; blocked on standard `file://` in Firefox/Chrome/Edge), features a prominent zero-copy **directory drag-and-drop** zone (`getAsFileSystemHandle()` + recursive `webkitGetAsEntry()` `readEntries()` loop), validates `manifest.json` & `collections/`, supports dropping `collections/` directly with honest notice, supports cancellation/archive switching, keeps `showDirectoryPicker()` + `webkitdirectory` fallback, zero external URLs, zero full-video memory buffering.
- **0.7.0 shipped (2026-12-27)**:
  - **Aspect-ratio root cause & fix (`offline-viewer/`)**: FFprobe on real archived videos (`1080×1920`, `720×1280`, `576×1024`) confirmed clean `SAR 1:1`, `DAR 9:16`, zero rotation bugs. Cropping came from `.player-stage` using `display: grid` without `minmax(0, 1fr)` (letting the implicit grid row expand past viewport height and clip inside `overflow: hidden`) plus `.player-meta` overlapping the lower video edge. Replaced with flex `.player-viewport` (`min-width: 0; min-height: 0;`) + `.video-el` (`width: 100%; height: 100%; object-fit: contain;`), moved `.player-meta-bar` below the viewport, added fullscreen toggle (`F`), `loadedmetadata` orientation/dimension detection, audio-only card for `none/aac`, and explicit H.265/HEVC error guidance on `MediaError`.
  - **H.265 research & real archive finding**: 34/44 videos (`77%`) in archive `bab1ea69-e8f2-4956-acde-3297ea946f70` were `hevc/aac` because `yt-dlp` reports TikTok H.264 as `vcodec=h264` (missed by `vcodec^=avc`) and portrait `576×1024`/`720×1280` videos exceed `height<=720`. Bundled WASM HEVC decoders (`ffmpeg.wasm`: 25–35 MB, OOM risk, requires `COOP`/`COEP` `SharedArrayBuffer` unavailable on `file://`; `libde265` WASM: video-only, single-threaded A/V sync risk + patent caveats) are not sufficiently reliable on `file://index.html`.
  - **Implemented `Avoid H.265 (maximum compatibility)` (Option B, default `false`)**: persisted per job (`jobs.avoid_h265`), `yt-dlp` selector matches both `[vcodec^=h264]` and `[vcodec^=avc]` ahead of non-H.264 formats, `is_browser_compatible_h264()` skips transcoding when already `h264`/`yuv420p` + `aac`/`mp3`, and transcodes HEVC/non-H.264 to H.264 `yuv420p` AAC MP4 `+faststart` at full original resolution (`scale=trunc(iw/2)*2:trunc(ih/2)*2`) with `ffprobe` verification and full `max_video_size_bytes` enforcement. Verified across all 5 formats (`1080×1920`, `720×1280`, `1080×1080`, `1920×1080`, `1280×720`).
  - **Existing production data preserved**: archive `bab1ea69-e8f2-4956-acde-3297ea946f70` (`44/44` videos, `23,145` text comments, `archive_ready: 1`) untouched.
- **0.6.0 shipped (2026-12-27)**:
  - **Research & provider decision**: Official TikTok Research API requires academic approval & caps at 1,000 comments/video; Business API v1.3 only accesses owned creator videos; `yt-dlp` lacks TikTok comments (#4012/#5037); Playwright-based wrappers add heavy complexity. Probed public web endpoints (`/api/comment/list/` and `/api/comment/list/reply/`) and verified plain unauthenticated HTTP returns `200 OK` with `status_code: 0`, nested `reply_id`/`reply_to_reply_id`, pagination, likes, timestamps, and pin flags (zero cookies/login/Chromium).
  - **Modular backend (`src/comments/`)**: `mod.rs` (`CommentProvider` trait), `models.rs`, `filtering.rs` (text-only retention, media-only omitted), `normalization.rs` (dedup, UTC RFC3339, nested replies, orphan promotion), `pagination.rs` (repeated-cursor guards, int/bool `has_more`, configurable page caps `COMMENT_MAX_ROOT_PAGES=500`, `COMMENT_MAX_REPLY_PAGES=100`), `scheduler.rs` (bounded global `CommentScheduler`, default `4`, clamped `1..=8`, HTTP 429 cooldown), `public_web.rs`, `storage.rs` (atomic `.part` → rename under `users/<uid>/jobs/<jid>/comments/<vid>.json`), and `service.rs` (strict failure isolation).
  - **Database, worker, retention & ZIP**: Additive migration on `jobs` & `job_videos`; concurrent video download/encode + comment extraction via `tokio::join!`; crash recovery resets `comment_status = 'fetching'` → `'pending'`; `schema_version: 2` manifest + deflated `comments/<video_id>.json`; 24-hour retention automatically removes `comments/` with videos & ZIP.
  - **Offline viewer (`offline-viewer/`)**: TikTok-inspired desktop right side panel + mobile expandable bottom sheet (`C` shortcut), CSS initials avatars, XSS-safe `textContent` rendering, collapsible replies, local search, incremental 50-comment pagination, 25-video LRU cache, backward compatible with `schema_version: 1`, zero external URLs.
  - **Main frontend (`frontend/src/`)**: Default-enabled `Archive text comments and replies` option in `ArchiveWizard.svelte`, live comment pipeline & totals in `JobProgress.svelte`, comment counts in `JobHistory.svelte`, updated `HelpView.svelte`.
  - **Known polish item (`0.6.1`)**: `fetch_and_store_comments()` sets `comment_status = 'fetching'` before acquiring the `CommentScheduler` permit, so queued videos are displayed under `Fetching comments` rather than `Comments queued` until finished. Did not restart the container while live job `e94d54e0-cc65-412a-bd81-38c32c4a2ff2` (3,039 videos) is actively archiving comments cleanly.
- **0.5.0 shipped (2026-12-27)**:
  - **Landing page (`ArchiveWizard.svelte`)**: explicit `Example: https://www.tiktok.com/@username` helper above input, `type="url"`, `autocomplete="off"`, `novalidate`, non-login field ID/name, and password-manager ignore attributes (`data-lpignore`, `data-1p-ignore`, `data-form-type="other"`). Note: browsers/password managers may still override `autocomplete="off"`.
  - **Collection selection (`ArchiveWizard.svelte`)**: Favorites warning now renders only after successful discovery when `open_favorite === false && collections.length <= 1`; added a second **Download** button immediately above the Collection list sharing `launchDownload()`; changed `"Ready to archive"` → `"Ready to download"`.
  - **Miner animation & nuggets (`MinerProgress.svelte`)**: articulated upper arm, forearm, hand, and pickaxe overhead swing with torso lean, impact sparks/rocks/dust puffs, trailing mining cart, and exactly one falling/bouncing gold nugget per completed video (deduped by stable video ID across SSE replays/reconnects/refresh, capped at 14 rendered SVG nuggets with exact numeric badge).
  - **Background job notice (`JobProgress.svelte`)**: light-green highlighted banner reassuring users they can close the tab/browser safely while the server completes the job.
  - **Help & Free Software pages (`HelpView.svelte`, `FreeSoftwareView.svelte`, `App.svelte`)**: top-right **Help** nav button and shared footer link **This Was Made Possible With Free Software** on every main-app page, with verified official URLs, verified licenses (including Debian Bookworm FFmpeg 5.1.9 compiled with `--enable-gpl` → **GPLv2+**), FSF links without implied endorsement, and thank-you message. `offline-viewer/` verified zero external URLs.
  - **TikTok `yt-dlp` error fix (`src/downloads/ytdlp.rs`, `Dockerfile`)**: investigated video `7681775125745700118` (`https://www.tiktok.com/@githubnow/video/7681775125745700118`, audio-only post). `yt-dlp 2026.12.12` + `curl_cffi 0.17.1` are already latest stable; the failure (`Unexpected response from webpage request`) happens transiently under parallel bursts and was misclassified as `Permanent` (0 retries). Now classified as `Transient` with regression test, and `yt-dlp[default,curl-cffi]==2026.12.12` + `curl-cffi==0.17.1` are pinned in `Dockerfile`. Verified live smoke download inside container (`7681775125745700118.mp3`, `412.38 KiB`, temp dir removed).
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
- **Git push**: Permanently resolved on 2026-12-27 via `Host github.com` block in `/home/mrjay/.ssh/config` pointing to `/home/mrjay/.ssh/mySshKey` (`IdentitiesOnly yes`, backup saved at `/home/mrjay/.ssh/config.backup.20261227-160656`). Plain `git push` / `git pull` / `git fetch` authenticate automatically as `lagraviereScience`.
- **Docker image provenance**: Current `exit-tiktok:0.7.0` (`sha256:43e56f4c6be1cde0d0967d1bf6a08c268e83c45beb06f53ee214fc9ee9dc4b67`) has `Labels: null` (no `org.opencontainers.image.revision` label). Add OCI revision labels/build args in future builds for direct image-to-commit traceability.
- **Full end-to-end video download → encode → ZIP → offline browser playback test** should be executed with a real small Collection to verify every stage together.
- **TikTok Favorites**: Unavailable unauthenticated when `openFavorite` is false or TikTok omits `itemList`.
- **Rust/WASM**: Not added to avoid unnecessary build complexity; can be added later if client-side preview calculations need it.

## K. Deployment status
- Dockerfile: Exists (`Dockerfile`)
- Local image: Built (`exit-tiktok:0.14.0`, `56a178769e14`, `719MB`; rollback `exit-tiktok:0.13.0` / `ed6a74a34f8c`)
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
- Date: 2026-12-28
- Reason: v0.14.0 Linktree structured extraction engine, longitudinal snapshots, pseudonymized-by-default research CSV/JSON/Data-Dictionary exports, Linktree & External Presence stats tab, and enriched ReplicatedBio built, verified (66/66 tests, Node ground-truth, Firefox file:// dark/light/mobile, Impeccable doctor clean), deployed via Portainer stack `209`, committed, and pushed to `origin/main`
- Credit status: Numerical credit balance not exposed by environment
- Branch: `main`
- Working tree: Clean and synchronized with `origin/main`
