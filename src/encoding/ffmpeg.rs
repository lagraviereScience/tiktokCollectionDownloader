use std::path::Path;
use std::process::Stdio;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EncodingMode {
    PreserveSource,
    AsIs,
    Normal,
    Aggressive,
}

impl Default for EncodingMode {
    fn default() -> Self {
        Self::PreserveSource
    }
}

impl EncodingMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::PreserveSource => "preserve_source",
            Self::AsIs => "as_is",
            Self::Normal => "normal",
            Self::Aggressive => "aggressive",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "normal" => Self::Normal,
            "aggressive" => Self::Aggressive,
            "as_is" => Self::AsIs,
            "preserve_source" => Self::PreserveSource,
            _ => Self::PreserveSource,
        }
    }

    pub fn is_no_compression(&self) -> bool {
        matches!(self, Self::PreserveSource | Self::AsIs)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct GpuCapabilities {
    pub nvenc_available: bool,
    pub encoder_name: Option<String>,
    pub detail: String,
}

impl GpuCapabilities {
    pub fn cpu_only(detail: impl Into<String>) -> Self {
        Self {
            nvenc_available: false,
            encoder_name: None,
            detail: detail.into(),
        }
    }
}

/// Actually test whether `h264_nvenc` can encode inside the current runtime container.
/// Does NOT assume GPU availability just because `nvidia-smi` exists on the host.
pub async fn probe_gpu_encoder(ffmpeg_bin: &str, enable_gpu: bool) -> GpuCapabilities {
    if !enable_gpu {
        return GpuCapabilities::cpu_only("Disabled via ENABLE_GPU_ENCODING=false");
    }

    let enc_out = match Command::new(ffmpeg_bin)
        .kill_on_drop(true)
        .arg("-hide_banner")
        .arg("-encoders")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .await
    {
        Ok(o) if o.status.success() => o,
        Ok(_) => return GpuCapabilities::cpu_only("ffmpeg -encoders exited with non-zero status"),
        Err(e) => return GpuCapabilities::cpu_only(format!("Failed to execute ffmpeg: {e}")),
    };

    let encoders = String::from_utf8_lossy(&enc_out.stdout);
    if !encoders.contains("h264_nvenc") {
        return GpuCapabilities::cpu_only("ffmpeg binary was not built with h264_nvenc support");
    }

    // Perform a tiny real functional encode to verify CUDA/NVENC access inside container
    let probe = tokio::time::timeout(
        std::time::Duration::from_secs(15),
        Command::new(ffmpeg_bin)
            .kill_on_drop(true)
            .arg("-y")
            .arg("-hide_banner")
            .arg("-loglevel")
            .arg("error")
            .arg("-f")
            .arg("lavfi")
            .arg("-i")
            .arg("testsrc=duration=0.4:size=256x256:rate=15")
            .arg("-c:v")
            .arg("h264_nvenc")
            .arg("-preset")
            .arg("p4")
            .arg("-pix_fmt")
            .arg("yuv420p")
            .arg("-f")
            .arg("null")
            .arg("-")
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output(),
    )
    .await;

    match probe {
        Ok(Ok(o)) if o.status.success() => GpuCapabilities {
            nvenc_available: true,
            encoder_name: Some("h264_nvenc".to_string()),
            detail: "NVIDIA NVENC (h264_nvenc) verified working inside container".to_string(),
        },
        Ok(Ok(o)) => {
            let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
            GpuCapabilities::cpu_only(format!(
                "h264_nvenc probe failed, falling back to CPU libx264: {err}"
            ))
        }
        Ok(Err(e)) => GpuCapabilities::cpu_only(format!("Failed to spawn NVENC probe: {e}")),
        Err(_) => GpuCapabilities::cpu_only("NVENC probe timed out; falling back to CPU libx264"),
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MediaInfo {
    pub duration_secs: f64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub video_codec: Option<String>,
    pub pix_fmt: Option<String>,
    pub audio_codec: Option<String>,
    pub audio_bitrate_bps: Option<u64>,
    pub has_video: bool,
    pub has_audio: bool,
    pub file_size_bytes: u64,
}

/// Returns true when the media is already broadly browser-compatible without re-encoding
/// (H.264 video with `yuv420p` pixel format, and either no audio or AAC/MP3 audio).
pub fn is_browser_compatible_h264(info: &MediaInfo) -> bool {
    if !info.has_video {
        return true;
    }
    let v_ok = matches!(info.video_codec.as_deref(), Some("h264"));
    let p_ok = matches!(info.pix_fmt.as_deref(), Some("yuv420p"));
    let a_ok = !info.has_audio || matches!(info.audio_codec.as_deref(), Some("aac" | "mp3"));
    v_ok && p_ok && a_ok
}

impl MediaInfo {
    pub fn resolution_label(&self) -> Option<String> {
        match (self.width, self.height) {
            (Some(w), Some(h)) if w > 0 && h > 0 => Some(format!("{w}x{h}")),
            _ => None,
        }
    }

    pub fn codecs_label(&self) -> String {
        let v = if self.has_video {
            self.video_codec.as_deref().unwrap_or("unknown")
        } else {
            "none"
        };
        let a = if self.has_audio {
            self.audio_codec.as_deref().unwrap_or("unknown")
        } else {
            "none"
        };
        format!("{v}/{a}")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncodeResult {
    pub original_size_bytes: u64,
    pub final_size_bytes: u64,
    pub original_resolution: Option<String>,
    pub final_resolution: Option<String>,
    pub original_codecs: String,
    pub final_codecs: String,
    pub duration_secs: f64,
    pub applied_encoding_mode: String,
    pub size_limit_enforced: bool,
    pub audio_transcoded: bool,
    pub encoder_used: String,
    pub gpu_fallback: bool,
    pub warnings: Vec<String>,
}

/// Bitrate plan for a size-constrained encode. Audio is ALWAYS prioritized first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BitratePlan {
    pub video_kbps: u32,
    pub audio_kbps: u32,
    pub max_height: u32,
    pub reserved_overhead_bytes: u64,
}

/// Minimum acceptable audio quality floor when enforcing a hard per-video size limit.
pub const MIN_AUDIO_KBPS: u32 = 64;
/// Minimum usable video bitrate floor (kbps). Below this, video is severely degraded.
pub const MIN_VIDEO_KBPS: u32 = 80;

/// Calculate a safe bitrate budget that reserves container overhead and prioritizes audio.
/// Returns Err with an actionable message if the requested size cannot fit minimum quality.
pub fn calculate_bitrate_plan(
    duration_secs: f64,
    max_size_bytes: u64,
    has_audio: bool,
    mode: EncodingMode,
    safety_factor: f64,
) -> Result<BitratePlan, String> {
    let dur = duration_secs.max(1.0);
    // Reserve 5% of file size + 64 KiB for MP4/moov/interleaving overhead
    let overhead = ((max_size_bytes as f64) * 0.05).round() as u64 + 65_536;
    if max_size_bytes <= overhead + 16_384 {
        let min_mb =
            (dur * (MIN_VIDEO_KBPS + if has_audio { MIN_AUDIO_KBPS } else { 0 }) as f64 * 1000.0
                / 8.0
                * 1.1)
                / (1024.0 * 1024.0);
        return Err(format!(
            "Requested maximum size ({max_size_bytes} bytes) is too small for container overhead. Minimum practical size for a {dur:.1}s video is approximately {min_mb:.2} MB."
        ));
    }

    let usable_bytes = ((max_size_bytes - overhead) as f64) * safety_factor.clamp(0.55, 0.98);
    let total_kbps = (usable_bytes * 8.0) / (dur * 1000.0);

    let desired_audio_kbps: f64 = if !has_audio {
        0.0
    } else {
        match mode {
            EncodingMode::PreserveSource | EncodingMode::AsIs => 160.0,
            EncodingMode::Normal => 128.0,
            EncodingMode::Aggressive => 96.0,
        }
    };

    // Prioritize audio: keep desired audio bitrate unless remaining video budget drops below floor
    let (audio_kbps, video_kbps) = if !has_audio {
        (0u32, total_kbps.floor().max(0.0) as u32)
    } else if total_kbps - desired_audio_kbps >= 150.0 {
        (
            desired_audio_kbps as u32,
            (total_kbps - desired_audio_kbps).floor() as u32,
        )
    } else if total_kbps >= (MIN_AUDIO_KBPS + MIN_VIDEO_KBPS) as f64 {
        let a = if total_kbps - 96.0 >= MIN_VIDEO_KBPS as f64 {
            96.0
        } else {
            MIN_AUDIO_KBPS as f64
        };
        (a as u32, (total_kbps - a).floor() as u32)
    } else {
        let min_bytes =
            (dur * (MIN_AUDIO_KBPS + MIN_VIDEO_KBPS) as f64 * 1000.0 / 8.0) / 0.92 + 65_536.0;
        return Err(format!(
            "Target size ({:.2} MB) cannot fit acceptable audio ({MIN_AUDIO_KBPS} kbps) and minimum video ({MIN_VIDEO_KBPS} kbps) for this {dur:.1}s video. Minimum practical size is ~{:.2} MB.",
            max_size_bytes as f64 / 1_000_000.0,
            min_bytes / 1_000_000.0
        ));
    };

    if video_kbps < MIN_VIDEO_KBPS {
        let min_bytes =
            (dur * (audio_kbps + MIN_VIDEO_KBPS) as f64 * 1000.0 / 8.0) / 0.92 + 65_536.0;
        return Err(format!(
            "Target size ({:.2} MB) leaves only {video_kbps} kbps for video after preserving audio. Minimum practical size is ~{:.2} MB.",
            max_size_bytes as f64 / 1_000_000.0,
            min_bytes / 1_000_000.0
        ));
    }

    let max_height = if video_kbps >= 1500 {
        1080
    } else if video_kbps >= 700 {
        720
    } else if video_kbps >= 350 {
        540
    } else {
        360
    };

    Ok(BitratePlan {
        video_kbps,
        audio_kbps,
        max_height,
        reserved_overhead_bytes: overhead,
    })
}

pub async fn probe_media(ffprobe_bin: &str, path: &Path) -> Result<MediaInfo, String> {
    let meta = tokio::fs::metadata(path)
        .await
        .map_err(|e| format!("Cannot read media file metadata: {e}"))?;

    let output = Command::new(ffprobe_bin)
        .kill_on_drop(true)
        .arg("-v")
        .arg("error")
        .arg("-print_format")
        .arg("json")
        .arg("-show_format")
        .arg("-show_streams")
        .arg(path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| format!("Failed to execute ffprobe: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ffprobe failed: {}", stderr.trim()));
    }

    let json: Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("Invalid ffprobe JSON output: {e}"))?;

    let duration_secs = json
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|d| {
            d.as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .or_else(|| d.as_f64())
        })
        .unwrap_or(0.0);

    let mut width = None;
    let mut height = None;
    let mut video_codec = None;
    let mut pix_fmt = None;
    let mut audio_codec = None;
    let mut audio_bitrate_bps = None;
    let mut has_audio = false;

    if let Some(streams) = json.get("streams").and_then(|s| s.as_array()) {
        for s in streams {
            match s.get("codec_type").and_then(|v| v.as_str()) {
                Some("video") if video_codec.is_none() => {
                    video_codec = s
                        .get("codec_name")
                        .and_then(|v| v.as_str())
                        .map(String::from);
                    pix_fmt = s.get("pix_fmt").and_then(|v| v.as_str()).map(String::from);
                    width = s.get("width").and_then(|v| v.as_u64()).map(|n| n as u32);
                    height = s.get("height").and_then(|v| v.as_u64()).map(|n| n as u32);
                }
                Some("audio") if !has_audio => {
                    has_audio = true;
                    audio_codec = s
                        .get("codec_name")
                        .and_then(|v| v.as_str())
                        .map(String::from);
                    audio_bitrate_bps = s.get("bit_rate").and_then(|v| {
                        v.as_str()
                            .and_then(|b| b.parse::<u64>().ok())
                            .or_else(|| v.as_u64())
                    });
                }
                _ => {}
            }
        }
    }

    Ok(MediaInfo {
        duration_secs,
        width,
        height,
        has_video: video_codec.is_some(),
        video_codec,
        pix_fmt,
        audio_codec,
        audio_bitrate_bps,
        has_audio,
        file_size_bytes: meta.len(),
    })
}

/// Process an audio-only downloaded item (e.g., TikTok photo-mode slideshow where yt-dlp
/// exposes only the audio track as `.m4a` or `.mp3`).
/// Always produces a browser-compatible MP4 (AAC audio, no video stream) without invoking
/// `-map 0:v:0`, preserving audio quality and enforcing `max_size_bytes` when set.
async fn process_audio_only(
    ffmpeg_bin: &str,
    ffprobe_bin: &str,
    input: &Path,
    output: &Path,
    source: &MediaInfo,
    mode: EncodingMode,
    max_size_bytes: Option<u64>,
) -> Result<EncodeResult, String> {
    let mut warnings = vec![
        "Source has no video stream (audio-only TikTok post, e.g. photo slideshow); archived audio stream.".to_string(),
    ];
    let size_limit_enforced = max_size_bytes.is_some();
    let needs_size_constrain = max_size_bytes
        .map(|limit| source.file_size_bytes > limit)
        .unwrap_or(false);

    let desired_kbps = match mode {
        EncodingMode::PreserveSource | EncodingMode::AsIs => 192u32,
        EncodingMode::Normal => 128u32,
        EncodingMode::Aggressive => 96u32,
    };
    let is_aac = source.audio_codec.as_deref() == Some("aac");

    // Fast path: copy compatible AAC stream when no size limit forces re-encoding
    if is_aac && !needs_size_constrain {
        let copy_ok = run_ffmpeg_audio_only(ffmpeg_bin, input, output, true, desired_kbps)
            .await
            .is_ok();
        if copy_ok {
            let actual_size = tokio::fs::metadata(output)
                .await
                .map_err(|e| format!("Cannot stat audio output file: {e}"))?
                .len();
            if max_size_bytes
                .map(|limit| actual_size <= limit)
                .unwrap_or(true)
            {
                let final_info = probe_media(ffprobe_bin, output)
                    .await
                    .unwrap_or_else(|_| source.clone());
                return Ok(EncodeResult {
                    original_size_bytes: source.file_size_bytes,
                    final_size_bytes: actual_size,
                    original_resolution: None,
                    final_resolution: None,
                    original_codecs: source.codecs_label(),
                    final_codecs: final_info.codecs_label(),
                    duration_secs: final_info.duration_secs.max(source.duration_secs),
                    applied_encoding_mode: mode.as_str().to_string(),
                    size_limit_enforced,
                    audio_transcoded: false,
                    encoder_used: "copy".to_string(),
                    gpu_fallback: false,
                    warnings,
                });
            }
        }
    }

    // Determine AAC bitrate budget when size-constrained or transcoding (e.g. MP3 -> AAC for MP4)
    let target_kbps = match max_size_bytes {
        Some(limit) => {
            let dur = source.duration_secs.max(1.0);
            let overhead = ((limit as f64) * 0.05).round() as u64 + 32_768;
            if limit <= overhead + 8_192 {
                return Err(format!(
                    "Requested maximum size ({limit} bytes) is too small for this audio-only post."
                ));
            }
            let max_kbps =
                (((limit - overhead) as f64) * 0.90 * 8.0 / (dur * 1000.0)).floor() as u32;
            if max_kbps < MIN_AUDIO_KBPS {
                return Err(format!(
                    "Target size ({:.2} MB) cannot fit acceptable audio ({MIN_AUDIO_KBPS} kbps) for this {dur:.1}s audio-only post.",
                    limit as f64 / 1_000_000.0
                ));
            }
            max_kbps.min(desired_kbps)
        }
        None => desired_kbps,
    };

    run_ffmpeg_audio_only(ffmpeg_bin, input, output, false, target_kbps).await?;
    let actual_size = tokio::fs::metadata(output)
        .await
        .map_err(|e| format!("Cannot stat encoded audio output: {e}"))?
        .len();

    if let Some(limit) = max_size_bytes {
        if actual_size > limit {
            let _ = tokio::fs::remove_file(output).await;
            return Err(format!(
                "Audio-only output ({actual_size} bytes) exceeded maximum size ({limit} bytes)."
            ));
        }
    }

    if !is_aac {
        warnings.push(format!(
            "Transcoded audio-only source ({}) to AAC {target_kbps}k for browser MP4 playback.",
            source.audio_codec.as_deref().unwrap_or("unknown")
        ));
    }

    let final_info = probe_media(ffprobe_bin, output)
        .await
        .unwrap_or_else(|_| source.clone());
    Ok(EncodeResult {
        original_size_bytes: source.file_size_bytes,
        final_size_bytes: actual_size,
        original_resolution: None,
        final_resolution: None,
        original_codecs: source.codecs_label(),
        final_codecs: final_info.codecs_label(),
        duration_secs: final_info.duration_secs.max(source.duration_secs),
        applied_encoding_mode: mode.as_str().to_string(),
        size_limit_enforced,
        audio_transcoded: true,
        encoder_used: "aac".to_string(),
        gpu_fallback: false,
        warnings,
    })
}

async fn run_ffmpeg_audio_only(
    ffmpeg_bin: &str,
    input: &Path,
    output: &Path,
    copy_audio: bool,
    audio_kbps: u32,
) -> Result<(), String> {
    let mut cmd = Command::new(ffmpeg_bin);
    cmd.kill_on_drop(true)
        .arg("-y")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-i")
        .arg(input)
        .arg("-vn")
        .arg("-map")
        .arg("0:a:0");

    if copy_audio {
        cmd.arg("-c:a").arg("copy");
    } else {
        cmd.arg("-c:a")
            .arg("aac")
            .arg("-b:a")
            .arg(format!("{audio_kbps}k"));
    }

    cmd.arg("-movflags").arg("+faststart").arg(output);

    let out = cmd
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| format!("Failed to spawn ffmpeg (audio-only): {e}"))?;

    if !out.status.success() {
        return Err(format!(
            "ffmpeg audio-only processing failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

/// Process a downloaded video according to encoding mode and optional hard per-video max size.
/// Automatically prefers NVIDIA NVENC (`h264_nvenc`) when `use_gpu` is true, and falls back
/// seamlessly to CPU `libx264` if GPU fails or cannot satisfy the max size limit.
#[allow(clippy::too_many_arguments)]
pub async fn process_video(
    ffmpeg_bin: &str,
    ffprobe_bin: &str,
    input: &Path,
    output: &Path,
    mode: EncodingMode,
    max_size_bytes: Option<u64>,
    passlog_prefix: &Path,
    use_gpu: bool,
    avoid_h265: bool,
) -> Result<EncodeResult, String> {
    let source = probe_media(ffprobe_bin, input).await?;
    let mut warnings = Vec::new();
    let mut audio_transcoded;
    let size_limit_enforced;
    let encoder_used;
    let mut gpu_fallback = false;

    if let Some(parent) = output.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Failed to create processed dir: {e}"))?;
    }

    // Handle audio-only TikTok posts (e.g., photo-mode slideshows downloaded as .m4a/.mp3)
    // without passing `-map 0:v:0` or wasting a GPU->CPU fallback attempt.
    if !source.has_video {
        if !source.has_audio {
            return Err(
                "Downloaded file contains neither a video nor an audio stream.".to_string(),
            );
        }
        return process_audio_only(
            ffmpeg_bin,
            ffprobe_bin,
            input,
            output,
            &source,
            mode,
            max_size_bytes,
        )
        .await;
    }

    let needs_size_constrain = max_size_bytes
        .map(|limit| source.file_size_bytes > limit)
        .unwrap_or(false);
    let needs_compat_transcode = avoid_h265 && !is_browser_compatible_h264(&source);

    // Step 1: PreserveSource / AsIs lossless remux/copy when no size limit or H.264 compatibility transcode is needed
    if mode.is_no_compression() && !needs_size_constrain && !needs_compat_transcode {
        let remux_ok = run_ffmpeg_remux(ffmpeg_bin, input, output).await.is_ok();
        if !remux_ok {
            tokio::fs::copy(input, output)
                .await
                .map_err(|e| format!("Failed to copy source video: {e}"))?;
            warnings.push(
                "Container remux to MP4 was unavailable; preserved original container.".into(),
            );
        }
        let actual_size = tokio::fs::metadata(output)
            .await
            .map_err(|e| format!("Cannot stat output file: {e}"))?
            .len();
        if max_size_bytes
            .map(|limit| actual_size <= limit)
            .unwrap_or(true)
        {
            let final_info = probe_media(ffprobe_bin, output)
                .await
                .unwrap_or_else(|_| source.clone());
            return Ok(EncodeResult {
                original_size_bytes: source.file_size_bytes,
                final_size_bytes: actual_size,
                original_resolution: source.resolution_label(),
                final_resolution: final_info.resolution_label(),
                original_codecs: source.codecs_label(),
                final_codecs: final_info.codecs_label(),
                duration_secs: final_info.duration_secs.max(source.duration_secs),
                applied_encoding_mode: mode.as_str().to_string(),
                size_limit_enforced: max_size_bytes.is_some(),
                audio_transcoded: false,
                encoder_used: "copy".to_string(),
                gpu_fallback: false,
                warnings,
            });
        }
    }

    // Step 2: Quality encode (Normal / Aggressive) OR H.264 compatibility transcode (Avoid H.265)
    // For Avoid H.265 with no-compression mode, preserve FULL original resolution (even-dimension safe)
    // so portrait 1080x1920 videos are never cropped or downscaled.
    if !needs_size_constrain && (!mode.is_no_compression() || needs_compat_transcode) {
        let (crf, cq, cpu_preset, gpu_preset, max_h, audio_kbps) = match mode {
            EncodingMode::PreserveSource | EncodingMode::AsIs => {
                ("21", "22", "medium", "p4", 0u32, 160u32)
            }
            EncodingMode::Normal => ("23", "25", "medium", "p4", 1080u32, 128u32),
            EncodingMode::Aggressive => ("30", "32", "fast", "p5", 720u32, 96u32),
        };
        if needs_compat_transcode {
            warnings.push(format!(
                "Converted {} source to H.264 (yuv420p) for broad browser compatibility.",
                source.video_codec.as_deref().unwrap_or("non-H.264")
            ));
        }
        let copy_audio = source.has_audio
            && source.audio_codec.as_deref() == Some("aac")
            && (mode.is_no_compression()
                || source.audio_bitrate_bps.unwrap_or(u64::MAX) <= (audio_kbps as u64) * 1000);

        if use_gpu {
            match run_ffmpeg_nvenc_cq(
                ffmpeg_bin,
                input,
                output,
                cq,
                gpu_preset,
                max_h,
                source.has_audio,
                copy_audio,
                audio_kbps,
            )
            .await
            {
                Ok(()) => {
                    encoder_used = "h264_nvenc".to_string();
                }
                Err(e) => {
                    tracing::warn!("NVENC encode failed ({e}); falling back to CPU libx264");
                    warnings.push(
                        "GPU encoding failed for this video; fell back to CPU libx264.".into(),
                    );
                    gpu_fallback = true;
                    encoder_used = "libx264".to_string();
                    run_ffmpeg_crf(
                        ffmpeg_bin,
                        input,
                        output,
                        crf,
                        cpu_preset,
                        max_h,
                        source.has_audio,
                        copy_audio,
                        audio_kbps,
                    )
                    .await?;
                }
            }
        } else {
            encoder_used = "libx264".to_string();
            run_ffmpeg_crf(
                ffmpeg_bin,
                input,
                output,
                crf,
                cpu_preset,
                max_h,
                source.has_audio,
                copy_audio,
                audio_kbps,
            )
            .await?;
        }
        audio_transcoded = source.has_audio && !copy_audio;

        let encoded_size = tokio::fs::metadata(output)
            .await
            .map_err(|e| format!("Cannot stat encoded output: {e}"))?
            .len();

        if max_size_bytes
            .map(|limit| encoded_size <= limit)
            .unwrap_or(true)
        {
            let final_info = probe_media(ffprobe_bin, output)
                .await
                .unwrap_or_else(|_| source.clone());
            if avoid_h265 && !is_browser_compatible_h264(&final_info) {
                return Err(format!(
                    "H.264 compatibility verification failed (got codec={:?}, pix_fmt={:?}).",
                    final_info.video_codec, final_info.pix_fmt
                ));
            }
            return Ok(EncodeResult {
                original_size_bytes: source.file_size_bytes,
                final_size_bytes: encoded_size,
                original_resolution: source.resolution_label(),
                final_resolution: final_info.resolution_label(),
                original_codecs: source.codecs_label(),
                final_codecs: final_info.codecs_label(),
                duration_secs: final_info.duration_secs.max(source.duration_secs),
                applied_encoding_mode: mode.as_str().to_string(),
                size_limit_enforced: max_size_bytes.is_some(),
                audio_transcoded,
                encoder_used,
                gpu_fallback,
                warnings,
            });
        }

        warnings.push(format!(
            "Initial {} encode ({:.2} MB) exceeded max size limit; re-encoding with strict size budget.",
            mode.as_str(),
            encoded_size as f64 / 1_000_000.0
        ));
    }

    // Step 3: Strict max-size encoding (GPU NVENC fast attempt first, then CPU two-pass fallback)
    let limit = max_size_bytes.ok_or_else(|| "Internal error: missing size limit".to_string())?;
    size_limit_enforced = true;
    audio_transcoded = source.has_audio;
    let mut last_size = 0u64;

    if use_gpu && !gpu_fallback {
        for (attempt, safety) in [0.92f64, 0.80f64].iter().enumerate() {
            let plan = calculate_bitrate_plan(
                source.duration_secs,
                limit,
                source.has_audio,
                mode,
                *safety,
            )?;
            match run_ffmpeg_nvenc_bitrate(ffmpeg_bin, input, output, &plan, source.has_audio).await
            {
                Ok(()) => {
                    last_size = tokio::fs::metadata(output)
                        .await
                        .map_err(|e| format!("Cannot stat NVENC output: {e}"))?
                        .len();
                    if last_size <= limit {
                        if attempt > 0 {
                            warnings.push(format!(
                                "GPU size-constrained encode converged on attempt {} (safety {safety:.2}).",
                                attempt + 1
                            ));
                        }
                        let final_info = probe_media(ffprobe_bin, output)
                            .await
                            .unwrap_or_else(|_| source.clone());
                        return Ok(EncodeResult {
                            original_size_bytes: source.file_size_bytes,
                            final_size_bytes: last_size,
                            original_resolution: source.resolution_label(),
                            final_resolution: final_info.resolution_label(),
                            original_codecs: source.codecs_label(),
                            final_codecs: final_info.codecs_label(),
                            duration_secs: final_info.duration_secs.max(source.duration_secs),
                            applied_encoding_mode: mode.as_str().to_string(),
                            size_limit_enforced,
                            audio_transcoded,
                            encoder_used: "h264_nvenc".to_string(),
                            gpu_fallback: false,
                            warnings,
                        });
                    }
                }
                Err(e) => {
                    tracing::warn!("NVENC size-constrained encode failed ({e}); falling back to CPU two-pass libx264");
                    warnings.push(
                        "GPU size-constrained encode failed; fell back to CPU two-pass libx264."
                            .into(),
                    );
                    gpu_fallback = true;
                    break;
                }
            }
        }
        if !gpu_fallback {
            warnings.push(format!(
                "GPU encode ({last_size} bytes) exceeded max size ({limit} bytes); falling back to CPU two-pass libx264."
            ));
            gpu_fallback = true;
        }
    }

    // CPU two-pass libx264 fallback (or primary when GPU is unavailable)
    let safety_factors = [0.94, 0.85, 0.74, 0.62];
    for (attempt, safety) in safety_factors.iter().enumerate() {
        let plan =
            calculate_bitrate_plan(source.duration_secs, limit, source.has_audio, mode, *safety)?;

        run_ffmpeg_two_pass(
            ffmpeg_bin,
            input,
            output,
            &plan,
            source.has_audio,
            passlog_prefix,
        )
        .await?;
        cleanup_passlogs(passlog_prefix).await;

        last_size = tokio::fs::metadata(output)
            .await
            .map_err(|e| format!("Cannot stat encoded output: {e}"))?
            .len();

        if last_size <= limit {
            if attempt > 0 {
                warnings.push(format!(
                    "Converged within max size limit on CPU attempt {} (safety factor {safety:.2}).",
                    attempt + 1
                ));
            }
            let final_info = probe_media(ffprobe_bin, output)
                .await
                .unwrap_or_else(|_| source.clone());
            return Ok(EncodeResult {
                original_size_bytes: source.file_size_bytes,
                final_size_bytes: last_size,
                original_resolution: source.resolution_label(),
                final_resolution: final_info.resolution_label(),
                original_codecs: source.codecs_label(),
                final_codecs: final_info.codecs_label(),
                duration_secs: final_info.duration_secs.max(source.duration_secs),
                applied_encoding_mode: mode.as_str().to_string(),
                size_limit_enforced,
                audio_transcoded,
                encoder_used: "libx264".to_string(),
                gpu_fallback,
                warnings,
            });
        }
    }

    let _ = tokio::fs::remove_file(output).await;
    Err(format!(
        "Unable to meet maximum video size of {limit} bytes after {} two-pass attempts (last output: {last_size} bytes).",
        safety_factors.len()
    ))
}

async fn run_ffmpeg_remux(ffmpeg_bin: &str, input: &Path, output: &Path) -> Result<(), String> {
    let status = Command::new(ffmpeg_bin)
        .kill_on_drop(true)
        .arg("-y")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-i")
        .arg(input)
        .arg("-map")
        .arg("0:v:0")
        .arg("-map")
        .arg("0:a:0?")
        .arg("-c")
        .arg("copy")
        .arg("-movflags")
        .arg("+faststart")
        .arg(output)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| format!("Failed to spawn ffmpeg: {e}"))?;

    if !status.status.success() {
        return Err(String::from_utf8_lossy(&status.stderr).trim().to_string());
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn run_ffmpeg_nvenc_cq(
    ffmpeg_bin: &str,
    input: &Path,
    output: &Path,
    cq: &str,
    preset: &str,
    max_height: u32,
    has_audio: bool,
    copy_audio: bool,
    audio_kbps: u32,
) -> Result<(), String> {
    let scale = if max_height == 0 {
        "scale=trunc(iw/2)*2:trunc(ih/2)*2".to_string()
    } else {
        format!("scale=-2:'min(ih,{max_height})'")
    };
    let mut cmd = Command::new(ffmpeg_bin);
    cmd.kill_on_drop(true)
        .arg("-y")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-i")
        .arg(input)
        .arg("-map")
        .arg("0:v:0")
        .arg("-vf")
        .arg(scale)
        .arg("-c:v")
        .arg("h264_nvenc")
        .arg("-preset")
        .arg(preset)
        .arg("-rc")
        .arg("vbr")
        .arg("-cq")
        .arg(cq)
        .arg("-b:v")
        .arg("0")
        .arg("-pix_fmt")
        .arg("yuv420p");

    if has_audio {
        cmd.arg("-map").arg("0:a:0?");
        if copy_audio {
            cmd.arg("-c:a").arg("copy");
        } else {
            cmd.arg("-c:a")
                .arg("aac")
                .arg("-b:a")
                .arg(format!("{audio_kbps}k"));
        }
    } else {
        cmd.arg("-an");
    }

    cmd.arg("-movflags").arg("+faststart").arg(output);

    let out = cmd
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| format!("Failed to spawn ffmpeg (NVENC): {e}"))?;

    if !out.status.success() {
        return Err(format!(
            "ffmpeg NVENC CQ encode failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

async fn run_ffmpeg_nvenc_bitrate(
    ffmpeg_bin: &str,
    input: &Path,
    output: &Path,
    plan: &BitratePlan,
    has_audio: bool,
) -> Result<(), String> {
    let scale = format!("scale=-2:'min(ih,{})'", plan.max_height);
    let vb = format!("{}k", plan.video_kbps);
    let maxrate = format!("{}k", (plan.video_kbps as f64 * 1.12).round() as u32);
    let bufsize = format!("{}k", (plan.video_kbps as f64 * 2.0).round() as u32);

    let mut cmd = Command::new(ffmpeg_bin);
    cmd.kill_on_drop(true)
        .arg("-y")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-i")
        .arg(input)
        .arg("-map")
        .arg("0:v:0")
        .arg("-vf")
        .arg(&scale)
        .arg("-c:v")
        .arg("h264_nvenc")
        .arg("-preset")
        .arg("p5")
        .arg("-rc")
        .arg("vbr")
        .arg("-b:v")
        .arg(&vb)
        .arg("-maxrate")
        .arg(&maxrate)
        .arg("-bufsize")
        .arg(&bufsize)
        .arg("-pix_fmt")
        .arg("yuv420p");

    if has_audio {
        cmd.arg("-map")
            .arg("0:a:0?")
            .arg("-c:a")
            .arg("aac")
            .arg("-b:a")
            .arg(format!("{}k", plan.audio_kbps));
    } else {
        cmd.arg("-an");
    }

    cmd.arg("-movflags").arg("+faststart").arg(output);

    let out = cmd
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| format!("Failed to spawn ffmpeg (NVENC bitrate): {e}"))?;

    if !out.status.success() {
        return Err(format!(
            "ffmpeg NVENC bitrate encode failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn run_ffmpeg_crf(
    ffmpeg_bin: &str,
    input: &Path,
    output: &Path,
    crf: &str,
    preset: &str,
    max_height: u32,
    has_audio: bool,
    copy_audio: bool,
    audio_kbps: u32,
) -> Result<(), String> {
    let scale = if max_height == 0 {
        "scale=trunc(iw/2)*2:trunc(ih/2)*2".to_string()
    } else {
        format!("scale=-2:'min(ih,{max_height})'")
    };
    let mut cmd = Command::new(ffmpeg_bin);
    cmd.kill_on_drop(true)
        .arg("-y")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-i")
        .arg(input)
        .arg("-map")
        .arg("0:v:0")
        .arg("-vf")
        .arg(scale)
        .arg("-c:v")
        .arg("libx264")
        .arg("-preset")
        .arg(preset)
        .arg("-crf")
        .arg(crf)
        .arg("-pix_fmt")
        .arg("yuv420p");

    if has_audio {
        cmd.arg("-map").arg("0:a:0?");
        if copy_audio {
            cmd.arg("-c:a").arg("copy");
        } else {
            cmd.arg("-c:a")
                .arg("aac")
                .arg("-b:a")
                .arg(format!("{audio_kbps}k"));
        }
    } else {
        cmd.arg("-an");
    }

    cmd.arg("-movflags").arg("+faststart").arg(output);

    let out = cmd
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| format!("Failed to spawn ffmpeg: {e}"))?;

    if !out.status.success() {
        return Err(format!(
            "ffmpeg CRF encode failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

async fn run_ffmpeg_two_pass(
    ffmpeg_bin: &str,
    input: &Path,
    output: &Path,
    plan: &BitratePlan,
    has_audio: bool,
    passlog_prefix: &Path,
) -> Result<(), String> {
    let scale = format!("scale=-2:'min(ih,{})'", plan.max_height);
    let vb = format!("{}k", plan.video_kbps);
    let maxrate = format!("{}k", (plan.video_kbps as f64 * 1.15).round() as u32);
    let bufsize = format!("{}k", (plan.video_kbps as f64 * 2.0).round() as u32);

    // Pass 1
    let p1 = Command::new(ffmpeg_bin)
        .kill_on_drop(true)
        .arg("-y")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-i")
        .arg(input)
        .arg("-map")
        .arg("0:v:0")
        .arg("-vf")
        .arg(&scale)
        .arg("-c:v")
        .arg("libx264")
        .arg("-preset")
        .arg("medium")
        .arg("-b:v")
        .arg(&vb)
        .arg("-maxrate")
        .arg(&maxrate)
        .arg("-bufsize")
        .arg(&bufsize)
        .arg("-pix_fmt")
        .arg("yuv420p")
        .arg("-pass")
        .arg("1")
        .arg("-passlogfile")
        .arg(passlog_prefix)
        .arg("-an")
        .arg("-f")
        .arg("null")
        .arg("/dev/null")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| format!("Failed to spawn ffmpeg pass 1: {e}"))?;

    if !p1.status.success() {
        cleanup_passlogs(passlog_prefix).await;
        return Err(format!(
            "ffmpeg pass 1 failed: {}",
            String::from_utf8_lossy(&p1.stderr).trim()
        ));
    }

    // Pass 2
    let mut cmd2 = Command::new(ffmpeg_bin);
    cmd2.kill_on_drop(true)
        .arg("-y")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-i")
        .arg(input)
        .arg("-map")
        .arg("0:v:0")
        .arg("-vf")
        .arg(&scale)
        .arg("-c:v")
        .arg("libx264")
        .arg("-preset")
        .arg("medium")
        .arg("-b:v")
        .arg(&vb)
        .arg("-maxrate")
        .arg(&maxrate)
        .arg("-bufsize")
        .arg(&bufsize)
        .arg("-pix_fmt")
        .arg("yuv420p")
        .arg("-pass")
        .arg("2")
        .arg("-passlogfile")
        .arg(passlog_prefix);

    if has_audio {
        cmd2.arg("-map")
            .arg("0:a:0?")
            .arg("-c:a")
            .arg("aac")
            .arg("-b:a")
            .arg(format!("{}k", plan.audio_kbps));
    } else {
        cmd2.arg("-an");
    }

    cmd2.arg("-movflags").arg("+faststart").arg(output);

    let p2 = cmd2
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| format!("Failed to spawn ffmpeg pass 2: {e}"))?;

    if !p2.status.success() {
        cleanup_passlogs(passlog_prefix).await;
        return Err(format!(
            "ffmpeg pass 2 failed: {}",
            String::from_utf8_lossy(&p2.stderr).trim()
        ));
    }

    Ok(())
}

async fn cleanup_passlogs(prefix: &Path) {
    let base = prefix.to_string_lossy();
    for suffix in ["-0.log", "-0.log.mbtree"] {
        let _ = tokio::fs::remove_file(format!("{base}{suffix}")).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_compatible_h264_detection() {
        let h264_ok = MediaInfo {
            has_video: true,
            video_codec: Some("h264".to_string()),
            pix_fmt: Some("yuv420p".to_string()),
            has_audio: true,
            audio_codec: Some("aac".to_string()),
            ..Default::default()
        };
        assert!(is_browser_compatible_h264(&h264_ok));

        let hevc = MediaInfo {
            video_codec: Some("hevc".to_string()),
            ..h264_ok.clone()
        };
        assert!(!is_browser_compatible_h264(&hevc));

        let av1 = MediaInfo {
            video_codec: Some("av1".to_string()),
            ..h264_ok.clone()
        };
        assert!(!is_browser_compatible_h264(&av1));

        let yuv444 = MediaInfo {
            pix_fmt: Some("yuv444p".to_string()),
            ..h264_ok
        };
        assert!(!is_browser_compatible_h264(&yuv444));
    }

    #[test]
    fn codecs_label_handles_audio_only_media() {
        let info = MediaInfo {
            duration_secs: 60.0,
            width: None,
            height: None,
            video_codec: None,
            pix_fmt: None,
            audio_codec: Some("aac".to_string()),
            audio_bitrate_bps: Some(128_000),
            has_video: false,
            has_audio: true,
            file_size_bytes: 972_287,
        };
        assert_eq!(info.codecs_label(), "none/aac");
        assert_eq!(info.resolution_label(), None);
    }

    #[test]
    fn bitrate_plan_prioritizes_audio() {
        let plan =
            calculate_bitrate_plan(30.0, 1_000_000, true, EncodingMode::Normal, 0.94).unwrap();
        assert!(plan.audio_kbps >= 64);
        assert!(plan.video_kbps >= MIN_VIDEO_KBPS);
        assert!(plan.reserved_overhead_bytes > 65_536);
    }

    #[test]
    fn bitrate_plan_rejects_impossible_size() {
        let res = calculate_bitrate_plan(120.0, 200_000, true, EncodingMode::Aggressive, 0.94);
        assert!(res.is_err());
    }

    #[test]
    fn bitrate_plan_handles_no_audio() {
        let plan =
            calculate_bitrate_plan(10.0, 1_000_000, false, EncodingMode::Normal, 0.94).unwrap();
        assert_eq!(plan.audio_kbps, 0);
        assert!(plan.video_kbps > 500);
    }
}
