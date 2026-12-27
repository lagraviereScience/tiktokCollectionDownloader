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

Privacy:
All files remain strictly local on your machine. This viewer performs zero
network requests and contains no external links or trackers.
