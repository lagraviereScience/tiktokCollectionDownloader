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

## Runtime Versioning & CI/CD
- `Cargo.toml` (`[package].version`) is the authoritative version source (verified against `frontend/package.json` and release tags by `scripts/check-version-consistency.mjs`).
- `GET /api/health` returns `{"status":"ok","database":true,"service":"exit-tiktok","version":"<CARGO_PKG_VERSION>"}`.
- GitHub Actions pipelines live in `.github/workflows/{ci,release,deploy-production}.yml` with Dependabot in `.github/dependabot.yml`; full details are in [docs/RELEASING.md](RELEASING.md) and [docs/SELF_HOSTED_RUNNER.md](SELF_HOSTED_RUNNER.md).

## Persistent Job Lifecycle

```mermaid
stateDiagram-v2
    [*] --> queued
    queued --> discovering
    discovering --> downloading
    downloading --> encoding
    encoding --> downloading
    encoding --> packaging
    packaging --> validating
    validating --> completed
    validating --> completed_with_warnings
    discovering --> failed
    downloading --> failed
    encoding --> failed
    packaging --> failed
    validating --> failed
    queued --> cancelled
    discovering --> cancelled
    downloading --> cancelled
    encoding --> cancelled
```

On container startup, `recover_interrupted_jobs()` resets any job in `discovering`, `downloading`, `encoding`, `packaging`, or `validating` back to `queued`, removes any orphaned `archive.zip.part`, clears `archive_ready`/`archive_validated`, resets `packaging_progress = 0`, and resets in-flight videos:
- Videos interrupted while `encoding` that still have their persisted `raw_path` on disk revert to `downloaded` and jump straight into the compression queue without re-downloading.
- Videos interrupted mid-`downloading` revert to `pending`.
- Videos interrupted mid-`fetching` comments revert to `pending`.
- Completed videos remain `completed` so work is never duplicated.

## Linktree Structured Extraction & Sociological Research Dataset (`v0.14.0` / hardened in `v0.15.0`)
- **Live Rust `reqwest 0.12` (`rustls-tls`) verification**:
  - Verified directly against Linktree with zero stealth, TLS impersonation, cookies, or CAPTCHA bypass: `robots.txt` (`200 OK`, 11 KB), `/tiktok` (`200 OK`, 268 KB, `ETag`, `__NEXT_DATA__=true`, `LD_JSON=true`), `/spotify` (`200 OK`, 239 KB, `ETag`, `__NEXT_DATA__=true`, `LD_JSON=true`).
  - Python `urllib` fails with `HTTP 403 server=Varnish`; ordinary `curl` and Rust `reqwest` (`rustls-tls`) both succeed cleanly.
  - Authorized manual import (`POST /api/linktree/import`) supports legitimately obtained public HTML/JSON (enforces CSRF Origin, session auth, and per-user rate limiting *before* JSON deserialization; 4 MiB route body limit; `spawn_blocking` parse).
- **Modular backend (`src/linktree/`, `src/api/linktree.rs`)**:
  - `models.rs`: 11-state `LinktreeExtractionStatus` (adds `not_found` for `404`/`410`), `PlatformConfidence`, `canonicalize_linktree_key()`, `make_link_id()` (monotonic ordinal prevents collisions), `make_snapshot_id()` (UUID nonce prevents PK reuse), `make_stable_link_key()`, `rekey_snapshot()` (re-keys cache hits & 304s into distinct observations), strict allowlist `pseudonymize_snapshot()` & `pseudonymize_diff()`.
  - `classifier.rs`: **full Mozilla Public Suffix List** via `psl = "2"` (zero runtime network I/O) + multi-tenant creator-space preservation (collapsing `www.`/`m.`/`app.`), `CLASSIFIER_VERSION = "linktree-classifier/2.0.0"`, `generalize_domain_for_pseudonymization()`, and offline `reclassify_link_record()`.
  - `parser.rs`: `PARSER_VERSION = "linktree-parser/1.1.0"`, memory-safe capped strings at parse time (`MAX_LINKS_PER_PROFILE=200`, `MAX_HEADERS_PER_PROFILE=100`), honest `link_source_method` vs `metadata_method` (`semantic_html` never claims `Complete`), Linktree schema validation for raw JSON, balanced-brace hydration extraction, JSON-LD `@graph`/array `significantLink`/`sameAs`, `<script>`/`<style>`/`<!-- -->` stripping, order-independent HTML attribute parsing, `has_page_password` check before `Complete`, separate `notes` vs `warnings`, `strategies_attempted`, `truncated`, and NO `canonical_url` in `source_fragment_json`.
  - `fetcher.rs`: reuses `fetch_conditional_safe_with_policy()` (SSRF-safe redirects, strict `Content-Type` on `200 OK`, `Content-Length` pre-check, chunk error propagation, redacted query logs), bounded LRU+TTL cache (`512` entries, 1h `Complete` / 5m degraded) scoped by `(user_id, canonical_url)`, singleflight request coalescing, working conditional `If-None-Match`/`If-Modified-Since` (`304 Not Modified`), `Retry-After` cooldown on `429`, bounded 1 retry on timeout/`5xx`.
  - `exports.rs`: RFC 4180 CRLF CSV with spreadsheet formula-injection neutralization (text fields only, preserving numeric fields), honest pseudonymization (omitting handles/URLs/free text/`content_sha256` & generalizing multi-tenant/custom domains), fixed `platform_summary.csv` (`n_analyzed_creators` distinct from `n_analyzed_profiles`, duplicates separated, positions strictly on `source_section == "links"`, grouped by `(platform, category)`), historical `is_latest` in `linktree_profiles.csv`, and 1:1 `data_dictionary.json`.
- **Database (`src/database.rs`)**: append-only `linktree_snapshots` & `linktree_links` with additive v0.15.0 provenance columns (`author_id`, `classifier_version`, `ingest_source`, `strategies_attempted_json`, `truncated`, `notes_json`, `stable_link_key`), `job_authors.linktree_status` crash recovery, and composite indexes (`idx_linktree_snapshots_user_author_ts`, `idx_linktree_snapshots_user_author_url_ts`, `idx_linktree_snapshots_job`, `idx_linktree_links_author`, `idx_linktree_links_domain`, `idx_linktree_links_norm_url`).
- **Worker & API (`src/downloads/worker.rs`, `src/api/linktree.rs`)**: single Linktree fetch per canonical URL (skipping legacy `authors/links.rs` expansion), `MAX_LINKTREE_URLS_PER_AUTHOR=5` with WARN logging on cap, batched `load_snapshots_for_authors()` (eliminating N+1 queries), `handle:<name>` → `id:<uid>` alias reconciliation, `latest_successful` preserved separately from failed retries (never fabricating destructive diffs), paginated `GET /api/linktree/snapshots` (`limit`, `offset`, `has_more`), user-scoped `GET /api/linktree/metrics`, and CSP + HSTS headers in `src/main.rs`.
- **Archive & LocalApp (`src/archives/zip_builder.rs`, `offline-viewer/`)**: `ArchiveManifest` `schema_version: 4` (aligns `total_videos` with unique count + `collection_memberships`), `ArchiveIndex` `schemaVersion: 3`, symlink rejection, Windows reserved/bidi path blocking, strict comment/author `.js` JSON validation, required `research/*` + FK checks. LocalApp adds strict offline CSP (`default-src 'none'; script-src 'self'; connect-src 'none'`) with extracted `theme.js`, clears `window.ExitTikTokLinktree` across archive switches, blocks clickable `blocked_ssrf` anchors in ReplicatedBio, uses `Map` for untrusted keys, separates extracted facts vs inferred classifications, shows small-sample notices (`n < 10`), and matches Rust's formula-safe CRLF pseudonymized exports.

## Author Profile Archiving, ReplicatedBio & Your Statistics (`v0.12.0` / hardened in `v0.13.0`)
- **Modular SSRF-safe extractor (`src/authors/`)**:
  - `mod.rs`: `AuthorProfileSnapshot`, `AuthorLink`, `sanitize_tiktok_handle()` (strict `[A-Za-z0-9._]`, no `..`), `sanitize_tiktok_user_id()`, `compute_author_key_for_video()` (prefers numeric TikTok user ID `id:<uid>`, falls back to `handle:<lowercase>`, or unique `unknown:<video_id>` so unidentified creators are never merged), and capped Unicode `extract_hashtags()`.
  - `ssrf.rs`: custom `SafeDnsResolver` pinned directly inside `reqwest::dns::Resolve` (eliminates DNS-rebinding TOCTOU), `.no_proxy()`, IPv6 global-unicast allowlist minus special/transition ranges (NAT64, 6to4, Teredo, documentation, benchmarking, ORCHID, mapped), complete IPv4 reserved blocklist (including `0.0.0.0/8`, `192.0.0.0/24`, `192.88.99.0/24`, `240.0.0.0/4`), single-label/internal hostname denylist, standard web ports only (`80`/`443`), HTTPS→HTTP downgrade blocking, host allowlist enforcement on redirects, `Accept-Encoding: identity`, `Content-Type` allowlist, overall 20s fetch deadline + 4s DNS timeout + 2/3 MiB body caps, and sanitized user-facing error strings.
  - `links.rs`: `OnceLock<Regex>`, single-pass HTML entity decoder (fixes `&amp;` double-unescape and decodes `href` entities before validation), balanced-parenthesis bio URL extraction, `linktr.ee`/`beacons.ai`/`bio.site`/`*.carrd.co` expansion (max 2 aggregators/author, max 100 links/page, skips inactive Linktree entries), richer-metadata upgrades over plain bio links, and `merge_author_links()` retaining previously extracted child links across partial/failed retries.
  - `extractor.rs`: case-insensitive `captures_iter` parsing of `__UNIVERSAL_DATA_FOR_REHYDRATION__` (`webapp.user-detail.userInfo.user`), TikTok host-restricted redirects, 35s overall timeout with single transient retry, honest `archived_at` (set only on successful parse) vs `profile_last_checked_at`, and accurate `complete`/`partial`/`private`/`unavailable`/`failed` status classification.
- **Database & worker deduplication (`src/database.rs`, `src/downloads/worker.rs`)**:
  - `job_authors` table (`UNIQUE(job_id, author_key)`, `ON DELETE CASCADE`), `UNIQUE` indexes on `job_collections(job_id, collection_id)` and `job_videos(job_id, job_collection_id, video_id)`, index on `job_videos(job_id, author_key)`, and `SqliteConnectOptions::new().filename(...)`.
  - Serialized `author_next_start` pacing gate (`MAX_CONCURRENT_AUTHORS=3`, `AUTHOR_START_INTERVAL_MS=300`), deferred scheduling until a valid TikTok handle exists, orphan backfill on recovery, `handle:<uname>` → `id:<uid>` reconciliation during packaging, unknown videos emitted with `author_id: None` (never merged or counted in `total_authors`), and atomic async author JSON writes (`.part` + `sync_all` + `rename`).
- **Archive layout & validation (`src/archives/zip_builder.rs`)**:
  - `ArchiveManifest` `schema_version: 3`, `ArchiveIndex` `schemaVersion: 2`, `statistics/summary.{json,js}` with `uniqueVideos` vs `collectionMemberships` and accurate `unknownAuthorVideos`.
  - `escape_json_for_js()` uses valid RFC 8259 escapes (`\u003c`, `\u003e`, `\u2028`, `\u2029`) and `Object.create(null)` classic-script namespaces.
  - `validate_archive_zip()` verifies `fsync`'d ZIPs for duplicate entry names, required LocalApp HTML/CSS/JS assets, bounded decompression + JSON parsing + schema/count equality across manifest, index, stats, authors, and comments, and `build_archive_index()` checks `packed_authors` and dangling `author_id` references.
- **LocalApp (`offline-viewer/assets/js/{authors,stats,app}.js`)**:
  - Classic `<script>` loading, zero ES modules, zero external CDNs/fonts/charting libraries, strict `textContent` / safe DOM rendering, `isSafeTikTokProfileUrl()` + credential-blocking `isSafeExternalUrl()`, `hasOwnProperty` + subdirectory checks on lazy loaders, and backward compatibility with `schemaVersion: 1` archives.
  - Single reusable `ExitTikTokAuthorsUI.createAuthorLink()` helper opens **ReplicatedBio** (skipping unattributed `null`/unknown creators).
  - `Your Statistics` deduplicates unique videos vs. Collection memberships across totals, pairs pure-SVG charts (capped height, integer Y-ticks) with clickable numerically sortable tables (`aria-sort`), includes a **UTC / Local** display toggle (keeping date-only records out of hour-of-day and in UTC), distinguishes video compression savings from ZIP compression, and labels inferred themes transparently.

## Automatic LocalApp Archive Discovery (`v0.11.0`)
- **Why classic `<script>` instead of `fetch()` or directory enumeration**: Browsers block runtime directory enumeration and `fetch('./manifest.json')` under `file://` opaque origins. Because Exit TikTok knows every Collection, video, and comment path when building the ZIP, it emits a classic static bootstrap script alongside `manifest.json`.
- **Generated `archive-index.js` (`src/archives/zip_builder.rs`)**:
  - Derived directly from `ArchiveManifest` with `schemaVersion: 1`, `archiveName`, `generatedAt`, profile/encoding metadata, counts, and per-Collection video entries using strictly relative `./collections/...` paths (never absolute paths, `../`, `:`, or external URLs).
  - Validated for unique Collection IDs, unique video IDs, safe relative paths, and valid JSON serialization before writing. Escapes `</`, `<!--`, `\u2028`, and `\u2029` (`escape_json_for_js()`) so untrusted titles/metadata can never break out of `<script>`.
  - `validate_archive_zip()` re-opens `archive.zip.part` and verifies `archive-index.js`, `manifest.json`, `index.html`, every video, every `comments/<video_id>.json`, and every `comments/<video_id>.js` wrapper exist before atomic publish.
- **Direct relative video playback & lazy comment scripts (`offline-viewer/`)**:
  - `index.html` loads `<script src="./archive-index.js"></script>` before `assets/js/app.js` and runs a tiny synchronous `<head>` theme init script to prevent light-mode flash/transition artifacts.
  - On startup, `bootstrapFromArchiveIndex()` validates `window.ExitTikTokArchive`, sets `sourceMode = "direct"`, and immediately opens the Collections overview without calling `showDirectoryPicker()`, `webkitdirectory`, or `fetch()`.
  - Videos play via native `videoEl.src = toSafeRelativeUrl(video.path)` (encoding path segments like `#`/`?`/spaces), letting the browser buffer/seek directly from disk with zero copying or full-file memory allocation.
  - Comments lazy-load on demand via classic `<script src="./comments/<video_id>.js">` (`(window.ExitTikTokComments = window.ExitTikTokComments || {})[id] = ...;`), then remove the `<script>` tag and global property into the bounded 25-video LRU cache. All comment text is rendered strictly via `textContent`.
- **Optional Menu & legacy compatibility**:
  - Top-right **Menu** dropdown (`Open another archive...`, `About this archive`, `Help`) keeps drag-and-drop and folder-picker loaders available strictly as optional actions (and automatically activates as a friendly fallback for older archives lacking `archive-index.js`). Drag-and-drop handlers only activate while the manual loader view is visible.

## Remembered TikTok Profiles (`v0.10.0`)
- Stored per authenticated user in SQLite table `user_recent_profiles` (`UNIQUE(user_id, profile_url)`, `FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE`, indexed on `(user_id, last_used_at DESC)`).
- API endpoints (`src/api/recent_profiles.rs`):
  - `GET /api/profiles/recent` — returns up to `MAX_RECENT_PROFILES` (default `20`) ordered by `last_used_at DESC`.
  - `POST /api/profiles/recent` — validates/normalizes via `validate_profile_url()` (strict SSRF protection, strips trailing slashes, tracking query params, fragments, and normalizes `tiktok.com`/`m.tiktok.com`/`@username`), upserts without duplicating, preserves `display_name` when omitted, and prunes older rows beyond `MAX_RECENT_PROFILES`.
  - `DELETE /api/profiles/recent/:id` — deletes strictly `WHERE id = ? AND user_id = ?`.
  - `DELETE /api/profiles/recent` — clears all entries for the authenticated user.
- `POST /api/discover` validates URLs before calling TikTok and records valid submitted profiles on both discovery success (updating `display_name`) and transient `BadGateway` failures (so users can easily retry). History DB errors never block discovery.
- Frontend `ProfileUrlCombobox.svelte` implements the WAI-ARIA APG editable combobox with listbox popup (`aria-activedescendant`, DOM focus on input, auto-scroll, client-side filtering on username/URL/display name, no auto-submit on selection, sibling remove buttons, and inline confirm clear history).

## Unified Progress Tracking, Immediate Parallel Start & ZIP Validation (v0.9.0)
- **3 immediate concurrent workstreams (`src/downloads/worker.rs`)**: `pipeline_tasks: JoinSet<()>` is created *before* Collection discovery begins. As each Collection finishes discovery (and on crash recovery for already-discovered rows), every video is spawned immediately into `tokio::join!(video_fut, comment_fut)` so downloads, compression, and comment/reply extraction overlap from the very first discovered Collection.
- **Accurate active comment counter**: `WorkerHandle` holds a bounded `comment_video_sem: Arc<Semaphore>` (`MAX_CONCURRENT_COMMENTS`) acquired *before* marking `job_videos.comment_status = 'fetching'`, keeping queued videos accurately counted as `'pending'`.
- **Weighted monotonic progress model (`compute_unified_progress()`)**:
  - Persisted on `jobs`: `overall_progress`, `video_progress`, `comment_progress`, `packaging_progress`, `archive_validated`.
  - Weights: **65% videos / 20% comments / 15% ZIP packaging & validation** when comments are enabled; **82% videos / 18% ZIP packaging & validation** when disabled.
  - Per-video weights: `pending=0`, `downloading=0.25`, `downloaded=0.65`, `encoding=0.80`, `completed/failed=1.0`.
  - Per-comment weights: `pending=0`, `fetching=0.35`, terminal (`complete`/`partial`/`unavailable`/`disabled`/`failed`/`skipped`)=`1.0`.
  - Uses `reported_total.max(discovered_total)` while Collections are still discovering so progress never jumps backwards, then switches to `discovered_total` once all Collections finish discovery.
- **Strict 100% completion invariant & atomic ZIP validation (`src/archives/zip_builder.rs`)**:
  - `build_archive_zip()` reports real byte-stream progress (`0..92%`) via throttled callback, then transitions the job to `status = 'validating'` (`packaging_progress = 96%`).
  - `validate_archive_zip()` reopens `archive.zip.part` and verifies non-zero size, readable central directory, valid JSON `manifest.json`, presence of `index.html`, and presence of every referenced video and comment entry before atomically renaming to `archive.zip`. Any failure deletes the temporary file.
  - `overall_progress` is strictly clamped `<= 99.0` unless `archive_ready = 1 AND archive_validated = 1`, and `GET /api/jobs/:id/archive` requires both flags.
  - Retention cleanup (`src/retention.rs`) excludes `'validating'` automatically because it only cleans explicit terminal statuses.

## 3-Act Miner Rig, Packaging Transition & Zero-Copy Offline Drop (v0.8.0)
- **Articulated SVG Miner (`MinerProgress.svelte`)**: fixed the SVG `transform` + CSS `transform-origin` bug by wrapping every rotating joint (`torso`, `head`, `upper-arm`, `forearm`, `wrist`, `back-arm`, `legs`, `wheels`) in an outer `<g transform="translate(x,y)">` with an inner rotating `<g>` at `(0,0)`. The pickaxe shaft passes directly through the gripping fist center drawn on top of the shaft.
- **Authoritative packaging transition (`JobProgress.svelte` + `MinerProgress.svelte`)**: triggered strictly by backend `status === 'packaging'` (never frontend `percent === 100`). Shows full-width animated diagonal striped progress bar (indeterminate, zero fabricated ZIP percentage), packaging message, miner turning left to push the cart toward the sunlit `EXIT` arch with reverse-spinning spoked wheels, and all gold nuggets glowing/converging into one ZIP archive icon with zipper detail (preserving real `completed_videos` count).
- **Offline viewer progressive access (`offline-viewer/`)**:
  1. Silent `fetch('./manifest.json')` attempt on boot (succeeds only where browser security allows same-origin relative reads; standard `file://` opaque-origin rules reject it in Firefox, Chrome, and Edge).
  2. Primary zero-copy **directory drag-and-drop** using `DataTransferItem.getAsFileSystemHandle()` (Chromium/Edge) with `DataTransferItem.webkitGetAsEntry()` recursive `readEntries()` loop fallback (Firefox/Safari/Chromium). Stores lazy handles/entries only — never copies videos or buffers full files into RAM. Also accepts dropping `collections/` directly with an honest banner noting missing manifest/comments.
  3. Existing `showDirectoryPicker()` + `<input type="file" webkitdirectory>` retained as fallback.

## Offline Player Aspect Ratio & H.265 Handling (v0.7.0)
- **Root cause of portrait cropping**: real TikTok MP4 files (`1080×1920`, `720×1280`, `576×1024`) were clean (`SAR 1:1`, `DAR 9:16`, no rotation bugs). The offline viewer's `.player-stage` used `display: grid; place-items: center; overflow: hidden;` without `minmax(0, 1fr)`, allowing the implicit grid row to expand to the video's intrinsic height and clip the bottom; `.player-meta` also overlaid the lower edge of portrait videos.
- **Fix (`offline-viewer/`)**: replaced with a flex viewport (`.player-viewport`, `flex: 1; min-width: 0; min-height: 0;`) containing `.video-el` (`width: 100%; height: 100%; object-fit: contain; object-position: center center;`), moved `.player-meta-bar` below the viewport so nothing overlaps captions, added fullscreen toggle (`F`), orientation/dimension detection on `loadedmetadata`, audio-only card for `none/aac` items, and explicit H.265/HEVC playback error guidance on `MediaError`.
- **Backend compatibility mode**: optional per-job `avoid_h265` (`false` by default) prefers non-watermarked `[vcodec^=h264]`/`[vcodec^=avc]` via `yt-dlp`, skips re-encoding when already H.264 `yuv420p`, and transcodes HEVC/non-H.264 at full original resolution (`scale=trunc(iw/2)*2:trunc(ih/2)*2`) with `ffprobe` verification.

## Comment Archiving Architecture (v0.6.0)
- **Research & provider selection**:
  - Official **TikTok Research API** (`/v2/research/video/comment/list/`) requires academic/non-profit research approval (`research.data.basic`) and caps queries at the top 1,000 comments per video (`cursor + max_count <= 1000`); ineligible for a general self-hosted personal archiver.
  - Official **TikTok Business API v1.3** only accesses comments on videos owned by an authorized creator account, not arbitrary public videos.
  - **`yt-dlp`** does not natively support TikTok comment extraction (tracked in issues #4012 / #5037).
  - Unofficial wrappers like `davidteather/TikTok-Api` rely on Playwright + personal/generated `msToken` management, adding heavy runtime complexity.
  - Live probing against TikTok's ordinary public web endpoints (`/api/comment/list/` and `/api/comment/list/reply/`) succeeded with plain unauthenticated HTTP (`200 OK`, `status_code: 0`) returning root comments, nested `reply_id`/`reply_to_reply_id` replies, cursor pagination, likes, timestamps, and pin flags with zero login, zero personal cookies, and zero Chromium.
- **Modular Rust package (`src/comments/`)**:
  - `mod.rs`: `CommentProvider` trait decoupled from `yt-dlp`.
  - `public_web.rs`: `PublicWebCommentProvider` using existing `reqwest` crate (`rustls-tls`, ephemeral cookie jar for public session cookies only), strict URL/numeric ID validation, zero auth/CAPTCHA bypass, `429`/`403`/`5xx`/`status_code` error classification.
  - `scheduler.rs`: bounded fair global `CommentScheduler` (`MAX_CONCURRENT_COMMENTS`, default `4`, clamped `1..=32`, production `20`, `COMMENT_START_INTERVAL_MS=250`), exponential backoff + jitter, HTTP 429 cooldown + concurrency halving. Independent of compression slots (`active_compression_operations <= 8`) and download slots (`active_video_downloads <= 20`).
  - `pagination.rs`: handles int/bool `has_more`, repeated-cursor loop guards, and configurable safety limits (`COMMENT_MAX_ROOT_PAGES=500`, `COMMENT_MAX_REPLY_PAGES=100`).
  - `filtering.rs`: strict text-only retention — preserves Unicode, emojis, line breaks, hashtags, mentions, and URLs verbatim; keeps text accompanying images/GIFs/stickers while dropping all media URLs/flags; omits blank/media-only comments and counts `media_only_comments_skipped`.
  - `normalization.rs`: deduplicates by comment ID, converts timestamps to UTC RFC3339, attaches replies to root comments (preserving `reply_to_comment_id` and `reply_to_username`), and promotes orphaned replies whose media-only root was omitted.
  - `storage.rs`: atomic `.part` → rename writer into `<DATA_DIR>/users/<user_id>/jobs/<job_id>/comments/<video_id>.json` (covered automatically by the 24-hour retention cleanup!).
  - `service.rs`: orchestrates extraction and returns `CommentSummary` so comment errors never fail video downloads.
- **Archive & Manifest (`schema_version: 2`)**:
  - Adds `comments_included`, `total_text_comments`, and `total_replies` on `ArchiveManifest`, plus optional `comments` metadata on each `ManifestVideo`.
  - Packs `Exit-TikTok-Archive/comments/<video_id>.json` with `CompressionMethod::Deflated`.
  - Comment JSON uses `schema_version: 1` (`video_id`, `archived_at`, `source`, `status`, `completeness`, `comments`).
- **Offline Viewer (`offline-viewer/`)**:
  - Backward compatible with `schema_version: 1` archives.
  - Desktop right-hand Comments panel + mobile bottom-sheet drawer (`C` shortcut), CSS initials avatars (zero remote images), XSS-safe `textContent` rendering, collapsible replies, local comment search, incremental 50-comment pagination, and bounded 25-video LRU cache.

## Frontend & UX Notes (v0.5.0)
- `ArchiveWizard.svelte`: explicit URL helper above the input, `type="url"`, `autocomplete="off"`, `novalidate`, non-login field ID/name, and password-manager ignore attributes (`data-lpignore`, `data-1p-ignore`, `data-form-type="other"`). Favorites warning renders only after successful discovery when `open_favorite === false && collections.length <= 1`. Top-of-list and bottom **Download** buttons share the exact same `launchDownload()` handler and `submitting` guard.
- `MinerProgress.svelte`: inline SVG + CSS articulated girl miner swinging her pickaxe with upper arm, forearm, hand, torso lean, wall sparks/rocks/dust puffs, and trailing mining cart. Gold nuggets are deduplicated by stable video ID per job (`seenKey`/`seenCompleted`) so SSE replays, reconnects, and refreshes never double-count; large Collections cap rendered SVG nuggets at 14 with an exact numeric badge. Respects `prefers-reduced-motion` and supports dark/light themes.
- `JobProgress.svelte`: displays the reassuring light-green background-job banner confirming server-side execution survives tab/browser closure.
- `HelpView.svelte` & `FreeSoftwareView.svelte`: accessible from top-right **Help** nav and the persistent footer link on every main-app page. Verified licenses reflect the actual build (including Debian Bookworm FFmpeg 5.1.9 compiled with `--enable-gpl` → **GPLv2+**). `offline-viewer/` remains completely independent with zero external URLs.

## `yt-dlp` Reliability & Pinned Runtime (v0.5.0)
- `Dockerfile` pins `yt-dlp[default,curl-cffi]==2026.12.12` and `curl-cffi==0.17.1`.
- `classify_ytdlp_error()` in `src/downloads/ytdlp.rs` classifies `"unexpected response from webpage request"` and `"unable to extract universal data"` as `DownloadErrorKind::Transient`, triggering bounded exponential backoff + jitter instead of failing permanently on transient TikTok webpage/challenge responses.

## Global Parallel Pipeline (v0.3.0–v0.4.0)

```text
Collection discovery -> DownloadScheduler (global <= 20, default 6, per-origin <= 4)
                     -> CompressionScheduler (HARD global <= 8 combined GPU + CPU)
                     -> Atomic ZIP packager
```

- **Global Download Scheduler (`src/downloads/scheduler.rs`)**:
  - One shared scheduler across ALL users and ALL jobs.
  - Enforces global ceiling (`MAX_CONCURRENT_DOWNLOADS <= 20`, default `6`), per-origin cap (`MAX_CONCURRENT_DOWNLOADS_PER_ORIGIN`, default `4`), request pacing (`DOWNLOAD_START_INTERVAL_MS`, default `250`ms), and `--concurrent-fragments=1` so yt-dlp never multiplies outbound connections.
  - Round-robin user fairness prevents any single large Collection from starving other users.
  - HTTP `429` immediately halves `effective_max_downloads`, applies global exponential cooldown + jitter, and increases pacing delay; 10 consecutive clean successes step concurrency back up cautiously by `+1`.
- **Global Compression Scheduler (`src/encoding/scheduler.rs`)**:
  - One shared scheduler across ALL users, ALL jobs, and ALL hardware (`active_gpu + active_cpu <= MAX_CONCURRENT_COMPRESSION <= 8`).
  - Compression slots are held across the entire `process_video` call (including GPU attempt, retry, and CPU two-pass fallback) until FFmpeg exits.
  - Fair round-robin scheduling across users.
- **GPU Detection & Automatic CPU Fallback (`src/encoding/ffmpeg.rs`)**:
  - Real functional `h264_nvenc` probe runs at startup inside the container.
  - Uses NVIDIA NVENC when available; falls back automatically to CPU `libx264` if GPU is unavailable, fails, or cannot meet the hard per-video max file size.
- **Pipeline Metrics**: authenticated `GET /api/metrics/pipeline` exposes aggregate download/compression telemetry (no PII or secrets).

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
- `GET /api/profiles/recent`, `POST /api/profiles/recent`, `DELETE /api/profiles/recent`, `DELETE /api/profiles/recent/:id` — account-scoped remembered TikTok profiles
- `POST /api/jobs`, `GET /api/jobs`, `GET /api/jobs/:id`, `DELETE /api/jobs/:id`
- `POST /api/jobs/:id/cancel`
- `GET /api/jobs/:id/events` — Server-Sent Events stream
- `GET /api/jobs/:id/archive` — Range-capable ZIP download
- `POST /api/linktree/import` — authorized researcher import of saved public Linktree HTML/JSON (max 3 MiB, auth + CSRF Origin checked)
- `GET /api/linktree/snapshots` — user-scoped historical Linktree snapshots & longitudinal diff (`?author_key=...`)
- `GET /api/linktree/metrics` — operational Linktree fetcher telemetry
