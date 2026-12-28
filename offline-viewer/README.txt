Exit TikTok — Offline Archive Viewer
====================================

This folder is completely self-contained. No internet connection, backend server,
or account is required to browse and watch your archived videos.

How to open:
1. Extract the entire ZIP archive to a folder on your computer.
2. Double-click `index.html` to open it in a modern browser (Firefox, Chrome,
   Chromium, Edge, Safari).
3. Your Collections load automatically from `./archive-index.js`! No folder
   selection, drag-and-drop, or upload is required.
4. Click any Collection, filter or sort videos, and click a video to watch it
   alongside its archived text comments and replies. Videos stream directly from
   their relative `./collections/...` paths without being copied into memory.

Optional Menu (top right):
- Open another archive...: load a different extracted folder read-only (via
  drag-and-drop, folder picker, or compatibility mode). Also works for older
  archives that only contain `manifest.json` without `archive-index.js`.
- About this archive: view archive metadata, counts, and loading mode.
- Help: quick reference of keyboard shortcuts and controls.

Controls in the video player:
- Scroll wheel or swipe up/down: Next / Previous video inside the Collection
- ArrowDown / ArrowUp (or J / K): Next / Previous video
- Space: Play / Pause
- C: Show / hide the Comments panel (expandable bottom sheet on mobile)
- F: Toggle fullscreen
- M: Mute / Unmute
- Escape: Close comments drawer (mobile), dialogs, or return to table

Comments:
When comment archiving was enabled, publicly accessible text comments and
replies are stored under `comments/<video_id>.json` (for external tools) and
`comments/<video_id>.js` (for lazy, zero-fetch local script loading inside
LocalApp). Image/GIF/sticker attachments and avatars are omitted.

Authors & ReplicatedBio:
Click any creator name anywhere in LocalApp (Collections video table, video
player metadata bar, Authors tab, or Your Statistics) to open their locally
archived ReplicatedBio profile, including biography text, profile URL, public
links, expanded Linktree/link-aggregator links (when accessible), snapshot
timestamp, and their archived videos. Author snapshots live in
`authors/<author_id>.json` and `authors/<author_id>.js`.

Your Statistics & Linktree Research Exports:
Open the "Your Statistics" tab to explore Overview KPIs (distinguishing unique
videos from Collection memberships), publication timeline charts (Year / Month /
Week / Day / Hour with a UTC/Local display toggle; date-only posts are excluded
from hour-of-day), author rankings & Author × Collection heatmap, Collection
storage comparisons, locally inferred multilingual themes, hashtags &
co-occurrence pairs, keywords, duration/orientation/codec insights, video
compression savings (distinct from ZIP compression), and **Linktree & External
Presence** (explicit sample sizes/denominators, 11-status missing-data chart
where HTTP 403/404/failures are never counted as zeros, full Mozilla PSL domain
extraction, unique-creator platform prevalence & co-occurrence, destination
categories, primary-link position analysis, duplicate retention, longitudinal
snapshot diffs, and RFC 4180 CRLF formula-safe CSV/JSON/Data-Dictionary exports
with pseudonymization enabled by default). Click any table column header to sort
numerically or alphabetically. Research files live under `research/`.
Everything runs 100% offline under a strict Content Security Policy.

Privacy:
All files remain strictly local on your machine. This viewer performs zero
network requests and contains no external links or trackers (aside from
explicit outbound links to TikTok profiles and public bio links that you
choose to click).
