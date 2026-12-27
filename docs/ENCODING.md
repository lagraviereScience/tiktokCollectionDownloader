# Encoding & Maximum File Size Specification

## Default Modes

| Mode | Video | Audio | When used |
|---|---|---|---|
| `preserve_source` (**Default**) | No transcoding; selects non-watermarked ≤720p H.264/best source via `yt-dlp`, lossless remux (`-c copy +faststart`) | Stream copy | Default when user leaves encoding unspecified or selects Original (no compression) |
| `as_is` | No transcoding; highest available non-watermarked source, stream copy / MP4 remux (`+faststart`) | Stream copy | Preserves highest original quality when no size limit is exceeded |
| `normal` | H.264 (`h264_nvenc` CQ 25 / `libx264` CRF 23, max 1080p, `yuv420p`) | AAC 128 kbps (or copy if compatible & ≤ 128 kbps) | Optional balanced visual quality and storage savings |
| `aggressive` | H.264 (`h264_nvenc` CQ 32 / `libx264` CRF 30, max 720p, `yuv420p`) | AAC 96 kbps (or copy if compatible & ≤ 96 kbps) | Optional smaller files with preserved audio clarity |

## Maximum Individual Video Size

- Units are **decimal MB** (`1 MB = 1,000,000 bytes`).
- When specified, the limit becomes a **hard per-video ceiling** overriding the default mode (including `as_is`).
- Container overhead reserve: `5% of target bytes + 65,536 bytes`.
- Audio is prioritized first:
  - Target audio: 160 kbps (`as_is`), 128 kbps (`normal`), 96 kbps (`aggressive`).
  - Under tight budgets, video bitrate and resolution step down (`1080p → 720p → 540p → 360p`) before audio steps down toward the **64 kbps AAC floor**.
- If the remaining budget cannot accommodate `64 kbps` audio + `80 kbps` video, the video is marked failed with an actionable minimum practical size estimate instead of silently degrading audio.
- Two-pass `libx264` encoding runs with iterative safety factors `[0.94, 0.85, 0.74, 0.62]`.
## GPU Acceleration & Automatic CPU Fallback (v0.3.0)

- At startup, Exit TikTok runs a real functional `h264_nvenc` test encode inside the container (`ENABLE_GPU_ENCODING=true`).
- When available (NVIDIA GeForce RTX 4060 Ti in production), `normal` (`-preset p4 -rc vbr -cq 25 -b:v 0`) and `aggressive` (`-preset p5 -rc vbr -cq 32 -b:v 0`) run on NVENC while keeping H.264 `yuv420p` + AAC + `+faststart` MP4 for maximum browser compatibility.
- Size-constrained encodes try NVENC VBR bitrate budgeting first (`[0.92, 0.80]` safety factors), verifying actual bytes on disk. If NVENC fails or exceeds the hard limit, the video automatically falls back to CPU two-pass `libx264` (`[0.94, 0.85, 0.74, 0.62]`) under the **same single global compression slot** (`GPU + CPU <= 8`).
- Audio quality priority (`64 kbps` AAC floor) and hard byte-size validation remain identical across GPU and CPU paths.
