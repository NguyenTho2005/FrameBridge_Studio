pub mod agent_orchestrator;
pub mod capability_registry;
pub mod mcp;
pub mod onboarding;
pub mod skill_generator;

use crate::error::{AppError, AppResult};
use crate::paths::resolve_executable;
use crate::video_editor::project::resolution_for_aspect;
use crate::video_editor::security::NlePaths;
use crate::video_editor::timeline::{add_marker, ripple_delete_clip, split_clip, trim_clip};
use crate::video_editor::types::{
    ClipEffect, ClipKind, ClipTransition, NleAgentEditPlan, NleAiModelStatus, NleClip,
    NleEditOperation, NleTimeline, TextStyle, TimeUs, TrackKind, US_PER_SEC,
};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Stdio};

/// Detects actually installed optional AI tools without auto-downloading or faking availability.
pub fn inspect_ai_models(paths: &NlePaths) -> Vec<NleAiModelStatus> {
    let defs: &[(&str, &str, &str, &str, &str, u64, &str, &[&str], bool)] = &[
        (
            "whisper",
            "Whisper / Faster-Whisper",
            "captions",
            "Offline speech recognition with Vietnamese Unicode & word timestamps",
            "MIT",
            480,
            "CPU (4+ cores) or NVIDIA GPU (2 GiB VRAM)",
            &["faster-whisper", "whisper"],
            false,
        ),
        (
            "piper",
            "Piper / Kokoro TTS",
            "audio",
            "Local offline text-to-speech synthesis",
            "MIT",
            120,
            "CPU",
            &["piper", "kokoro"],
            false,
        ),
        (
            "rvm",
            "RVM / MODNet",
            "matting",
            "Portrait background removal and replacement",
            "GPL-3.0 / Apache-2.0",
            320,
            "CPU or GPU",
            &["rvm", "modnet"],
            false,
        ),
        (
            "sam2",
            "SAM 2",
            "segmentation",
            "Interactive object segmentation and tracked masks",
            "Apache-2.0",
            850,
            "NVIDIA GPU (4+ GiB VRAM recommended)",
            &["sam2"],
            false,
        ),
        (
            "demucs",
            "Demucs",
            "audio",
            "Vocal and instrument stem separation",
            "MIT",
            640,
            "CPU or GPU (2+ GiB VRAM)",
            &["demucs"],
            false,
        ),
        (
            "realesrgan",
            "Real-ESRGAN",
            "restoration",
            "Video upscaling and restoration",
            "BSD-3-Clause",
            220,
            "Vulkan / CUDA GPU",
            &["realesrgan-ncnn-vulkan", "realesrgan"],
            false,
        ),
        (
            "rife",
            "RIFE",
            "interpolation",
            "Optical-flow frame interpolation",
            "MIT",
            160,
            "Vulkan / CUDA GPU",
            &["rife-ncnn-vulkan", "rife"],
            false,
        ),
    ];

    defs.iter()
        .map(
            |(id, name, category, desc, license, size_mb, hw, bins, cloud)| {
                let found_bin = bins.iter().find_map(|b| resolve_executable(b));
                let local_dir = paths.ai_models_dir.join(id);
                let has_local = local_dir.is_dir()
                    && std::fs::read_dir(&local_dir)
                        .map(|mut d| d.next().is_some())
                        .unwrap_or(false);
                let (status, note) = if found_bin.is_some() || has_local {
                    ("available", "Detected locally and ready on demand")
                } else {
                    ("not_installed", "Not installed. Optional manual install only; never auto-downloaded.")
                };
                NleAiModelStatus {
                    id: (*id).into(),
                    name: (*name).into(),
                    category: (*category).into(),
                    description: (*desc).into(),
                    license: (*license).into(),
                    disk_size_mb: *size_mb,
                    hardware_req: (*hw).into(),
                    status: status.into(),
                    local_path: has_local.then(|| local_dir.to_string_lossy().into_owned()),
                    executable: found_bin.map(|p| p.to_string_lossy().into_owned()),
                    requires_cloud_consent: *cloud,
                    note: note.into(),
                }
            },
        )
        .collect()
}

/// Real FFmpeg scene change detection (no external AI model required).
pub fn detect_scene_cuts(src: &Path, threshold: f64) -> AppResult<Vec<TimeUs>> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("ffmpeg not installed".into()))?;
    let th = threshold.clamp(0.1, 0.9);
    let out = Command::new(ffmpeg)
        .args(["-v", "info", "-i"])
        .arg(src)
        .args([
            "-vf",
            &format!("select='gt(scene,{th:.2})',showinfo"),
            "-f",
            "null",
            "-",
        ])
        .stdin(Stdio::null())
        .output()?;
    let log = String::from_utf8_lossy(&out.stderr);
    let mut cuts = Vec::new();
    for line in log.lines() {
        if let Some(idx) = line.find("pts_time:") {
            let token = line[idx + 9..].split_whitespace().next().unwrap_or("");
            if let Ok(secs) = token.parse::<f64>() {
                let us = (secs * US_PER_SEC as f64).round() as TimeUs;
                if us > 100_000 {
                    cuts.push(us);
                }
            }
        }
    }
    Ok(cuts)
}

/// Converts a natural-language editing request into a validated, structured `NleAgentEditPlan`.
/// Does not mutate SQLite directly; users preview and confirm destructive actions.
pub fn plan_natural_language_edit(project_id: &str, instruction: &str, timeline: &NleTimeline) -> NleAgentEditPlan {
    let lower = instruction.to_lowercase();
    let mut ops = Vec::new();
    let mut summaries = Vec::new();
    let mut requires_confirmation = false;

    if lower.contains("vertical") || lower.contains("9:16") || lower.contains("shorts") || lower.contains("tiktok") || lower.contains("dọc") {
        ops.push(NleEditOperation {
            op: "set_aspect".into(),
            track_id: None,
            clip_id: None,
            time_us: None,
            duration_us: None,
            text: None,
            transition_id: None,
            effect_id: None,
            volume: None,
            aspect: Some("9:16".into()),
            destructive: false,
            params: BTreeMap::new(),
        });
        summaries.push("Convert canvas to vertical 9:16 (1080×1920)");
    }

    if lower.contains("normalize") || lower.contains("chuẩn hóa âm thanh") || lower.contains("loudness") {
        ops.push(NleEditOperation {
            op: "normalize_audio".into(),
            track_id: None,
            clip_id: None,
            time_us: None,
            duration_us: None,
            text: None,
            transition_id: None,
            effect_id: None,
            volume: Some(1.0),
            aspect: None,
            destructive: false,
            params: BTreeMap::from([("targetLufs".into(), serde_json::json!(-14.0))]),
        });
        summaries.push("Normalize audio clips to -14 LUFS");
    }

    if lower.contains("transition") || lower.contains("chuyển cảnh") || lower.contains("fade") {
        ops.push(NleEditOperation {
            op: "add_transition".into(),
            track_id: None,
            clip_id: None,
            time_us: None,
            duration_us: Some(500_000),
            text: None,
            transition_id: Some("crossDissolve".into()),
            effect_id: None,
            volume: None,
            aspect: None,
            destructive: false,
            params: BTreeMap::new(),
        });
        summaries.push("Apply smooth Cross Dissolve (0.5s) transitions between adjacent video clips");
    }

    if lower.contains("color") || lower.contains("chỉnh màu") || lower.contains("warm") || lower.contains("cinematic") {
        ops.push(NleEditOperation {
            op: "apply_color_preset".into(),
            track_id: None,
            clip_id: None,
            time_us: None,
            duration_us: None,
            text: None,
            transition_id: None,
            effect_id: None,
            volume: None,
            aspect: None,
            destructive: false,
            params: BTreeMap::from([("contrast".into(), serde_json::json!(0.12)), ("saturation".into(), serde_json::json!(1.12)), ("temperature".into(), serde_json::json!(0.1))]),
        });
        summaries.push("Apply warm balanced color correction preset");
    }

    if lower.contains("title") || lower.contains("text") || lower.contains("tiêu đề") || lower.contains("animate text") {
        ops.push(NleEditOperation {
            op: "add_text".into(),
            track_id: None,
            clip_id: None,
            time_us: Some(0),
            duration_us: Some(3_000_000),
            text: Some(if lower.contains("tiếng việt") || lower.contains("việt") || lower.contains("tiêu đề") {
                "Tiêu đề mới".into()
            } else {
                "Featured Title".into()
            }),
            transition_id: None,
            effect_id: None,
            volume: None,
            aspect: None,
            destructive: false,
            params: BTreeMap::from([("animation".into(), serde_json::json!("pop"))]),
        });
        summaries.push("Add animated title overlay at 00:00");
    }

    if lower.contains("silent") || lower.contains("silence") || lower.contains("im lặng") || lower.contains("remove") || lower.contains("xóa") {
        if let Some(first_vid) = timeline.tracks.iter().find(|t| t.kind == TrackKind::Video).and_then(|t| t.clips.first()) {
            if lower.contains("delete") || lower.contains("remove") || lower.contains("xóa") {
                requires_confirmation = true;
                ops.push(NleEditOperation {
                    op: "add_marker".into(),
                    track_id: None,
                    clip_id: Some(first_vid.id.clone()),
                    time_us: Some(first_vid.start_us),
                    duration_us: None,
                    text: Some("Silence check candidate (run Silence Detect tool for exact timestamps)".into()),
                    transition_id: None,
                    effect_id: None,
                    volume: None,
                    aspect: None,
                    destructive: false,
                    params: BTreeMap::new(),
                });
                summaries.push("Mark clip for FFmpeg silence detection & removal (non-destructive review)");
            }
        }
    }

    if ops.is_empty() {
        ops.push(NleEditOperation {
            op: "add_marker".into(),
            track_id: None,
            clip_id: None,
            time_us: Some(0),
            duration_us: None,
            text: Some(format!("Note: {}", instruction.chars().take(80).collect::<String>())),
            transition_id: None,
            effect_id: None,
            volume: None,
            aspect: None,
            destructive: false,
            params: BTreeMap::new(),
        });
        summaries.push("Add timeline note marker (no destructive operation inferred)");
    }

    NleAgentEditPlan {
        plan_id: uuid::Uuid::new_v4().to_string(),
        schema_version: 1,
        project_id: project_id.into(),
        summary: summaries.join(" • "),
        requires_confirmation,
        operations: ops,
    }
}

/// Applies validated `NleEditOperation` commands transactionally to a cloned timeline.
pub fn apply_edit_operations(
    timeline: &NleTimeline,
    ops: &[NleEditOperation],
    confirmed_destructive: bool,
) -> AppResult<NleTimeline> {
    if ops.iter().any(|o| o.destructive) && !confirmed_destructive {
        return Err(AppError::PermissionDenied(
            "Explicit user confirmation required for destructive operations".into(),
        ));
    }
    let mut next = timeline.clone();
    for op in ops {
        match op.op.as_str() {
            "set_aspect" => {
                if let Some(ref aspect) = op.aspect {
                    let (w, h) = resolution_for_aspect(aspect);
                    next.width = w;
                    next.height = h;
                    next.aspect_preset = aspect.clone();
                }
            }
            "normalize_audio" => {
                let target = op.params.get("targetLufs").and_then(|v| v.as_f64()).unwrap_or(-14.0);
                for tr in &mut next.tracks {
                    if matches!(tr.kind, TrackKind::Audio | TrackKind::Video) {
                        for c in &mut tr.clips {
                            c.audio.normalize_lufs = Some(target);
                        }
                    }
                }
            }
            "add_transition" => {
                let tid = op.transition_id.clone().unwrap_or_else(|| "crossDissolve".into());
                let dur = op.duration_us.unwrap_or(500_000);
                for tr in &mut next.tracks {
                    if tr.kind == TrackKind::Video {
                        let len = tr.clips.len();
                        for i in 1..len {
                            let safe_dur = dur.min(tr.clips[i].duration_us / 3).min(tr.clips[i - 1].duration_us / 3);
                            if safe_dur >= 50_000 {
                                tr.clips[i].transition_in = Some(ClipTransition {
                                    transition_id: tid.clone(),
                                    duration_us: safe_dur,
                                    params: BTreeMap::new(),
                                });
                            }
                        }
                    }
                }
            }
            "apply_color_preset" => {
                let contrast = op.params.get("contrast").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let sat = op.params.get("saturation").and_then(|v| v.as_f64()).unwrap_or(1.0);
                let temp = op.params.get("temperature").and_then(|v| v.as_f64()).unwrap_or(0.0);
                for tr in &mut next.tracks {
                    if matches!(tr.kind, TrackKind::Video | TrackKind::Overlay) {
                        for c in &mut tr.clips {
                            c.color.contrast = (c.color.contrast + contrast).clamp(-1.0, 1.0);
                            c.color.saturation = sat.clamp(0.0, 3.0);
                            c.color.temperature = (c.color.temperature + temp).clamp(-1.0, 1.0);
                        }
                    }
                }
            }
            "add_text" => {
                let anim = op.params.get("animation").and_then(|v| v.as_str()).unwrap_or("pop");
                if let Some(tr) = next.tracks.iter_mut().find(|t| t.kind == TrackKind::Text) {
                    let mut clip = NleClip::new_basic(
                        uuid::Uuid::new_v4().to_string(),
                        op.text.clone().unwrap_or_else(|| "Title".into()),
                        ClipKind::Text,
                        None,
                        op.time_us.unwrap_or(0),
                        op.duration_us.unwrap_or(3_000_000),
                    );
                    clip.text = Some(TextStyle {
                        content: op.text.clone().unwrap_or_else(|| "Title".into()),
                        animation_preset: anim.into(),
                        ..TextStyle::default()
                    });
                    tr.clips.push(clip);
                }
            }
            "add_effect" => {
                if let (Some(cid), Some(eid)) = (&op.clip_id, &op.effect_id) {
                    for tr in &mut next.tracks {
                        if let Some(c) = tr.clips.iter_mut().find(|x| &x.id == cid) {
                            c.effects.push(ClipEffect {
                                id: uuid::Uuid::new_v4().to_string(),
                                effect_id: eid.clone(),
                                enabled: true,
                                intensity: 0.7,
                                params: BTreeMap::new(),
                            });
                        }
                    }
                }
            }
            "add_marker" => {
                add_marker(
                    &mut next,
                    op.time_us.unwrap_or(0),
                    op.text.clone().unwrap_or_else(|| "Marker".into()),
                    "#C84435".into(),
                    "note".into(),
                );
            }
            "split_clip" => {
                if let (Some(cid), Some(t)) = (&op.clip_id, op.time_us) {
                    split_clip(&mut next, cid, t).map_err(AppError::Internal)?;
                }
            }
            "trim_clip" => {
                if let (Some(cid), Some(t), Some(d)) = (&op.clip_id, op.time_us, op.duration_us) {
                    trim_clip(&mut next, cid, t, d, false).map_err(AppError::Internal)?;
                }
            }
            "ripple_delete" => {
                if let Some(cid) = &op.clip_id {
                    ripple_delete_clip(&mut next, cid).map_err(AppError::Internal)?;
                }
            }
            other => {
                return Err(AppError::Internal(format!("Unsupported NLE agent operation: {other}")));
            }
        }
    }
    next.recompute_duration();
    Ok(next)
}
