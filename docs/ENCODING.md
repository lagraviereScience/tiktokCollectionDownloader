# Encoding & Maximum File Size Specification

## Default Modes

| Mode | Video | Audio | When used |
|---|---|---|---|
| `as_is` | Stream copy / MP4 remux (`+faststart`) | Stream copy | Preserves original quality when no size limit is exceeded |
| `normal` | H.264 (`libx264`, CRF 23, `medium`, max 1080p, `yuv420p`) | AAC 128 kbps (or copy if compatible & ≤ 128 kbps) | Balanced visual quality and storage savings |
| `aggressive` | H.264 (`libx264`, CRF 30, `fast`, max 720p, `yuv420p`) | AAC 96 kbps (or copy if compatible & ≤ 96 kbps) | Smaller files with preserved audio clarity |

## Maximum Individual Video Size

- Units are **decimal MB** (`1 MB = 1,000,000 bytes`).
- When specified, the limit becomes a **hard per-video ceiling** overriding the default mode (including `as_is`).
- Container overhead reserve: `5% of target bytes + 65,536 bytes`.
- Audio is prioritized first:
  - Target audio: 160 kbps (`as_is`), 128 kbps (`normal`), 96 kbps (`aggressive`).
  - Under tight budgets, video bitrate and resolution step down (`1080p → 720p → 540p → 360p`) before audio steps down toward the **64 kbps AAC floor**.
- If the remaining budget cannot accommodate `64 kbps` audio + `80 kbps` video, the video is marked failed with an actionable minimum practical size estimate instead of silently degrading audio.
- Two-pass `libx264` encoding runs with iterative safety factors `[0.94, 0.85, 0.74, 0.62]`.
- Every output is verified programmatically by reading its actual byte size on disk. Oversized files are deleted and never accepted into the ZIP archive.
