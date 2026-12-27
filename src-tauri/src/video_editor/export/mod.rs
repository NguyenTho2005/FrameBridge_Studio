use crate::paths::resolve_executable;
use crate::video_editor::audio::probe_capture_devices;
use crate::video_editor::types::{
    NleCapabilities, NleEncoderCapability, NleRenderRequest, US_PER_SEC,
};
use std::process::{Command, Stdio};

/// Probes real local FFmpeg/FFprobe encoders, filters, and hardware acceleration.
/// Verifies hardware encoders with a tiny synthetic 1-frame encode before advertising them.
pub fn probe_capabilities() -> NleCapabilities {
    let ffmpeg = resolve_executable("ffmpeg");
    let ffprobe_available = resolve_executable("ffprobe").is_some();
    let gstreamer_available = resolve_executable("gst-inspect-1.0").is_some();

    let mut ffmpeg_version = None;
    let mut encoders_out = String::new();
    let mut filters_out = String::new();
    let mut hw_accels = Vec::new();

    if let Some(ref ff) = ffmpeg {
        if let Ok(out) = Command::new(ff).arg("-version").stdin(Stdio::null()).output() {
            ffmpeg_version = String::from_utf8_lossy(&out.stdout).lines().next().map(String::from);
        }
        if let Ok(out) = Command::new(ff).args(["-hide_banner", "-encoders"]).stdin(Stdio::null()).output() {
            encoders_out = String::from_utf8_lossy(&out.stdout).into_owned();
        }
        if let Ok(out) = Command::new(ff).args(["-hide_banner", "-filters"]).stdin(Stdio::null()).output() {
            filters_out = String::from_utf8_lossy(&out.stdout).into_owned();
        }
        if let Ok(out) = Command::new(ff).args(["-hide_banner", "-hwaccels"]).stdin(Stdio::null()).output() {
            for line in String::from_utf8_lossy(&out.stdout).lines().skip(1) {
                let t = line.trim();
                if !t.is_empty() {
                    hw_accels.push(t.to_string());
                }
            }
        }
    }

    let has_enc = |name: &str| encoders_out.contains(&format!(" {name} "));
    let libass_available = filters_out.contains(" ass ");
    let rubberband_available = filters_out.contains(" rubberband ");

    let mut video_encoders = Vec::new();
    let mut candidates: Vec<(&str, &str, bool, &str)> = vec![
        ("h264", "libx264", false, "Software H.264 (universal compatibility)"),
        ("h265", "libx265", false, "Software H.265 / HEVC"),
        ("vp9", "libvpx-vp9", false, "Software VP9 (supports alpha transparency in WebM)"),
        ("av1", "libsvtav1", false, "Software SVT-AV1"),
        ("prores", "prores_ks", false, "Apple ProRes (supports 4444 alpha in MOV)"),
    ];
    #[cfg(target_os = "linux")]
    candidates.extend([
        ("h264", "h264_nvenc", true, "NVIDIA NVENC H.264 hardware encoder"),
        ("h264", "h264_vaapi", true, "VAAPI H.264 hardware encoder"),
        ("h265", "hevc_nvenc", true, "NVIDIA NVENC H.265 hardware encoder"),
        ("av1", "av1_nvenc", true, "NVIDIA NVENC AV1 hardware encoder"),
    ]);
    #[cfg(windows)]
    candidates.extend([
        ("h264", "h264_nvenc", true, "NVIDIA NVENC H.264 hardware encoder"),
        ("h265", "hevc_nvenc", true, "NVIDIA NVENC H.265 hardware encoder"),
        ("av1", "av1_nvenc", true, "NVIDIA NVENC AV1 hardware encoder"),
        ("h264", "h264_amf", true, "AMD AMF H.264 hardware encoder"),
        ("h265", "hevc_amf", true, "AMD AMF H.265 hardware encoder"),
        ("h264", "h264_qsv", true, "Intel Quick Sync H.264 hardware encoder"),
        ("h265", "hevc_qsv", true, "Intel Quick Sync H.265 hardware encoder"),
    ]);
    #[cfg(target_os = "macos")]
    candidates.extend([
        ("h264", "h264_videotoolbox", true, "Apple VideoToolbox H.264 hardware encoder"),
        ("h265", "hevc_videotoolbox", true, "Apple VideoToolbox H.265 hardware encoder"),
    ]);
    for (codec, encoder, hardware, note) in candidates {
        if has_enc(encoder) {
            let verified = if hardware {
                ffmpeg
                    .as_ref()
                    .map(|ff| verify_encoder_runtime(ff, encoder))
                    .unwrap_or(false)
            } else {
                true
            };
            video_encoders.push(NleEncoderCapability {
                codec: codec.into(),
                encoder: encoder.into(),
                hardware,
                verified,
                note: if verified {
                    note.into()
                } else {
                    format!("{note} (listed by FFmpeg, runtime encode unavailable — software fallback active)")
                },
            });
        }
    }

    let mut audio_encoders = Vec::new();
    for (label, enc) in [
        ("aac", "aac"),
        ("mp3", "libmp3lame"),
        ("opus", "libopus"),
        ("flac", "flac"),
        ("pcm", "pcm_s16le"),
    ] {
        if has_enc(enc) {
            audio_encoders.push(label.into());
        }
    }

    let supported_containers = vec![
        "mp4", "mov", "webm", "mkv", "gif", "mp3", "wav", "aac", "opus", "flac", "png_seq", "jpg_seq",
    ]
    .into_iter()
    .map(String::from)
    .collect();

    let (audio_input_devices, video_capture_devices, screen_capture_available) = probe_capture_devices();

    NleCapabilities {
        ffmpeg_version,
        ffprobe_available,
        libass_available,
        rubberband_available,
        gstreamer_available,
        video_encoders,
        audio_encoders,
        supported_containers,
        hardware_accels: hw_accels,
        audio_input_devices,
        video_capture_devices,
        screen_capture_available,
    }
}

fn verify_encoder_runtime(ffmpeg: &std::path::Path, encoder: &str) -> bool {
    let status = Command::new(ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=256x256:d=0.1:r=30",
            "-frames:v",
            "1",
            "-c:v",
            encoder,
            "-f",
            "null",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    status.map(|s| s.success()).unwrap_or(false)
}

pub fn validate_export_combo(req: &NleRenderRequest, caps: &NleCapabilities) -> Result<(String, Option<String>, bool), String> {
    if req.width < 16 || req.height < 16 {
        return Err("Output resolution must be at least 16×16".into());
    }
    match req.format.as_str() {
        "mp3" | "wav" | "aac" | "opus" | "flac" => {
            let ac = match req.format.as_str() {
                "mp3" => "libmp3lame",
                "wav" => "pcm_s16le",
                "aac" => "aac",
                "opus" => "libopus",
                _ => "flac",
            };
            return Ok(("none".into(), Some(ac.into()), false));
        }
        "gif" => return Ok(("gif".into(), None, false)),
        "png_seq" => return Ok(("png".into(), None, false)),
        "jpg_seq" => return Ok(("mjpeg".into(), None, false)),
        "webm" => {
            if !matches!(req.video_codec.as_str(), "vp9" | "av1") {
                return Err("WebM container supports VP9 or AV1 video codecs only".into());
            }
        }
        "mp4" => {
            if req.transparent_alpha {
                return Err("MP4/H.264 does not support alpha transparency; choose WebM (VP9) or MOV (ProRes 4444)".into());
            }
            if req.video_codec == "prores" {
                return Err("ProRes requires MOV or MKV container, not MP4".into());
            }
        }
        "mov" | "mkv" => {}
        other => return Err(format!("Unsupported container format: {other}")),
    }

    let chosen_video = if req.use_hardware {
        caps.video_encoders
            .iter()
            .find(|e| e.codec == req.video_codec && e.hardware && e.verified)
            .or_else(|| caps.video_encoders.iter().find(|e| e.codec == req.video_codec && !e.hardware))
    } else {
        caps.video_encoders
            .iter()
            .find(|e| e.codec == req.video_codec && !e.hardware)
    }
    .ok_or_else(|| format!("Video codec '{}' is not available in this FFmpeg build", req.video_codec))?;

    let chosen_audio = match req.audio_codec.as_deref().unwrap_or("aac") {
        "none" => None,
        "mp3" => Some("libmp3lame".into()),
        "opus" => Some("libopus".into()),
        "flac" => Some("flac".into()),
        "pcm" => Some("pcm_s16le".into()),
        _ => {
            if req.format == "webm" {
                Some("libopus".into())
            } else {
                Some("aac".into())
            }
        }
    };

    Ok((chosen_video.encoder.clone(), chosen_audio, chosen_video.hardware))
}

pub fn estimate_file_size_bytes(req: &NleRenderRequest, duration_us: i64) -> u64 {
    let secs = (duration_us.max(US_PER_SEC) as f64) / US_PER_SEC as f64;
    let pixels = (req.width as f64) * (req.height as f64);
    let default_v_kbps = match req.format.as_str() {
        "mp3" | "aac" | "opus" => 0.0,
        "wav" => 1536.0,
        "flac" => 900.0,
        "gif" => 4000.0,
        _ => {
            let quality_mul = match req.preset.as_str() {
                "fast" => 0.7,
                "high" => 1.5,
                "lossless" => 4.0,
                _ => 1.0,
            };
            let base = (pixels / (1920.0 * 1080.0)) * 8000.0 * quality_mul;
            if req.video_codec == "h265" || req.video_codec == "vp9" {
                base * 0.65
            } else if req.video_codec == "av1" {
                base * 0.55
            } else if req.video_codec == "prores" {
                base * 8.0
            } else {
                base
            }
        }
    };
    let v_kbps = req.video_bitrate_kbps.map(|b| b as f64).unwrap_or(default_v_kbps);
    let a_kbps = match req.audio_codec.as_deref() {
        Some("none") | None if !matches!(req.format.as_str(), "mp3" | "wav" | "aac" | "opus" | "flac") => 0.0,
        _ => req.audio_bitrate_kbps.unwrap_or(192) as f64,
    };
    ((v_kbps + a_kbps) * 1000.0 / 8.0 * secs).round() as u64
}
