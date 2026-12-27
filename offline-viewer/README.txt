Exit TikTok — Offline Archive Viewer
====================================

This folder is completely self-contained. No internet connection, backend server,
or account is required to browse and watch your archived videos.

How to open:
1. Extract the entire ZIP archive to a folder on your computer.
2. Open `index.html` in a modern browser (Chrome, Edge, Firefox, Safari).
3. Drag and drop the extracted `Exit-TikTok-Archive` folder directly onto the
   viewer window (or click "Select archive folder" / compatibility mode). No
   videos are copied — files are read directly from their existing folder.
   (Note: standard browser file:// security rules block silent automatic folder
   discovery in Firefox, Chrome, and Edge without a user gesture.)
4. Browse any Collection, filter or sort the video table, and click a video to
   open the vertical player alongside its archived text comments and replies.

Controls in the video player:
- Scroll wheel or swipe up/down: Next / Previous video inside the Collection
- ArrowDown / ArrowUp (or J / K): Next / Previous video
- Space: Play / Pause
- C: Show / hide the Comments panel (expandable bottom sheet on mobile)
- M: Mute / Unmute
- Escape: Return to Collection table

Comments:
When comment archiving was enabled, publicly accessible text comments and
replies are stored under `comments/<video_id>.json` and linked from
`manifest.json`. Image/GIF/sticker attachments and avatars are omitted.
Archives created without comments remain fully playable.

Privacy:
All files remain strictly local on your machine. This viewer performs zero
network requests and contains no external links or trackers.
