//! Technical quality inspection: timeline checks, rendered pixel analysis, audio analysis,
//! motion analysis and structured finding generation. All measurements run on real timeline
//! data or real rendered output; nothing here fabricates scores or claims human taste.
use super::observe;
use super::{
    check_cancel, now_iso, project_or_not_found, QualityReport, ResourceUsage, ReviewBudget,
    Finding, Observation, Severity, REVIEW_REPORT_SCHEMA_VERSION,
};
use crate::error::{AppError, AppResult};
use crate::paths::resolve_executable;
use crate::video_editor::audio::measure_loudness;
use crate::video_editor::keyframes::apply_easing;
use crate::video_editor::storage::NleDatabase;
use crate::video_editor::types::{
    ClipKind, EasingKind, NleClip, NleMediaAsset, NleProject, SpeedPoint, TrackKind, US_PER_SEC,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameStat {
    pub timestamp_us: i64,
    pub observation_id: String,
    pub mean_luma: f64,
    pub luma_std: f64,
    pub mean_saturation: f64,
    pub highlight_clip_ratio: f64,
    pub shadow_clip_ratio: f64,
    pub black: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisualAnalysis {
    pub project_id: String,
    pub timeline_revision: i64,
    pub frames_sampled: u32,
    pub mean_luma: f64,
    pub mean_contrast: f64,
    pub mean_saturation: f64,
    pub highlight_clip_ratio: f64,
    pub shadow_clip_ratio: f64,
    pub black_frame_ratio: f64,
    pub luma_range: f64,
    pub saturation_range: f64,
    pub frames: Vec<FrameStat>,
    pub findings: Vec<Finding>,
    pub contact_sheet_observation_id: Option<String>,
    pub observation_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AudioStats {
    pub rendered: bool,
    pub status: String,
    pub sample_rate: u32,
    pub channels: u32,
    pub duration_us: i64,
    pub peak: f64,
    pub peak_db: f64,
    pub peak_at_us: i64,
    pub rms: f64,
    pub clipped_sample_ratio: f64,
    pub clipped_samples: u64,
    pub silence_ratio: f64,
    pub left_rms: f64,
    pub right_rms: f64,
    pub balance_db: f64,
    pub max_rms_jump: f64,
    pub max_rms_jump_at_us: i64,
    pub leading_rms: f64,
    pub trailing_rms: f64,
    pub integrated_lufs: Option<f64>,
    pub loudness_range: Option<f64>,
    pub true_peak_db: Option<f64>,
    pub findings: Vec<Finding>,
    pub observation_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MotionDiscontinuity {
    pub time_us: i64,
    pub frame_diff: f64,
    pub at_clip_boundary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FreezeRange {
    pub start_us: i64,
    pub end_us: i64,
    pub duration_us: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MotionAnalysis {
    pub project_id: String,
    pub timeline_revision: i64,
    pub start_us: i64,
    pub end_us: i64,
    pub fps: f64,
    pub frames_analyzed: u32,
    pub mean_frame_diff: f64,
    pub max_frame_diff: f64,
    pub median_frame_diff: f64,
    pub discontinuities: Vec<MotionDiscontinuity>,
    pub freezes: Vec<FreezeRange>,
    pub keyframe_max_step_per_frame: f64,
    pub speed_max_ratio: f64,
    pub findings: Vec<Finding>,
    pub observation_ids: Vec<String>,
}

// ---------------------------------------------------------------------------
// Finding helpers
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn finding(
    key: Option<String>,
    category: &str,
    severity: Severity,
    classification: &str,
    description: impl Into<String>,
    evidence: Vec<String>,
    suggested_correction: Option<String>,
    proposed_operations: Vec<Value>,
    expected_impact: Option<String>,
    timestamp_us: Option<i64>,
    track_id: Option<String>,
    clip_id: Option<String>,
    keyframe_id: Option<String>,
    effect_id: Option<String>,
) -> Finding {
    Finding {
        id: super::new_id("find"),
        key,
        category: category.into(),
        severity,
        confidence: None,
        classification: classification.into(),
        timestamp_us,
        range_start_us: timestamp_us,
        range_end_us: None,
        track_id,
        clip_id,
        keyframe_id,
        effect_id,
        observation_ids: Vec::new(),
        description: description.into(),
        evidence,
        suggested_correction,
        proposed_operations,
        expected_impact,
        required_capabilities: vec!["local_ffmpeg".into()],
        status: "open".into(),
        source: "technical".into(),
    }
}


// ---------------------------------------------------------------------------
// Text safe-area layout metrics (objective timeline geometry, not OCR)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextLayoutMetric {
    pub clip_id: String,
    pub text: String,
    pub font_size: f64,
    pub estimated_width_px: f64,
    pub estimated_height_px: f64,
    pub box_left_px: f64,
    pub box_top_px: f64,
    pub box_right_px: f64,
    pub box_bottom_px: f64,
    pub safe_margin_px: f64,
    pub violations: Vec<String>,
}

fn text_layout_metric(project: &NleProject, clip: &NleClip) -> Option<TextLayoutMetric> {
    let ts = clip.text.as_ref()?;
    if ts.content.trim().is_empty() {
        return None;
    }
    let w = project.timeline.width as f64;
    let h = project.timeline.height as f64;
    let safe = (w.min(h) * 0.05).max(8.0);
    let lines: Vec<&str> = ts.content.split('\n').collect();
    let max_chars = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1).max(1) as f64;
    let line_count = lines.len().max(1) as f64;
    let weight_factor = if ts.font_weight >= 600 { 0.585 } else { 0.555 };
    let spacing = ts.letter_spacing.max(0.0);
    let width = max_chars * (ts.font_size * weight_factor + spacing) + ts.stroke_width.max(0.0) * 2.0;
    let height = line_count * ts.font_size * ts.line_height.clamp(0.8, 3.0) + ts.stroke_width.max(0.0) * 2.0;
    let anchor_x = w * (0.5 + clip.transform.x.clamp(-2.0, 2.0));
    let anchor_y = h * (0.5 + clip.transform.y.clamp(-2.0, 2.0));
    let (left, right) = match ts.align.as_str() {
        "left" => (anchor_x, anchor_x + width),
        "right" => (anchor_x - width, anchor_x),
        _ => (anchor_x - width / 2.0, anchor_x + width / 2.0),
    };
    let top = anchor_y - height / 2.0;
    let bottom = anchor_y + height / 2.0;
    let mut violations = Vec::new();
    if left < 0.0 || right > w || top < 0.0 || bottom > h {
        violations.push("outside_canvas".into());
    } else if left < safe || right > w - safe || top < safe || bottom > h - safe {
        violations.push("outside_safe_area".into());
    }
    if width > w * 0.9 {
        violations.push("too_wide".into());
    }
    if ts.font_size > h * 0.2 {
        violations.push("font_too_large".into());
    }
    if line_count > 4.0 {
        violations.push("too_many_lines".into());
    }
    Some(TextLayoutMetric {
        clip_id: clip.id.clone(),
        text: ts.content.clone(),
        font_size: ts.font_size,
        estimated_width_px: width,
        estimated_height_px: height,
        box_left_px: left,
        box_top_px: top,
        box_right_px: right,
        box_bottom_px: bottom,
        safe_margin_px: safe,
        violations,
    })
}

fn text_safe_fix_operations(project: &NleProject, clip: &NleClip, metric: &TextLayoutMetric) -> (Vec<Value>, f64, f64, f64) {
    let w = project.timeline.width as f64;
    let h = project.timeline.height as f64;
    let ts = clip.text.as_ref().unwrap();
    let lines: Vec<&str> = ts.content.split('\n').collect();
    let max_chars = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1).max(1) as f64;
    let line_count = lines.len().max(1) as f64;
    let weight_factor = if ts.font_weight >= 600 { 0.585 } else { 0.555 };
    let spacing = ts.letter_spacing.max(0.0);
    let max_width = (w * 0.84).max(80.0);
    let max_height = (h * 0.78).max(60.0);
    let size_for_width = max_width / (max_chars * weight_factor + spacing).max(0.01);
    let size_for_height = max_height / (line_count * ts.line_height.clamp(0.8, 3.0)).max(0.01);
    let new_size = ts
        .font_size
        .min(size_for_width)
        .min(size_for_height)
        .clamp(10.0, ts.font_size);
    let new_width = max_chars * (new_size * weight_factor + spacing) + ts.stroke_width.max(0.0) * 2.0;
    let new_height = line_count * new_size * ts.line_height.clamp(0.8, 3.0) + ts.stroke_width.max(0.0) * 2.0;
    let safe = (w.min(h) * 0.055).max(8.0);
    let anchor_x = w * (0.5 + clip.transform.x.clamp(-2.0, 2.0));
    let anchor_y = h * (0.5 + clip.transform.y.clamp(-2.0, 2.0));
    let cur_left = match ts.align.as_str() {
        "left" => anchor_x,
        "right" => anchor_x - new_width,
        _ => anchor_x - new_width / 2.0,
    };
    let cur_right = cur_left + new_width;
    let new_anchor_x = if cur_left < safe {
        match ts.align.as_str() {
            "left" => safe,
            "right" => safe + new_width,
            _ => safe + new_width / 2.0,
        }
    } else if cur_right > w - safe {
        match ts.align.as_str() {
            "left" => w - safe - new_width,
            "right" => w - safe,
            _ => w - safe - new_width / 2.0,
        }
    } else {
        anchor_x
    };
    let cur_top = anchor_y - new_height / 2.0;
    let new_anchor_y = if cur_top < safe {
        safe + new_height / 2.0
    } else if cur_top + new_height > h - safe {
        h - safe - new_height / 2.0
    } else {
        anchor_y
    };
    let new_tx = (new_anchor_x / w - 0.5).clamp(-1.0, 1.0);
    let new_ty = (new_anchor_y / h - 0.5).clamp(-1.0, 1.0);
    let mut ops = Vec::new();
    if (new_size - ts.font_size).abs() > 0.05 {
        ops.push(json!({ "type": "update_text", "clip_id": clip.id, "font_size": (new_size * 10.0).round() / 10.0 }));
    }
    if (new_tx - clip.transform.x).abs() > 0.0005 || (new_ty - clip.transform.y).abs() > 0.0005 {
        ops.push(json!({
            "type": "set_transform",
            "clip_id": clip.id,
            "x": (new_tx * 10000.0).round() / 10000.0,
            "y": (new_ty * 10000.0).round() / 10000.0,
        }));
    }
    if ops.is_empty() {
        // Even if rounding yielded the same transform, add an explicit font size safety reduction
        let reduced = (ts.font_size * 0.85).max(8.0);
        ops.push(json!({ "type": "update_text", "clip_id": clip.id, "font_size": (reduced * 10.0).round() / 10.0 }));
        ops.push(json!({ "type": "set_transform", "clip_id": clip.id, "x": 0.0, "y": clip.transform.y.clamp(-0.8, 0.8) }));
    }
    let _ = metric;
    (ops, new_size, new_tx, new_ty)
}

pub fn text_safe_area_findings(project: &NleProject) -> Vec<Finding> {
    let mut out = Vec::new();
    for track in &project.timeline.tracks {
        if !track.visible || track.locked {
            continue;
        }
        for clip in &track.clips {
            if !clip.enabled || clip.kind != ClipKind::Text {
                continue;
            }
            let Some(metric) = text_layout_metric(project, clip) else { continue };
            if metric.violations.is_empty() {
                continue;
            }
            let (ops, new_size, new_tx, new_ty) = text_safe_fix_operations(project, clip, &metric);
            let clipped = metric.violations.iter().any(|v| v == "outside_canvas");
            let severity = if clipped { Severity::Major } else { Severity::Minor };
            let key = format!("text_safe_area:{}", clip.id);
            let mut f = finding(
                Some(key),
                "typography",
                severity,
                "objective",
                format!(
                    "Text clip '{}' violates canvas/safe-area bounds ({})",
                    clip.name,
                    metric.violations.join(", ")
                ),
                vec![
                    format!("violations={}", metric.violations.join(",")),
                    format!(
                        "estimated_box_px=({:.1},{:.1})-({:.1},{:.1}) canvas={}x{} safe_margin={:.1}px",
                        metric.box_left_px, metric.box_top_px, metric.box_right_px, metric.box_bottom_px,
                        project.timeline.width, project.timeline.height, metric.safe_margin_px
                    ),
                    format!(
                        "method=timeline_text_layout_metrics (font_size={:.1}, chars={}, lines={}); not OCR",
                        metric.font_size,
                        metric.text.chars().count(),
                        metric.text.lines().count().max(1)
                    ),
                ],
                Some(format!(
                    "Reduce font size and reposition the text inside the safe area (font {:.1} -> {:.1}, x -> {:.3}, y -> {:.3})",
                    metric.font_size, new_size, new_tx, new_ty
                )),
                ops,
                Some("Move text fully inside the safe area without changing its content or style family".into()),
                Some(clip.start_us),
                Some(track.id.clone()),
                Some(clip.id.clone()),
                None,
                None,
            );
            f.required_capabilities = vec!["editor.update_text".into(), "editor.set_transform".into()];
            out.push(f);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Subtitle checks
// ---------------------------------------------------------------------------

pub fn subtitle_findings(project: &NleProject) -> Vec<Finding> {
    let mut out = Vec::new();
    let h = project.timeline.height as f64;
    for track in &project.timeline.tracks {
        if !track.visible || track.locked {
            continue;
        }
        for clip in &track.clips {
            if !clip.enabled || clip.kind != ClipKind::Subtitle {
                continue;
            }
            if clip.subtitles.is_empty() {
                out.push(finding(
                    Some(format!("subtitle_empty:{}", clip.id)),
                    "subtitles",
                    Severity::Minor,
                    "objective",
                    format!("Subtitle clip '{}' has no cue text", clip.name),
                    vec!["subtitles=[]".into()],
                    Some("Add caption text or remove the empty cue".into()),
                    Vec::new(),
                    None,
                    Some(clip.start_us),
                    Some(track.id.clone()),
                    Some(clip.id.clone()),
                    None,
                    None,
                ));
            }
            if let Some(ts) = &clip.text {
                if ts.font_size > h * 0.12 {
                    let new_size = (h * 0.055).clamp(18.0, 72.0);
                    out.push(finding(
                        Some(format!("subtitle_font_size:{}", clip.id)),
                        "subtitles",
                        Severity::Minor,
                        "objective",
                        format!("Subtitle font size {:.1}px exceeds 12% of frame height", ts.font_size),
                        vec![format!("font_size={:.1} height={}", ts.font_size, h as u32)],
                        Some(format!("Reduce subtitle font to {new_size:.1}px")),
                        vec![json!({ "type": "update_subtitle", "clip_id": clip.id, "font_size": new_size })],
                        Some("Keep captions readable inside the bottom safe margin".into()),
                        Some(clip.start_us),
                        Some(track.id.clone()),
                        Some(clip.id.clone()),
                        None,
                        None,
                    ));
                }
            }
            let mut sorted: Vec<_> = clip.subtitles.iter().collect();
            sorted.sort_by_key(|c| c.start_us);
            for (i, cue) in sorted.iter().enumerate() {
                if cue.start_us < 0 || cue.end_us <= cue.start_us || cue.end_us > clip.duration_us {
                    let new_start = cue.start_us.clamp(0, clip.duration_us.saturating_sub(200_000).max(0));
                    let new_end = cue.end_us.clamp(new_start + 200_000, clip.duration_us.max(new_start + 200_000));
                    out.push(finding(
                        Some(format!("subtitle_timing:{}:{}", clip.id, cue.id)),
                        "subtitles",
                        Severity::Minor,
                        "objective",
                        format!("Subtitle cue timing is invalid or overflows the clip: '{}'", cue.text.chars().take(32).collect::<String>()),
                        vec![format!("cue_start_us={} cue_end_us={} clip_duration_us={}", cue.start_us, cue.end_us, clip.duration_us)],
                        Some("Clamp cue start/end timestamps inside the subtitle clip".into()),
                        vec![json!({ "type": "update_subtitle", "clip_id": clip.id, "cue_id": cue.id, "cue_start_us": new_start, "cue_end_us": new_end })],
                        Some("Captions remain on screen for the correct duration".into()),
                        Some(clip.start_us + cue.start_us.max(0)),
                        Some(track.id.clone()),
                        Some(clip.id.clone()),
                        None,
                        None,
                    ));
                }
                if i > 0 {
                    let prev = sorted[i - 1];
                    if cue.start_us < prev.end_us && cue.start_us >= prev.start_us {
                        out.push(finding(
                            Some(format!("subtitle_overlap:{}:{}", clip.id, cue.id)),
                            "subtitles",
                            Severity::Minor,
                            "objective",
                            "Overlapping subtitle cues on the same clip",
                            vec![format!("prev_end_us={} next_start_us={}", prev.end_us, cue.start_us)],
                            Some("Start the next cue where the previous cue ends".into()),
                            vec![json!({ "type": "update_subtitle", "clip_id": clip.id, "cue_id": cue.id, "cue_start_us": prev.end_us.min(cue.end_us.saturating_sub(100_000)) })],
                            Some("Prevent stacked/unreadable captions".into()),
                            Some(clip.start_us + cue.start_us),
                            Some(track.id.clone()),
                            Some(clip.id.clone()),
                            None,
                            None,
                        ));
                    }
                }
                let longest = cue.text.lines().map(|l| l.chars().count()).max().unwrap_or(0);
                if longest > 90 {
                    out.push(finding(
                        Some(format!("subtitle_long:{}:{}", clip.id, cue.id)),
                        "subtitles",
                        Severity::Minor,
                        "objective",
                        format!("Subtitle cue has {longest} characters on one line"),
                        vec![format!("max_line_chars={longest}")],
                        Some("Split the caption into shorter cues or reduce line length".into()),
                        Vec::new(),
                        None,
                        Some(clip.start_us + cue.start_us),
                        Some(track.id.clone()),
                        Some(clip.id.clone()),
                        None,
                        None,
                    ));
                }
            }
        }
    }
    out
}

pub fn inspect_subtitles_only(project: &NleProject) -> Vec<Finding> {
    subtitle_findings(project)
}

// ---------------------------------------------------------------------------
// Masks, effects, color parameter, keyframes, speed curves, structure
// ---------------------------------------------------------------------------

pub fn mask_effect_color_findings(project: &NleProject) -> Vec<Finding> {
    let mut out = Vec::new();
    for track in &project.timeline.tracks {
        for clip in &track.clips {
            if !clip.enabled {
                continue;
            }
            for mask in &clip.masks {
                if !mask.enabled {
                    continue;
                }
                if mask.feather < 0.02 {
                    let new_feather = 0.08;
                    out.push(finding(
                        Some(format!("mask_feather:{}:{}", clip.id, mask.id)),
                        "masking",
                        Severity::Minor,
                        "objective",
                        format!("Mask on clip '{}' has harsh edge (feather {:.3})", clip.name, mask.feather),
                        vec![format!("mask_id={} feather={:.3} shape={:?}", mask.id, mask.feather, mask.shape)],
                        Some(format!("Increase mask feather to {new_feather:.2} for a natural edge")),
                        vec![json!({ "type": "update_mask", "clip_id": clip.id, "mask_id": mask.id, "feather": new_feather })],
                        Some("Soften mask alpha edge while preserving masked subject".into()),
                        Some(clip.start_us + clip.duration_us / 2),
                        Some(track.id.clone()),
                        Some(clip.id.clone()),
                        None,
                        None,
                    ));
                }
                if mask.width > 1.5 || mask.height > 1.5 {
                    out.push(finding(
                        Some(format!("mask_bounds:{}:{}", clip.id, mask.id)),
                        "masking",
                        Severity::Minor,
                        "objective",
                        format!("Mask dimensions are unusually large ({:.2}x{:.2})", mask.width, mask.height),
                        vec![format!("mask_id={} width={:.2} height={:.2}", mask.id, mask.width, mask.height)],
                        Some("Clamp mask size near the frame bounds".into()),
                        vec![json!({ "type": "update_mask", "clip_id": clip.id, "mask_id": mask.id, "width": mask.width.min(1.4), "height": mask.height.min(1.4) })],
                        Some("Avoid unintended oversized mask spill".into()),
                        Some(clip.start_us + clip.duration_us / 2),
                        Some(track.id.clone()),
                        Some(clip.id.clone()),
                        None,
                        None,
                    ));
                }
            }
            for fx in &clip.effects {
                if fx.enabled && fx.intensity > 0.9 {
                    out.push(finding(
                        Some(format!("effect_intensity:{}:{}", clip.id, fx.id)),
                        "graphics",
                        Severity::Minor,
                        "objective",
                        format!("Effect '{}' is at extreme intensity {:.2}", fx.effect_id, fx.intensity),
                        vec![format!("effect_instance_id={} effect_id={} intensity={:.2}", fx.id, fx.effect_id, fx.intensity)],
                        Some("Reduce intensity to 0.45 unless the extreme look is intentional".into()),
                        vec![json!({ "type": "update_effect", "clip_id": clip.id, "effect_instance_id": fx.id, "intensity": 0.45 })],
                        Some("Reduce distracting over-processed visual treatment".into()),
                        Some(clip.start_us),
                        Some(track.id.clone()),
                        Some(clip.id.clone()),
                        None,
                        Some(fx.id.clone()),
                    ));
                }
            }
            if matches!(track.kind, TrackKind::Video | TrackKind::Overlay) {
                let c = &clip.color;
                if c.saturation > 1.75 {
                    let new_sat = 1.05;
                    out.push(finding(
                        Some(format!("color_excessive:{}:saturation", clip.id)),
                        "color",
                        Severity::Minor,
                        "objective",
                        format!("Clip '{}' saturation grade {:.2} is extreme (neutral = 1.0)", clip.name, c.saturation),
                        vec![format!("color.saturation={:.2}", c.saturation)],
                        Some(format!("Reduce saturation to {new_sat:.2}")),
                        vec![json!({ "type": "set_color_grading", "clip_id": clip.id, "saturation": new_sat })],
                        Some("Bring rendered saturation back toward a natural range".into()),
                        Some(clip.start_us),
                        Some(track.id.clone()),
                        Some(clip.id.clone()),
                        None,
                        None,
                    ));
                }
                if c.contrast > 0.75 {
                    let v = 0.35;
                    out.push(finding(
                        Some(format!("color_excessive:{}:contrast", clip.id)),
                        "color",
                        Severity::Minor,
                        "objective",
                        format!("Clip '{}' contrast grade {:.2} is extreme", clip.name, c.contrast),
                        vec![format!("color.contrast={:.2}", c.contrast)],
                        Some(format!("Reduce contrast to {v:.2}")),
                        vec![json!({ "type": "set_color_grading", "clip_id": clip.id, "contrast": v })],
                        Some("Prevent crushed shadows / clipped highlights".into()),
                        Some(clip.start_us),
                        Some(track.id.clone()),
                        Some(clip.id.clone()),
                        None,
                        None,
                    ));
                }
                if c.exposure.abs() > 0.85 {
                    let v = (c.exposure * 0.4).clamp(-0.5, 0.5);
                    out.push(finding(
                        Some(format!("color_excessive:{}:exposure", clip.id)),
                        "color",
                        Severity::Minor,
                        "objective",
                        format!("Clip '{}' exposure grade {:+.2} is extreme", clip.name, c.exposure),
                        vec![format!("color.exposure={:+.2}", c.exposure)],
                        Some(format!("Reduce exposure to {v:+.2}")),
                        vec![json!({ "type": "set_color_grading", "clip_id": clip.id, "exposure": v })],
                        Some("Recover highlight detail and balanced brightness".into()),
                        Some(clip.start_us),
                        Some(track.id.clone()),
                        Some(clip.id.clone()),
                        None,
                        None,
                    ));
                }
                if c.temperature.abs() > 0.85 {
                    let v = (c.temperature * 0.4).clamp(-0.4, 0.4);
                    out.push(finding(
                        Some(format!("color_excessive:{}:temperature", clip.id)),
                        "color",
                        Severity::Minor,
                        "objective",
                        format!("Clip '{}' temperature grade {:+.2} is extreme", clip.name, c.temperature),
                        vec![format!("color.temperature={:+.2}", c.temperature)],
                        Some(format!("Reduce temperature shift to {v:+.2}")),
                        vec![json!({ "type": "set_color_grading", "clip_id": clip.id, "temperature": v })],
                        Some("Keep color balance consistent".into()),
                        Some(clip.start_us),
                        Some(track.id.clone()),
                        Some(clip.id.clone()),
                        None,
                        None,
                    ));
                }
            }
        }
    }
    out
}

fn keyframe_prop_kind(prop: &str) -> &'static str {
    match prop {
        "x" | "y" | "positionX" | "positionY" => "position",
        "scale" => "scale",
        "rotation" | "rotationDeg" => "rotation",
        "opacity" => "opacity",
        _ => "other",
    }
}

fn keyframe_step_limit(prop: &str) -> f64 {
    match keyframe_prop_kind(prop) {
        "position" => 0.05,
        "scale" => 0.06,
        "rotation" => 8.0,
        "opacity" => 0.08,
        _ => f64::INFINITY,
    }
}

/// Maximum per-frame value step across all motion keyframe segments at 30fps evaluation.
pub fn keyframe_motion_metrics(project: &NleProject) -> (f64, Vec<Finding>) {
    let mut max_step = 0.0_f64;
    let mut out = Vec::new();
    let frame_us = project.timeline.fps.frame_duration_us().max(1);
    for track in &project.timeline.tracks {
        if track.locked {
            continue;
        }
        for clip in &track.clips {
            if !clip.enabled {
                continue;
            }
            for kt in &clip.keyframes {
                if !matches!(keyframe_prop_kind(&kt.property), "position" | "scale" | "rotation" | "opacity") {
                    continue;
                }
                let mut sorted: Vec<_> = kt.keyframes.iter().collect();
                sorted.sort_by_key(|k| k.time_us);
                for pair in sorted.windows(2) {
                    let (a, b) = (pair[0], pair[1]);
                    let span_us = (b.time_us - a.time_us).max(1);
                    let span_frames = (span_us as f64 / frame_us as f64).max(1.0);
                    let delta = b.value - a.value;
                    // Evaluate max actual per-frame step on this segment.
                    let mut prev = evaluate_segment(a.value, b.value, a.easing, a.bezier, 0.0);
                    let mut seg_max = 0.0_f64;
                    let steps = (span_frames.ceil() as usize).clamp(2, 120);
                    for s in 1..=steps {
                        let t = s as f64 / steps as f64;
                        let val = evaluate_segment(a.value, b.value, a.easing, a.bezier, t);
                        let step = (val - prev).abs() * (steps as f64 / span_frames.max(1.0));
                        if step > seg_max {
                            seg_max = step;
                        }
                        prev = val;
                    }
                    if seg_max > max_step {
                        max_step = seg_max;
                    }
                    // A hold keyframe with a meaningful delta creates an instantaneous jump.
                    if a.easing == EasingKind::Hold {
                        let hold_delta = match keyframe_prop_kind(&kt.property) {
                            "position" => delta.abs(),
                            "opacity" => delta.abs(),
                            "scale" => (delta.abs() / a.value.abs().max(1.0)).min(delta.abs()),
                            "rotation" => delta.abs(),
                            _ => 0.0,
                        };
                        let threshold = match keyframe_prop_kind(&kt.property) {
                            "position" => 0.12,
                            "scale" => 0.25,
                            "rotation" => 20.0,
                            "opacity" => 0.35,
                            _ => f64::INFINITY,
                        };
                        if hold_delta > threshold {
                            let severity = if seg_max > keyframe_step_limit(&kt.property) * 3.0 {
                                Severity::Major
                            } else {
                                Severity::Minor
                            };
                            let new_easing = "easeInOut";
                            let ts = clip.start_us + a.time_us;
                            out.push(finding(
                                Some(format!("motion_hold_jump:{}:{}:{}", clip.id, kt.property, a.id)),
                                "motion",
                                severity,
                                "objective",
                                format!(
                                    "Keyframe '{}' on clip '{}' uses Hold and jumps {:.3} in a single frame",
                                    kt.property, clip.name, delta
                                ),
                                vec![
                                    format!("property={} value_from={:.4} value_to={:.4} span_us={span_us}", kt.property, a.value, b.value),
                                    format!("easing=hold max_step_per_frame={seg_max:.4}; method=keyframe_evaluation_at_30fps"),
                                ],
                                Some(format!("Change hold easing to {new_easing} without changing start/end values")),
                                vec![json!({ "type": "update_keyframe", "clip_id": clip.id, "keyframe_id": a.id, "easing": new_easing })],
                                Some("Spread the abrupt jump across the intended segment while preserving endpoints".into()),
                                Some(ts),
                                Some(track.id.clone()),
                                Some(clip.id.clone()),
                                Some(a.id.clone()),
                                None,
                            ));
                        }
                    } else if seg_max > keyframe_step_limit(&kt.property) * 1.5
                        && matches!(a.easing, EasingKind::Linear | EasingKind::EaseIn | EasingKind::EaseOut)
                    {
                        // Cannot smooth without changing timing; report objective motion rate.
                        let ts = clip.start_us + a.time_us;
                        out.push(finding(
                            Some(format!("motion_fast_segment:{}:{}:{}", clip.id, kt.property, a.id)),
                            "motion",
                            Severity::Suggestion,
                            "objective",
                            format!(
                                "Keyframe segment on '{}' moves quickly ({:.4}/frame) with {} easing",
                                clip.id, seg_max, format!("{:?}", a.easing).to_lowercase()
                            ),
                            vec![format!("property={} delta={:.4} span_frames={:.1} max_step_per_frame={seg_max:.4}", kt.property, delta, span_frames)],
                            Some("Consider a slightly longer segment or adding ease-in/out keyframes if the motion is unintentional".into()),
                            Vec::new(),
                            Some("Smoother perceived motion (subjective depending on intent)".into()),
                            Some(ts),
                            Some(track.id.clone()),
                            Some(clip.id.clone()),
                            Some(a.id.clone()),
                            None,
                        ));
                    }
                }
            }
        }
    }
    (max_step, out)
}

fn evaluate_segment(a: f64, b: f64, easing: EasingKind, bezier: Option<[f64; 4]>, t: f64) -> f64 {
    a + (b - a) * apply_easing(t, easing, bezier)
}

fn smooth_speed_curve(points: &[SpeedPoint], max_ratio: f64) -> Vec<SpeedPoint> {
    let mut sorted: Vec<SpeedPoint> = points.to_vec();
    sorted.sort_by(|a, b| a.position.total_cmp(&b.position));
    if sorted.len() < 2 {
        return sorted;
    }
    let mut out: Vec<SpeedPoint> = Vec::new();
    fn push_segments(
        a: &SpeedPoint,
        b: &SpeedPoint,
        max_ratio: f64,
        depth: u32,
        out: &mut Vec<SpeedPoint>,
    ) {
        let ratio = (a.speed / b.speed).max(b.speed / a.speed);
        if ratio > max_ratio && depth < 8 && out.len() < 96 && b.position - a.position > 0.001 {
            let mid = SpeedPoint {
                position: (a.position + b.position) / 2.0,
                speed: (a.speed * b.speed).sqrt().clamp(0.1, 10.0),
            };
            push_segments(a, &mid, max_ratio, depth + 1, out);
            push_segments(&mid, b, max_ratio, depth + 1, out);
        } else {
            out.push(a.clone());
        }
    }
    for pair in sorted.windows(2) {
        push_segments(&pair[0], &pair[1], max_ratio, 0, &mut out);
    }
    if let Some(last) = sorted.last() {
        out.push(last.clone());
    }
    out.sort_by(|a, b| a.position.total_cmp(&b.position));
    out.dedup_by(|a, b| (a.position - b.position).abs() < 1e-9);
    out.truncate(128);
    out
}

pub fn max_speed_ratio(points: &[SpeedPoint]) -> (f64, usize) {
    let mut sorted: Vec<&SpeedPoint> = points.iter().collect();
    sorted.sort_by(|a, b| a.position.total_cmp(&b.position));
    let mut max_ratio = 1.0_f64;
    let mut idx = 0usize;
    for (i, pair) in sorted.windows(2).enumerate() {
        let r = (pair[0].speed / pair[1].speed).max(pair[1].speed / pair[0].speed);
        if r > max_ratio {
            max_ratio = r;
            idx = i;
        }
    }
    (max_ratio, idx)
}

pub fn speed_curve_findings(project: &NleProject) -> (f64, Vec<Finding>) {
    let mut max_ratio = 1.0_f64;
    let mut out = Vec::new();
    for track in &project.timeline.tracks {
        if track.locked {
            continue;
        }
        for clip in &track.clips {
            if !clip.enabled || clip.speed_ramp.len() < 2 {
                continue;
            }
            let mut sorted: Vec<&SpeedPoint> = clip.speed_ramp.iter().collect();
            sorted.sort_by(|a, b| a.position.total_cmp(&b.position));
            let (local_max, worst_idx) = max_speed_ratio(&clip.speed_ramp);
            if local_max > max_ratio {
                max_ratio = local_max;
            }
            let mut abrupt = false;
            for (i, pair) in sorted.windows(2).enumerate() {
                let ratio = (pair[0].speed / pair[1].speed).max(pair[1].speed / pair[0].speed);
                let gap = pair[1].position - pair[0].position;
                if ratio > 2.5 && gap < 0.35 {
                    abrupt = true;
                    let _ = i;
                }
            }
            if abrupt {
                let smoothed = smooth_speed_curve(&clip.speed_ramp, 2.0);
                let slow_mo = sorted
                    .iter()
                    .min_by(|a, b| a.speed.total_cmp(&b.speed))
                    .map(|p| (p.position, p.speed));
                let pair = if sorted.len() >= 2 {
                    (sorted[worst_idx.min(sorted.len() - 2)], sorted[(worst_idx + 1).min(sorted.len() - 1)])
                } else {
                    (sorted[0], sorted[0])
                };
                let pos = clip.start_us + (clip.duration_us as f64 * pair.0.position) as i64;
                out.push(finding(
                    Some(format!("speed_abrupt:{}", clip.id)),
                    "motion",
                    Severity::Minor,
                    "objective",
                    format!(
                        "Speed curve on clip '{}' jumps {:.2}x to {:.2}x abruptly over {:.3} of the clip",
                        clip.name, pair.0.speed, pair.1.speed, (pair.1.position - pair.0.position).abs()
                    ),
                    vec![
                        format!("max_adjacent_speed_ratio={local_max:.2}; method=timeline_speed_curve_inspection"),
                        format!("slow_motion_control={:?}", slow_mo),
                    ],
                    Some("Insert intermediate speed-ramp points to limit adjacent speed ratios to ~2x while preserving the slow-motion control point and endpoints".into()),
                    vec![json!({
                        "type": "set_speed_curve",
                        "clip_id": clip.id,
                        "points": smoothed.iter().map(|p| json!({ "position": (p.position * 100000.0).round() / 100000.0, "speed": (p.speed * 1000.0).round() / 1000.0 })).collect::<Vec<_>>(),
                    })],
                    Some("Smoother temporal speed ramp without losing the intended slow-motion moment".into()),
                    Some(pos),
                    Some(track.id.clone()),
                    Some(clip.id.clone()),
                    None,
                    None,
                ));
            }
        }
    }
    (max_ratio, out)
}

pub fn timeline_structural_findings(project: &NleProject, assets: &[NleMediaAsset]) -> Vec<Finding> {
    let mut out = Vec::new();
    let asset_map: BTreeMap<&str, &NleMediaAsset> = assets.iter().map(|a| (a.id.as_str(), a)).collect();
    let any_clip = project
        .timeline
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .find(|c| c.enabled);
    if any_clip.is_none() || project.timeline.duration_us <= 0 {
        out.push(finding(
            Some("empty_timeline".into()),
            "timeline",
            Severity::Critical,
            "objective",
            "Timeline has no enabled clips or zero duration",
            vec![format!("duration_us={} enabled_clips=0", project.timeline.duration_us)],
            Some("Add real media clips before exporting or reviewing".into()),
            Vec::new(),
            None,
            Some(0),
            None,
            None,
            None,
            None,
        ));
    }
    // Aspect preset consistency
    if let Some((a, b)) = project.timeline.aspect_preset.split_once(':') {
        if let (Ok(aw), Ok(ah)) = (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
            if aw > 0.0 && ah > 0.0 {
                let expected = aw / ah;
                let actual = project.timeline.width as f64 / project.timeline.height.max(1) as f64;
                if (expected - actual).abs() > 0.03 {
                    out.push(finding(
                        Some("aspect_mismatch".into()),
                        "composition",
                        Severity::Minor,
                        "objective",
                        format!(
                            "Aspect preset '{}' does not match canvas {}x{}",
                            project.timeline.aspect_preset, project.timeline.width, project.timeline.height
                        ),
                        vec![format!("expected_ratio={expected:.4} actual_ratio={actual:.4}")],
                        Some("Set project aspect ratio to match the intended canvas".into()),
                        Vec::new(),
                        Some("Prevent unintended letterboxing/stretching".into()),
                        Some(0),
                        None,
                        None,
                        None,
                        None,
                    ));
                }
            }
        }
    }
    for track in &project.timeline.tracks {
        for clip in &track.clips {
            if !clip.enabled {
                continue;
            }
            if let Some(aid) = &clip.asset_id {
                let exists = asset_map
                    .get(aid.as_str())
                    .map(|a| Path::new(&a.source_path).is_file())
                    .unwrap_or(false);
                if !exists {
                    out.push(finding(
                        Some(format!("missing_media:{}", clip.id)),
                        "timeline",
                        Severity::Critical,
                        "objective",
                        format!("Clip '{}' references missing media asset '{}'", clip.name, aid),
                        vec![format!(
                            "asset_id={} path={}",
                            aid,
                            asset_map.get(aid.as_str()).map(|a| a.source_path.as_str()).unwrap_or("<unregistered>")
                        )],
                        Some("Relink or re-import the missing media; do not export a broken timeline".into()),
                        Vec::new(),
                        Some("Restore usable output".into()),
                        Some(clip.start_us),
                        Some(track.id.clone()),
                        Some(clip.id.clone()),
                        None,
                        None,
                    ));
                }
            }
            if clip.duration_us <= 0 {
                out.push(finding(
                    Some(format!("invalid_duration:{}", clip.id)),
                    "timeline",
                    Severity::Major,
                    "objective",
                    format!("Clip '{}' has non-positive duration", clip.name),
                    vec![format!("duration_us={}", clip.duration_us)],
                    Some("Correct the clip duration".into()),
                    Vec::new(),
                    None,
                    Some(clip.start_us),
                    Some(track.id.clone()),
                    Some(clip.id.clone()),
                    None,
                    None,
                ));
            }
        }
    }
    // Primary video track gap/overlap inspection (first Video track containing clips)
    if let Some(track) = project
        .timeline
        .tracks
        .iter()
        .find(|t| t.kind == TrackKind::Video && t.clips.iter().any(|c| c.enabled))
    {
        let mut clips: Vec<&NleClip> = track.clips.iter().filter(|c| c.enabled).collect();
        clips.sort_by_key(|c| c.start_us);
        for pair in clips.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if b.start_us > a.end_us() + 250_000 {
                out.push(finding(
                    Some(format!("timeline_gap:{}:{}:{}", track.id, a.id, b.id)),
                    "timeline",
                    Severity::Minor,
                    "objective",
                    format!(
                        "Timeline gap of {:.2}s on video track '{}' between '{}' and '{}'",
                        (b.start_us - a.end_us()) as f64 / US_PER_SEC as f64,
                        track.name, a.name, b.name
                    ),
                    vec![format!("gap_start_us={} gap_end_us={} gap_us={}", a.end_us(), b.start_us, b.start_us - a.end_us())],
                    Some("Close the gap or confirm it is an intentional pause".into()),
                    Vec::new(),
                    Some("Remove unintended black/background frames".into()),
                    Some(a.end_us()),
                    Some(track.id.clone()),
                    Some(a.id.clone()),
                    None,
                    None,
                ));
            } else if b.start_us + 2_000 < a.end_us() {
                out.push(finding(
                    Some(format!("timeline_overlap:{}:{}:{}", track.id, a.id, b.id)),
                    "timeline",
                    Severity::Major,
                    "objective",
                    format!(
                        "Video clips '{}' and '{}' overlap by {:.2}s on the same track",
                        a.name, b.name, (a.end_us() - b.start_us) as f64 / US_PER_SEC as f64
                    ),
                    vec![format!("a_end_us={} b_start_us={}", a.end_us(), b.start_us)],
                    Some("Trim or move overlapping clips so the intended visible clip is unambiguous".into()),
                    Vec::new(),
                    Some("Correct composition and sequencing".into()),
                    Some(b.start_us),
                    Some(track.id.clone()),
                    Some(b.id.clone()),
                    None,
                    None,
                ));
            }
        }
    }
    // Audio cuts / missing fades at internal boundaries
    for track in &project.timeline.tracks {
        if track.locked || track.muted {
            continue;
        }
        for clip in &track.clips {
            if !clip.enabled || !matches!(track.kind, TrackKind::Audio | TrackKind::Video) {
                continue;
            }
            let has_audio = clip
                .asset_id
                .as_ref()
                .and_then(|aid| asset_map.get(aid.as_str()))
                .is_some_and(|a| a.audio_codec.is_some());
            if !has_audio || clip.audio.muted || clip.audio.volume <= 0.0 {
                continue;
            }
            let starts_mid = clip.start_us > 50_000;
            let ends_mid = clip.end_us() < project.timeline.duration_us.saturating_sub(50_000);
            let abrupt_in = starts_mid && clip.audio.fade_in_us < 20_000;
            let abrupt_out = ends_mid && clip.audio.fade_out_us < 20_000;
            if abrupt_in || abrupt_out {
                let dur = clip.duration_us.max(300_000);
                let fade_in = if abrupt_in { clip.audio.fade_in_us.max((dur / 4).min(250_000)) } else { clip.audio.fade_in_us };
                let fade_out = if abrupt_out { clip.audio.fade_out_us.max((dur / 4).min(350_000)) } else { clip.audio.fade_out_us };
                out.push(finding(
                    Some(format!("audio_fades:{}", clip.id)),
                    "audio",
                    Severity::Minor,
                    "objective",
                    format!("Audible clip '{}' is cut mid-timeline without a short fade", clip.name),
                    vec![format!(
                        "starts_mid={starts_mid} ends_mid={ends_mid} fade_in_us={} fade_out_us={}",
                        clip.audio.fade_in_us, clip.audio.fade_out_us
                    )],
                    Some("Add short audio fades at abrupt cut boundaries".into()),
                    vec![json!({ "type": "set_fade", "clip_id": clip.id, "fade_in_us": fade_in, "fade_out_us": fade_out })],
                    Some("Remove audible clicks / abrupt volume jumps".into()),
                    Some(if abrupt_in { clip.start_us } else { clip.end_us().saturating_sub(fade_out) }),
                    Some(track.id.clone()),
                    Some(clip.id.clone()),
                    None,
                    None,
                ));
            }
        }
    }
    out
}

pub fn inspect_timeline_only(project: &NleProject, assets: &[NleMediaAsset]) -> Vec<Finding> {
    let mut out = Vec::new();
    out.extend(timeline_structural_findings(project, assets));
    out.extend(text_safe_area_findings(project));
    out.extend(subtitle_findings(project));
    out.extend(mask_effect_color_findings(project));
    let (_, kf_findings) = keyframe_motion_metrics(project);
    out.extend(kf_findings);
    let (_, speed_findings) = speed_curve_findings(project);
    out.extend(speed_findings);
    out.sort_by_key(|f| (f.severity.rank(), f.timestamp_us.unwrap_or(0)));
    out
}

// ---------------------------------------------------------------------------
// Rendered pixel / visual analysis
// ---------------------------------------------------------------------------

pub fn pixel_stats(rgb: &[u8]) -> (f64, f64, f64, f64, f64) {
    let pixels = (rgb.len() / 3).max(1);
    let mut sum_luma = 0.0;
    let mut sum_luma2 = 0.0;
    let mut sum_sat = 0.0;
    let mut highlights = 0usize;
    let mut shadows = 0usize;
    for px in rgb.chunks_exact(3) {
        let r = px[0] as f64 / 255.0;
        let g = px[1] as f64 / 255.0;
        let b = px[2] as f64 / 255.0;
        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        sum_luma += luma;
        sum_luma2 += luma * luma;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        if max > 1e-6 {
            sum_sat += (max - min) / max;
        }
        if luma > 0.96 {
            highlights += 1;
        }
        if luma < 0.03 {
            shadows += 1;
        }
    }
    let n = pixels as f64;
    let mean = sum_luma / n;
    let variance = (sum_luma2 / n - mean * mean).max(0.0);
    let std = variance.sqrt();
    let sat = sum_sat / n;
    (
        mean,
        std,
        sat,
        highlights as f64 / n,
        shadows as f64 / n,
    )
}

fn decode_contact_frames(
    db: &NleDatabase,
    project: &NleProject,
    assets: &[NleMediaAsset],
    times: &[i64],
    budget: &ReviewBudget,
    cancel: Option<&AtomicBool>,
    observations: &mut Vec<Observation>,
) -> AppResult<VisualAnalysis> {
    let _preview = observe::ensure_preview(db, project, assets, budget, cancel)?;
    let sheet = observe::capture_contact_sheet(db, project, assets, Some(times.to_vec()), budget, cancel)?;
    observations.push(sheet.sheet.clone());
    for f in &sheet.frames {
        if !observations.iter().any(|o| o.id == f.id) {
            observations.push(f.clone());
        }
    }
    let mut frames = Vec::new();
    for f in &sheet.frames {
        let w = f.frame_width;
        let h = f.frame_height;
        let rgb = observe::decode_image_rgb(Path::new(&f.artifact_path), w, h)?;
        let (mean, std, sat, hi, sh) = pixel_stats(&rgb);
        let black = mean < 0.025 || (mean < 0.05 && std < 0.012);
        frames.push(FrameStat {
            timestamp_us: f.timestamp_us,
            observation_id: f.id.clone(),
            mean_luma: mean,
            luma_std: std,
            mean_saturation: sat,
            highlight_clip_ratio: hi,
            shadow_clip_ratio: sh,
            black,
        });
    }
    let n = frames.len().max(1) as f64;
    let mean_luma = frames.iter().map(|f| f.mean_luma).sum::<f64>() / n;
    let mean_contrast = frames.iter().map(|f| f.luma_std).sum::<f64>() / n;
    let mean_saturation = frames.iter().map(|f| f.mean_saturation).sum::<f64>() / n;
    let highlight = frames.iter().map(|f| f.highlight_clip_ratio).sum::<f64>() / n;
    let shadow = frames.iter().map(|f| f.shadow_clip_ratio).sum::<f64>() / n;
    let black_count = frames.iter().filter(|f| f.black).count();
    let (min_luma, max_luma) = frames.iter().fold((1.0_f64, 0.0_f64), |(lo, hi), f| (lo.min(f.mean_luma), hi.max(f.mean_luma)));
    let (min_sat, max_sat) = frames.iter().fold((1.0_f64, 0.0_f64), |(lo, hi), f| (lo.min(f.mean_saturation), hi.max(f.mean_saturation)));

    let mut findings = Vec::new();
    // Group consecutive black frames into ranges
    let mut run_start: Option<usize> = None;
    for i in 0..=frames.len() {
        let is_black = i < frames.len() && frames[i].black;
        match (run_start, is_black) {
            (None, true) => run_start = Some(i),
            (Some(start), false) => {
                let start_us = frames[start].timestamp_us;
                let obs_ids: Vec<String> = frames[start..i].iter().map(|f| f.observation_id.clone()).collect();
                let mut f = finding(
                    Some(format!("rendered_black_frame:{}", start_us / 100_000)),
                    "color",
                    Severity::Major,
                    "objective",
                    format!("Rendered black frame(s) detected around {:.2}s", start_us as f64 / US_PER_SEC as f64),
                    vec![format!(
                        "mean_luma={:.4} luma_std={:.4} sampled_frames={}",
                        frames[start].mean_luma,
                        frames[start].luma_std,
                        i - start
                    )],
                    Some("Check for unintended timeline gaps, opaque black overlays, or missing media at this time".into()),
                    Vec::new(),
                    Some("Remove unintended black frames from the rendered output".into()),
                    Some(start_us),
                    None,
                    None,
                    None,
                    None,
                );
                f.observation_ids = obs_ids;
                findings.push(f);
                run_start = None;
            }
            _ => {}
        }
    }
    if mean_saturation > 0.72 {
        let worst_clip = project
            .timeline
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .filter(|c| c.enabled && matches!(c.kind, ClipKind::Video | ClipKind::Image))
            .max_by(|a, b| a.color.saturation.total_cmp(&b.color.saturation));
        let mut ops = Vec::new();
        let mut suggested = Some("Review saturation grading and reduce overly saturated clips".into());
        if let Some(clip) = worst_clip {
            if clip.color.saturation > 1.25 {
                ops.push(json!({ "type": "set_color_grading", "clip_id": clip.id, "saturation": 1.05 }));
                suggested = Some(format!("Reduce saturation on clip '{}' to 1.05", clip.name));
            }
        }
        findings.push(finding(
            Some("rendered_saturation".into()),
            "color",
            Severity::Minor,
            "objective",
            format!("Rendered frames are heavily saturated (mean HSV saturation {mean_saturation:.2})"),
            vec![format!("mean_saturation={mean_saturation:.3} threshold=0.72 frames={}", frames.len())],
            suggested,
            ops,
            Some("Reduce visual over-saturation while keeping intended color direction".into()),
            Some(frames.iter().max_by(|a, b| a.mean_saturation.total_cmp(&b.mean_saturation)).map(|f| f.timestamp_us).unwrap_or(0)),
            None,
            worst_clip.map(|c| c.id.clone()),
            None,
            None,
        ));
    }
    if highlight > 0.1 {
        let worst_clip = project
            .timeline
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .filter(|c| c.enabled && matches!(c.kind, ClipKind::Video | ClipKind::Image))
            .max_by(|a, b| a.color.exposure.total_cmp(&b.color.exposure));
        let mut ops = Vec::new();
        if let Some(clip) = worst_clip {
            if clip.color.exposure > 0.5 {
                ops.push(json!({ "type": "set_color_grading", "clip_id": clip.id, "exposure": (clip.color.exposure * 0.5 * 100.0).round() / 100.0 }));
            }
        }
        findings.push(finding(
            Some("rendered_highlight_clipping".into()),
            "color",
            Severity::Minor,
            "objective",
            format!("Highlight clipping in {:.1}% of sampled pixels", highlight * 100.0),
            vec![format!("highlight_clip_ratio={highlight:.4} threshold=0.10")],
            Some("Reduce exposure/highlights on the brightest grading".into()),
            ops,
            Some("Recover highlight detail".into()),
            None,
            None,
            worst_clip.map(|c| c.id.clone()),
            None,
            None,
        ));
    }
    if shadow > 0.3 && mean_luma < 0.25 {
        findings.push(finding(
            Some("rendered_shadow_clipping".into()),
            "color",
            Severity::Minor,
            "objective",
            format!("Crushed shadows in {:.1}% of sampled pixels", shadow * 100.0),
            vec![format!("shadow_clip_ratio={shadow:.4} mean_luma={mean_luma:.3}")],
            Some("Lift shadows or reduce contrast for visibility".into()),
            Vec::new(),
            Some("Preserve shadow detail".into()),
            None,
            None,
            None,
            None,
            None,
        ));
    }
    if max_luma - min_luma > 0.35 || max_sat - min_sat > 0.45 {
        findings.push(finding(
            Some("color_scene_consistency".into()),
            "color",
            Severity::Suggestion,
            "objective",
            format!(
                "Scene-to-scene rendered frames vary in luma by {:.2} and saturation by {:.2}",
                max_luma - min_luma,
                max_sat - min_sat
            ),
            vec![format!(
                "luma_range={:.3} saturation_range={:.3} luma_span={:.3}..{:.3} sat_span={:.3}..{:.3}",
                max_luma - min_luma,
                max_sat - min_sat,
                min_luma,
                max_luma,
                min_sat,
                max_sat
            )],
            Some("Compare scene grading or lighting and harmonize only if consistency was intended".into()),
            Vec::new(),
            Some("More consistent look across scenes (subjective depending on creative intent)".into()),
            None,
            None,
            None,
            None,
            None,
        ));
    }
    if mean_contrast < 0.07 && !frames.is_empty() {
        findings.push(finding(
            Some("visual_low_contrast".into()),
            "color",
            Severity::Suggestion,
            "objective",
            format!("Rendered frames are low contrast (mean luma std {mean_contrast:.3})"),
            vec![format!("mean_contrast={mean_contrast:.4}")],
            Some("Consider adjusting lighting/contrast if readability suffers".into()),
            Vec::new(),
            Some("Clearer visual separation (subjective)".into()),
            None,
            None,
            None,
            None,
            None,
        ));
    }
    Ok(VisualAnalysis {
        project_id: project.id.clone(),
        timeline_revision: project.revision,
        frames_sampled: frames.len() as u32,
        mean_luma,
        mean_contrast,
        mean_saturation,
        highlight_clip_ratio: highlight,
        shadow_clip_ratio: shadow,
        black_frame_ratio: black_count as f64 / n,
        luma_range: max_luma - min_luma,
        saturation_range: max_sat - min_sat,
        frames,
        findings,
        contact_sheet_observation_id: Some(sheet.sheet.id.clone()),
        observation_ids: sheet.frames.iter().map(|f| f.id.clone()).collect(),
    })
}

pub fn analyze_color(
    db: &NleDatabase,
    project: &NleProject,
    assets: &[NleMediaAsset],
    budget: &ReviewBudget,
    cancel: Option<&AtomicBool>,
) -> AppResult<VisualAnalysis> {
    let times = observe::scene_sample_times(project, budget.max_sampled_frames.min(12));
    let mut observations = Vec::new();
    let analysis = decode_contact_frames(db, project, assets, &times, budget, cancel, &mut observations)?;
    Ok(analysis)
}

pub fn inspect_safe_areas(
    db: &NleDatabase,
    project: &NleProject,
    _assets: &[NleMediaAsset],
    _budget: &ReviewBudget,
    _cancel: Option<&AtomicBool>,
) -> AppResult<Vec<Finding>> {
    let _ = project_or_not_found(db, &project.id);
    let mut findings = text_safe_area_findings(project);
    findings.extend(subtitle_findings(project));
    Ok(findings)
}

pub fn detect_black_frames(
    db: &NleDatabase,
    project: &NleProject,
    assets: &[NleMediaAsset],
    budget: &ReviewBudget,
    cancel: Option<&AtomicBool>,
) -> AppResult<Value> {
    let times = observe::scene_sample_times(project, budget.max_sampled_frames.min(12));
    let mut observations = Vec::new();
    let v = decode_contact_frames(db, project, assets, &times, budget, cancel, &mut observations)?;
    let findings: Vec<&Finding> = v.findings.iter().filter(|f| f.key.as_deref().is_some_and(|k| k.starts_with("rendered_black_frame"))).collect();
    Ok(json!({
        "projectId": project.id,
        "timelineRevision": project.revision,
        "framesSampled": v.frames_sampled,
        "blackFrameRatio": v.black_frame_ratio,
        "findings": findings,
        "frames": v.frames,
        "observationIds": v.observation_ids,
    }))
}

// ---------------------------------------------------------------------------
// Audio analysis (decoded from the real mixed timeline WAV)
// ---------------------------------------------------------------------------

fn audible_clips<'a>(project: &'a NleProject, assets: &'a [NleMediaAsset]) -> Vec<(&'a crate::video_editor::types::NleTrack, &'a NleClip)> {
    let map: BTreeMap<&str, &NleMediaAsset> = assets.iter().map(|a| (a.id.as_str(), a)).collect();
    let any_solo = project.timeline.tracks.iter().any(|t| t.solo && matches!(t.kind, TrackKind::Audio | TrackKind::Video));
    let mut out = Vec::new();
    for track in &project.timeline.tracks {
        if track.muted || (any_solo && !track.solo) || !matches!(track.kind, TrackKind::Audio | TrackKind::Video) {
            continue;
        }
        for clip in &track.clips {
            if !clip.enabled || clip.audio.muted || clip.audio.volume <= 0.0 {
                continue;
            }
            if let Some(aid) = &clip.asset_id {
                if let Some(a) = map.get(aid.as_str()) {
                    if a.audio_codec.is_some() && Path::new(&a.source_path).is_file() {
                        out.push((track, clip));
                    }
                }
            }
        }
    }
    out.sort_by_key(|(_, c)| c.start_us);
    out
}

pub fn decode_audio_samples(wav_path: &Path) -> AppResult<(Vec<f32>, u32)> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("FFmpeg is required for audio analysis".into()))?;
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(wav_path)
        .args(["-map", "0:a:0", "-ac", "2", "-ar", "48000", "-f", "f32le", "pipe:1"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()?;
    if !output.status.success() {
        return Err(AppError::Process("FFmpeg failed to decode mixed timeline audio".into()));
    }
    // Cap analysis to 300 seconds to bound memory
    let max_bytes = 48_000usize * 2 * 4 * 300;
    let slice = &output.stdout[..output.stdout.len().min(max_bytes)];
    let samples: Vec<f32> = slice
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .filter(|s| s.is_finite())
        .collect();
    Ok((samples, 48_000))
}

pub fn compute_audio_stats(samples: &[f32], sample_rate: u32) -> AudioStats {
    let frames = samples.len() / 2;
    if frames == 0 {
        return AudioStats {
            rendered: false,
            status: "empty_audio".into(),
            sample_rate,
            channels: 2,
            ..AudioStats::default()
        };
    }
    let mut peak = 0.0_f64;
    let mut peak_idx = 0usize;
    let mut clipped = 0u64;
    let mut sum_sq = 0.0_f64;
    let mut left_sq = 0.0_f64;
    let mut right_sq = 0.0_f64;
    for i in 0..frames {
        let l = samples[i * 2] as f64;
        let r = samples[i * 2 + 1] as f64;
        for v in [l, r] {
            let a = v.abs();
            if a > peak {
                peak = a;
                peak_idx = i;
            }
            if a >= 0.999 {
                clipped += 1;
            }
            sum_sq += v * v;
        }
        left_sq += l * l;
        right_sq += r * r;
    }
    let total_samples = (frames * 2) as f64;
    let rms = (sum_sq / total_samples).sqrt();
    let left_rms = (left_sq / frames as f64).sqrt();
    let right_rms = (right_sq / frames as f64).sqrt();
    let balance_db = 20.0 * ((left_rms + 1e-6) / (right_rms + 1e-6)).log10();
    let window_frames = (sample_rate as usize / 20).max(1); // 50ms stereo frames
    let mut window_rms = Vec::new();
    let mut silence_windows = 0usize;
    for chunk in (0..frames).step_by(window_frames) {
        let end = (chunk + window_frames).min(frames);
        let mut sq = 0.0_f64;
        for i in chunk..end {
            let l = samples[i * 2] as f64;
            let r = samples[i * 2 + 1] as f64;
            sq += l * l + r * r;
        }
        let r = (sq / ((end - chunk).max(1) * 2) as f64).sqrt();
        if r < 0.002 {
            silence_windows += 1;
        }
        window_rms.push(r);
    }
    let mut max_jump = 0.0_f64;
    let mut max_jump_idx = 0usize;
    for pair in window_rms.windows(2).enumerate() {
        let d = (pair.1[1] - pair.1[0]).abs();
        if d > max_jump {
            max_jump = d;
            max_jump_idx = pair.0 + 1;
        }
    }
    let leading_rms = window_rms.first().copied().unwrap_or(0.0);
    let trailing_rms = window_rms.last().copied().unwrap_or(0.0);
    let silence_ratio = silence_windows as f64 / window_rms.len().max(1) as f64;
    AudioStats {
        rendered: true,
        status: "rendered".into(),
        sample_rate,
        channels: 2,
        duration_us: (frames as i64 * US_PER_SEC) / sample_rate as i64,
        peak,
        peak_db: 20.0 * peak.max(1e-9).log10(),
        peak_at_us: (peak_idx as i64 * US_PER_SEC) / sample_rate as i64,
        rms,
        clipped_sample_ratio: clipped as f64 / total_samples,
        clipped_samples: clipped,
        silence_ratio,
        left_rms,
        right_rms,
        balance_db,
        max_rms_jump: max_jump,
        max_rms_jump_at_us: (max_jump_idx as i64 * window_frames as i64 * US_PER_SEC) / sample_rate as i64,
        leading_rms,
        trailing_rms,
        integrated_lufs: None,
        loudness_range: None,
        true_peak_db: None,
        findings: Vec::new(),
        observation_id: None,
    }
}

fn audio_findings(project: &NleProject, assets: &[NleMediaAsset], stats: &AudioStats) -> Vec<Finding> {
    let mut out = Vec::new();
    let audible = audible_clips(project, assets);
    let clip_count = audible.len();
    if stats.peak >= 0.999 || stats.clipped_sample_ratio > 0.0005 {
        let severity = if stats.clipped_sample_ratio > 0.01 { Severity::Critical } else { Severity::Major };
        let factor = (0.88 / stats.peak.max(0.001)).min(0.95).max(0.05);
        let mut ops = Vec::new();
        let mut details = Vec::new();
        for (track, clip) in &audible {
            let new_vol = ((clip.audio.volume * factor).clamp(0.0, 4.0) * 1000.0).round() / 1000.0;
            if !track.locked {
                ops.push(json!({ "type": "set_volume", "clip_id": clip.id, "volume": new_vol }));
                details.push(format!("clip={} {}->{}", clip.id, clip.audio.volume, new_vol));
            }
        }
        let mut f = finding(
            Some("audio_clipping".into()),
            "audio",
            Severity::Major,
            "objective",
            format!(
                "Mixed timeline audio clips (peak {:.2} linear / {:.1} dBFS, {} clipped samples)",
                stats.peak, stats.peak_db, stats.clipped_samples
            ),
            vec![
                format!("peak={:.4} peak_db={:.2} clipped_sample_ratio={:.6} clipped_samples={}", stats.peak, stats.peak_db, stats.clipped_sample_ratio, stats.clipped_samples),
                format!("method=decoded_mixed_timeline_wav_pcm; audible_clips={clip_count}; adjustments={}", details.join("; ")),
            ],
            Some("Reduce audible clip gain to leave headroom below 0 dBFS".into()),
            ops,
            Some("Eliminate distortion/clipping from the rendered audio".into()),
            Some(stats.peak_at_us),
            None,
            audible.first().map(|(_, c)| c.id.clone()),
            None,
            None,
        );
        f.severity = severity;
        out.push(f);
    }
    if let Some(lufs) = stats.integrated_lufs {
        if lufs > -11.0 || stats.true_peak_db.is_some_and(|tp| tp > -0.5) {
            out.push(finding(
                Some("audio_loudness".into()),
                "audio",
                Severity::Major,
                "objective",
                format!("Integrated loudness {:.1} LUFS is too loud for a balanced mix", lufs),
                vec![format!(
                    "integrated_lufs={:.2} true_peak_db={:?} loudness_range={:?}",
                    lufs, stats.true_peak_db, stats.loudness_range
                )],
                Some("Normalize the mix toward -14 LUFS with true-peak limiting".into()),
                vec![json!({ "type": "normalize_audio", "target_lufs": -14.0 })],
                Some("Balanced loudness across platforms".into()),
                Some(0),
                None,
                None,
                None,
                None,
            ));
        } else if lufs < -34.0 {
            out.push(finding(
                Some("audio_low_level".into()),
                "audio",
                Severity::Minor,
                "objective",
                format!("Integrated loudness {:.1} LUFS is very quiet", lufs),
                vec![format!("integrated_lufs={lufs:.2} true_peak_db={:?}", stats.true_peak_db)],
                Some("Normalize the mix toward -16 LUFS if speech/music is too quiet".into()),
                vec![json!({ "type": "normalize_audio", "target_lufs": -16.0 })],
                Some("Audible program material without clipping".into()),
                Some(0),
                None,
                None,
                None,
                None,
            ));
        }
    }
    let first_lacks_fade = audible.first().is_some_and(|(_, c)| c.audio.fade_in_us < 20_000);
    let last_lacks_fade = audible.last().is_some_and(|(_, c)| c.audio.fade_out_us < 20_000);
    let any_lacks_fades = audible
        .iter()
        .any(|(_, c)| c.audio.fade_in_us < 20_000 || c.audio.fade_out_us < 20_000);
    let abrupt_edge = (first_lacks_fade && stats.leading_rms > 0.08)
        || (last_lacks_fade && stats.trailing_rms > 0.08)
        || (stats.max_rms_jump > 0.20 && any_lacks_fades);
    if abrupt_edge && !audible.is_empty() {
        let mut ops = Vec::new();
        let mut details = Vec::new();
        let mut by_clip: BTreeMap<String, (i64, i64, i64)> = BTreeMap::new();
        if first_lacks_fade {
            let (track, clip) = audible.first().unwrap();
            if !track.locked {
                let dur = clip.duration_us.max(200_000);
                let fade_in = clip.audio.fade_in_us.max((dur / 4).min(250_000));
                let entry = by_clip.entry(clip.id.clone()).or_insert((clip.audio.fade_in_us, clip.audio.fade_out_us, dur));
                entry.0 = fade_in;
                details.push(format!("fade_in clip={} -> {}us", clip.id, fade_in));
            }
        }
        if last_lacks_fade {
            let (track, clip) = audible.last().unwrap();
            if !track.locked {
                let dur = clip.duration_us.max(200_000);
                let fade_out = clip.audio.fade_out_us.max((dur / 4).min(350_000));
                let entry = by_clip.entry(clip.id.clone()).or_insert((clip.audio.fade_in_us, clip.audio.fade_out_us, dur));
                entry.1 = fade_out;
                details.push(format!("fade_out clip={} -> {}us", clip.id, fade_out));
            }
        }
        for (clip_id, (fi, fo, _dur)) in by_clip {
            ops.push(json!({ "type": "set_fade", "clip_id": clip_id, "fade_in_us": fi, "fade_out_us": fo }));
        }
        out.push(finding(
            Some("audio_envelope".into()),
            "audio",
            Severity::Minor,
            "objective",
            format!(
                "Audio envelope has abrupt edges or sudden level change (max 50ms RMS jump {:.3})",
                stats.max_rms_jump
            ),
            vec![
                format!(
                    "leading_rms={:.4} trailing_rms={:.4} max_rms_jump={:.4} at {}us",
                    stats.leading_rms, stats.trailing_rms, stats.max_rms_jump, stats.max_rms_jump_at_us
                ),
                format!("method=50ms_rms_envelope_of_mixed_timeline_wav; {}", details.join("; ")),
            ],
            Some("Add short fade-in/fade-out envelopes at abrupt boundaries".into()),
            ops,
            Some("Remove clicks and abrupt volume changes".into()),
            Some(stats.max_rms_jump_at_us.max(0)),
            None,
            audible.last().map(|(_, c)| c.id.clone()),
            None,
            None,
        ));
    }
    if stats.silence_ratio > 0.75 && stats.duration_us > 2 * US_PER_SEC {
        out.push(finding(
            Some("audio_mostly_silent".into()),
            "audio",
            Severity::Minor,
            "objective",
            format!("Audio is silent for {:.0}% of the timeline", stats.silence_ratio * 100.0),
            vec![format!("silence_ratio={:.3} threshold=0.75", stats.silence_ratio)],
            Some("Check mute flags, clip placement, or intended silent passages".into()),
            Vec::new(),
            None,
            None,
            None,
            None,
            None,
            None,
        ));
    }
    if stats.left_rms > 0.01 && stats.right_rms > 0.01 && stats.balance_db.abs() > 6.0 {
        let pan = ((stats.right_rms - stats.left_rms) / (stats.right_rms + stats.left_rms)).clamp(-1.0, 1.0);
        let pan = (pan * 1000.0).round() / 1000.0;
        let mut ops = Vec::new();
        for (track, clip) in &audible {
            if !track.locked {
                ops.push(json!({ "type": "set_pan", "clip_id": clip.id, "pan": pan }));
            }
        }
        out.push(finding(
            Some("audio_channel_imbalance".into()),
            "audio",
            Severity::Minor,
            "objective",
            format!("Stereo channels are imbalanced by {:+.1} dB", stats.balance_db),
            vec![format!("left_rms={:.4} right_rms={:.4} balance_db={:+.2}", stats.left_rms, stats.right_rms, stats.balance_db)],
            Some(format!("Adjust clip pan toward {pan:+.2} to center the mix")),
            ops,
            Some("Balanced stereo image".into()),
            Some(0),
            None,
            audible.first().map(|(_, c)| c.id.clone()),
            None,
            None,
        ));
    }
    out
}

pub fn analyze_audio(
    db: &NleDatabase,
    project: &NleProject,
    assets: &[NleMediaAsset],
    budget: &ReviewBudget,
    cancel: Option<&AtomicBool>,
) -> AppResult<AudioStats> {
    let preview = match observe::ensure_preview(db, project, assets, budget, cancel) {
        Ok(p) => p,
        Err(e) => {
            return Ok(AudioStats {
                rendered: false,
                status: format!("preview_unavailable: {e}"),
                ..AudioStats::default()
            })
        }
    };
    let Some(wav) = preview.audio_path.as_ref() else {
        return Ok(AudioStats {
            rendered: false,
            status: preview.audio_status.clone(),
            ..AudioStats::default()
        });
    };
    check_cancel(cancel)?;
    let (samples, rate) = decode_audio_samples(wav)?;
    let mut stats = compute_audio_stats(&samples, rate);
    if let Ok(loud) = measure_loudness(wav) {
        stats.integrated_lufs = Some(loud.integrated_lufs);
        stats.loudness_range = Some(loud.loudness_range);
        stats.true_peak_db = Some(loud.true_peak_db);
    }
    stats.findings = audio_findings(project, assets, &stats);
    let obs = observe::artifact_observation(project, wav, &preview, "audio_preview", 0, Some(project.timeline.duration_us), "nle_timeline_audio_render_ffmpeg", "rendered", vec![], 0, json!({ "sampleRate": rate, "channels": 2, "source": "mixed_timeline_wav" }))?;
    stats.observation_id = Some(obs.id);
    Ok(stats)
}

pub fn detect_clipping(
    db: &NleDatabase,
    project: &NleProject,
    assets: &[NleMediaAsset],
    budget: &ReviewBudget,
    cancel: Option<&AtomicBool>,
) -> AppResult<Value> {
    let audio = analyze_audio(db, project, assets, budget, cancel)?;
    let visual = analyze_color(db, project, assets, budget, cancel)?;
    Ok(json!({
        "projectId": project.id,
        "timelineRevision": project.revision,
        "audio": {
            "rendered": audio.rendered,
            "status": audio.status,
            "peak": audio.peak,
            "peakDb": audio.peak_db,
            "clippedSampleRatio": audio.clipped_sample_ratio,
            "clippingDetected": audio.peak >= 0.999 || audio.clipped_sample_ratio > 0.0005,
        },
        "visual": {
            "framesSampled": visual.frames_sampled,
            "highlightClipRatio": visual.highlight_clip_ratio,
            "shadowClipRatio": visual.shadow_clip_ratio,
        },
        "findings": audio.findings.iter().chain(visual.findings.iter())
            .filter(|f| matches!(f.key.as_deref(), Some("audio_clipping") | Some("rendered_highlight_clipping") | Some("rendered_shadow_clipping")))
            .collect::<Vec<_>>(),
    }))
}

// ---------------------------------------------------------------------------
// Motion analysis (consecutive real rendered frames + keyframe/speed checks)
// ---------------------------------------------------------------------------

pub fn analyze_motion(
    db: &NleDatabase,
    project: &NleProject,
    assets: &[NleMediaAsset],
    start_us: i64,
    end_us: i64,
    budget: &ReviewBudget,
    cancel: Option<&AtomicBool>,
) -> AppResult<MotionAnalysis> {
    check_cancel(cancel)?;
    let preview = observe::ensure_preview(db, project, assets, budget, cancel)?;
    let start = start_us.clamp(0, project.timeline.duration_us);
    let end = end_us.clamp(start, project.timeline.duration_us);
    let dur = (end - start).max(0);
    let (keyframe_max, kf_findings) = keyframe_motion_metrics(project);
    let (speed_max, speed_findings) = speed_curve_findings(project);
    let mut findings = Vec::new();
    findings.extend(kf_findings);
    findings.extend(speed_findings);
    let mut discontinuities = Vec::new();
    let mut freezes = Vec::new();
    let mut frames_analyzed = 0u32;
    let mut mean_diff = 0.0;
    let mut max_diff = 0.0;
    let mut median_diff = 0.0;
    let fps = 6.0_f64.min(preview.fps.as_f64().max(1.0));
    if dur >= 100_000 {
        let max_frames = (budget.max_sampled_frames.max(12) as usize).clamp(8, 48);
        let (_sw, _sh, frames) = observe::decode_preview_rgb_frames(&preview.video_path, start, dur, fps, 160, max_frames)?;
        frames_analyzed = frames.len() as u32;
        let mut diffs = Vec::new();
        for pair in frames.windows(2) {
            let mut sum = 0u64;
            let mut max_ch = 0u8;
            let len = pair[0].len().min(pair[1].len());
            for i in 0..len {
                let d = pair[0][i].abs_diff(pair[1][i]);
                sum += d as u64;
                if d > max_ch {
                    max_ch = d;
                }
            }
            let mae = sum as f64 / (len.max(1) as f64 * 255.0);
            diffs.push((mae, max_ch));
        }
        if !diffs.is_empty() {
            mean_diff = diffs.iter().map(|d| d.0).sum::<f64>() / diffs.len() as f64;
            max_diff = diffs.iter().map(|d| d.0).fold(0.0_f64, f64::max);
            let mut sorted: Vec<f64> = diffs.iter().map(|d| d.0).collect();
            sorted.sort_by(|a, b| a.total_cmp(b));
            median_diff = sorted[sorted.len() / 2];
            let clip_boundaries: Vec<(i64, i64)> = project
                .timeline
                .tracks
                .iter()
                .flat_map(|t| t.clips.iter())
                .map(|c| (c.start_us, c.end_us()))
                .collect();
            let threshold = (median_diff * 4.0).max(0.12);
            for (i, (mae, _)) in diffs.iter().enumerate() {
                let t = start + (((i + 1) as f64 / fps) * US_PER_SEC as f64) as i64;
                if *mae > threshold && *mae > 0.06 {
                    let at_boundary = clip_boundaries
                        .iter()
                        .any(|(s, e)| (t - s).abs() < 120_000 || (t - e).abs() < 120_000);
                    discontinuities.push(MotionDiscontinuity {
                        time_us: t,
                        frame_diff: *mae,
                        at_clip_boundary: at_boundary,
                    });
                    if !at_boundary {
                        findings.push(finding(
                            Some(format!("motion_jump:{}", t / 100_000)),
                            "motion",
                            Severity::Minor,
                            "objective",
                            format!("Abrupt visual change detected at {:.2}s (frame diff {:.3})", t as f64 / US_PER_SEC as f64, mae),
                            vec![format!(
                                "consecutive_frame_mae={:.4} median_mae={:.4} threshold={:.3} fps={:.1} method=rendered_consecutive_frames",
                                mae, median_diff, threshold, fps
                            )],
                            Some("Review the clip/effect/keyframe at this timestamp; verify whether the jump is intentional".into()),
                            Vec::new(),
                            Some("Smoother motion continuity if the jump is unintended".into()),
                            Some(t),
                            None,
                            None,
                            None,
                            None,
                        ));
                    }
                }
            }
            // Freeze runs: consecutive near-zero diffs
            let mut run_start_idx: Option<usize> = None;
            for i in 0..=diffs.len() {
                let frozen = i < diffs.len() && diffs[i].0 < 0.0015;
                match (run_start_idx, frozen) {
                    (None, true) => run_start_idx = Some(i),
                    (Some(s), false) => {
                        let run_len = i - s;
                        let run_dur = (run_len as f64 / fps * US_PER_SEC as f64) as i64;
                        if run_dur >= 1_200_000 && dur > 0 {
                            let f_start = start + (s as f64 / fps * US_PER_SEC as f64) as i64;
                            let f_end = f_start + run_dur;
                            freezes.push(FreezeRange { start_us: f_start, end_us: f_end, duration_us: run_dur });
                            findings.push(finding(
                                Some(format!("motion_freeze:{}", f_start / 100_000)),
                                "motion",
                                Severity::Suggestion,
                                "objective",
                                format!("Rendered frames are near-static for {:.2}s at {:.2}s", run_dur as f64 / US_PER_SEC as f64, f_start as f64 / US_PER_SEC as f64),
                                vec![format!("consecutive_frame_mae<0.0015 for {} frames at {:.1}fps", run_len, fps)],
                                Some("Confirm whether a long still/freeze is intentional; add motion if not".into()),
                                Vec::new(),
                                Some("Improved pacing (subjective depending on intent)".into()),
                                Some(f_start),
                                None,
                                None,
                                None,
                                None,
                            ));
                        }
                        run_start_idx = None;
                    }
                    _ => {}
                }
            }
        }
    }
    findings.sort_by_key(|f| (f.severity.rank(), f.timestamp_us.unwrap_or(0)));
    let preview_obs = observe::preview_observation(project, &preview, budget.max_preview_max_edge)?;
    Ok(MotionAnalysis {
        project_id: project.id.clone(),
        timeline_revision: project.revision,
        start_us: start,
        end_us: end,
        fps,
        frames_analyzed,
        mean_frame_diff: mean_diff,
        max_frame_diff: max_diff,
        median_frame_diff: median_diff,
        discontinuities,
        freezes,
        keyframe_max_step_per_frame: keyframe_max,
        speed_max_ratio: speed_max,
        findings,
        observation_ids: vec![preview_obs.id],
    })
}

pub fn compare_frames(
    before: &Observation,
    after: &Observation,
    before_path: Option<&str>,
    after_path: Option<&str>,
) -> AppResult<observe::FrameComparison> {
    let b_path = before_path.unwrap_or(&before.artifact_path);
    let a_path = after_path.unwrap_or(&after.artifact_path);
    let w = before.frame_width.max(after.frame_width);
    let h = before.frame_height.max(after.frame_height);
    if before.frame_width != after.frame_width || before.frame_height != after.frame_height {
        return Err(AppError::Validation("Frame dimensions differ; compare frames of the same resolution".into()));
    }
    let b_rgb = observe::decode_image_rgb(Path::new(b_path), before.frame_width, before.frame_height)?;
    let a_rgb = observe::decode_image_rgb(Path::new(a_path), after.frame_width, after.frame_height)?;
    let len = b_rgb.len().min(a_rgb.len());
    let mut sum = 0u64;
    let mut max_ch = 0u8;
    let mut changed = 0usize;
    for i in 0..len {
        let d = b_rgb[i].abs_diff(a_rgb[i]);
        sum += d as u64;
        if d > max_ch {
            max_ch = d;
        }
        if d > 6 {
            changed += 1;
        }
    }
    Ok(observe::FrameComparison {
        project_id: before.project_id.clone(),
        before_timestamp_us: before.timestamp_us,
        after_timestamp_us: after.timestamp_us,
        before: before.clone(),
        after: after.clone(),
        width: w,
        height: h,
        mean_absolute_pixel_diff: sum as f64 / (len.max(1) as f64),
        max_channel_diff: max_ch,
        changed_pixel_ratio: changed as f64 / (len.max(1) as f64),
    })
}

// ---------------------------------------------------------------------------
// Full technical review
// ---------------------------------------------------------------------------

pub fn run_technical_review(
    db: &NleDatabase,
    project_id: &str,
    budget: &ReviewBudget,
    cancel: Option<&AtomicBool>,
    mode: Option<&str>,
) -> AppResult<QualityReport> {
    let started = Instant::now();
    let project = project_or_not_found(db, project_id)?;
    let assets = db.list_assets(project_id)?;
    let mut usage = ResourceUsage::default();
    let mut observations: Vec<Observation> = Vec::new();
    let mut findings: Vec<Finding> = Vec::new();
    let mut limitations: Vec<String> = vec![
        "Technical analysis measures objective media characteristics (pixels, timing, PCM audio). It does not claim human-level aesthetic taste, narrative quality, or speech intelligibility.".into(),
        "Typography safe-area findings use timeline text layout metrics, not OCR.".into(),
        "Confidence values are null: no calibrated confidence source is available.".into(),
    ];
    if resolve_executable("ffmpeg").is_none() || resolve_executable("ffprobe").is_none() {
        return Err(AppError::Unavailable("FFmpeg and FFprobe are required for rendered technical review".into()));
    }
    if resolve_executable("tesseract").is_none() {
        limitations.push("OCR unavailable (tesseract not installed); no OCR evidence was produced.".into());
    }
    let _ = check_cancel(cancel);

    findings.extend(inspect_timeline_only(&project, &assets));

    let mut measurements = Map::new();
    let mut visual_json = Value::Null;
    let mut audio_json = Value::Null;
    let mut motion_json = Value::Null;
    let mut render_ok = false;
    let mut render_error: Option<String> = None;

    if project.timeline.duration_us > 0
        && project.timeline.tracks.iter().any(|t| t.clips.iter().any(|c| c.enabled))
    {
        match observe::ensure_preview(db, &project, &assets, budget, cancel) {
            Ok(preview) => {
                render_ok = true;
                observe::touch_usage(&mut usage, &preview);
                let preview_obs = observe::preview_observation(&project, &preview, budget.max_preview_max_edge)?;
                observations.push(preview_obs);
                // Visual / color / black frame analysis on scene-aware frames
                let sample_times = observe::scene_sample_times(&project, budget.max_sampled_frames.min(12));
                match decode_contact_frames(db, &project, &assets, &sample_times, budget, cancel, &mut observations) {
                    Ok(visual) => {
                        usage.frames_sampled += visual.frames_sampled;
                        findings.extend(visual.findings.clone());
                        visual_json = json!({
                            "framesSampled": visual.frames_sampled,
                            "meanLuma": visual.mean_luma,
                            "meanContrast": visual.mean_contrast,
                            "meanSaturation": visual.mean_saturation,
                            "highlightClipRatio": visual.highlight_clip_ratio,
                            "shadowClipRatio": visual.shadow_clip_ratio,
                            "blackFrameRatio": visual.black_frame_ratio,
                            "lumaRange": visual.luma_range,
                            "saturationRange": visual.saturation_range,
                            "contactSheetObservationId": visual.contact_sheet_observation_id,
                            "frames": visual.frames,
                        });
                    }
                    Err(e) => {
                        limitations.push(format!("Visual frame analysis failed: {e}"));
                    }
                }
                // Audio analysis
                match analyze_audio(db, &project, &assets, budget, cancel) {
                    Ok(audio) => {
                        if let Some(oid) = &audio.observation_id {
                            if !observations.iter().any(|o| &o.id == oid) {
                                if let Ok(obs) = observe::artifact_observation(
                                    &project,
                                    preview.audio_path.as_deref().unwrap_or(Path::new("")),
                                    &preview,
                                    "audio_preview",
                                    0,
                                    Some(project.timeline.duration_us),
                                    "nle_timeline_audio_render_ffmpeg",
                                    "rendered",
                                    vec![],
                                    0,
                                    json!({ "sampleRate": audio.sample_rate, "channels": 2 }),
                                ) {
                                    observations.push(obs);
                                }
                            }
                        }
                        findings.extend(audio.findings.clone());
                        if !audio.rendered {
                            limitations.push(format!("Audio analysis unavailable: {}", audio.status));
                        } else {
                            limitations.push("Narration intelligibility was not evaluated by a speech model; only PCM loudness/envelope/clipping measurements are reported.".into());
                        }
                        audio_json = json!({
                            "rendered": audio.rendered,
                            "status": audio.status,
                            "durationUs": audio.duration_us,
                            "peak": audio.peak,
                            "peakDb": audio.peak_db,
                            "rms": audio.rms,
                            "integratedLufs": audio.integrated_lufs,
                            "loudnessRange": audio.loudness_range,
                            "truePeakDb": audio.true_peak_db,
                            "clippedSampleRatio": audio.clipped_sample_ratio,
                            "clippedSamples": audio.clipped_samples,
                            "silenceRatio": audio.silence_ratio,
                            "leftRms": audio.left_rms,
                            "rightRms": audio.right_rms,
                            "balanceDb": audio.balance_db,
                            "maxRmsJump": audio.max_rms_jump,
                            "maxRmsJumpAtUs": audio.max_rms_jump_at_us,
                            "leadingRms": audio.leading_rms,
                            "trailingRms": audio.trailing_rms,
                        });
                    }
                    Err(e) => limitations.push(format!("Audio analysis failed: {e}")),
                }
                // Motion analysis
                match analyze_motion(db, &project, &assets, 0, project.timeline.duration_us, budget, cancel) {
                    Ok(motion) => {
                        usage.frames_sampled += motion.frames_analyzed;
                        let existing_keys: BTreeSet<String> =
                            findings.iter().filter_map(|f| f.key.clone()).collect();
                        let extra: Vec<Finding> = motion
                            .findings
                            .iter()
                            .filter(|f| f.key.as_ref().is_none_or(|k| !existing_keys.contains(k)))
                            .cloned()
                            .collect();
                        findings.extend(extra);
                        motion_json = json!({
                            "framesAnalyzed": motion.frames_analyzed,
                            "fps": motion.fps,
                            "meanFrameDiff": motion.mean_frame_diff,
                            "maxFrameDiff": motion.max_frame_diff,
                            "medianFrameDiff": motion.median_frame_diff,
                            "discontinuities": motion.discontinuities,
                            "freezes": motion.freezes,
                            "keyframeMaxStepPerFrame": motion.keyframe_max_step_per_frame,
                            "speedMaxRatio": motion.speed_max_ratio,
                        });
                        for oid in &motion.observation_ids {
                            if !observations.iter().any(|o| &o.id == oid) {
                                if let Ok(obs) = observe::preview_observation(&project, &preview, budget.max_preview_max_edge) {
                                    let _ = oid;
                                    if !observations.iter().any(|o| o.id == obs.id) {
                                        observations.push(obs);
                                    }
                                }
                            }
                        }
                    }
                    Err(e) => limitations.push(format!("Motion analysis failed: {e}")),
                }
            }
            Err(e) => {
                render_error = Some(e.to_string());
                limitations.push(format!("Rendered preview observation unavailable: {e}"));
            }
        }
    }

    if let Some(err) = &render_error {
        let mut f = finding(
            Some("render_failure".into()),
            "timeline",
            Severity::Critical,
            "objective",
            format!("Could not render preview observation: {err}"),
            vec![format!("render_error={err}")],
            Some("Resolve the rendering error (missing media, unsupported speed-ramp audio) before reviewing".into()),
            Vec::new(),
            None,
            Some(0),
            None,
            None,
            None,
            None,
        );
        f.source = "technical".into();
        findings.push(f);
    }

    findings.sort_by_key(|f| (f.severity.rank(), f.timestamp_us.unwrap_or(0)));
    // Deduplicate findings that share the same fix key and description
    let mut seen = BTreeSet::new();
    findings.retain(|f| match &f.key {
        Some(k) => seen.insert(format!("{}|{}", k, f.description)),
        None => true,
    });

    let counts = |sev: Severity| findings.iter().filter(|f| f.severity == sev).count();
    let timeline_summary = json!({
        "width": project.timeline.width,
        "height": project.timeline.height,
        "fps": { "num": project.timeline.fps.num, "den": project.timeline.fps.den },
        "durationUs": project.timeline.duration_us,
        "trackCount": project.timeline.tracks.len(),
        "clipCount": project.timeline.tracks.iter().map(|t| t.clips.len()).sum::<usize>(),
        "textSafeAreaViolations": findings.iter().filter(|f| f.key.as_deref().is_some_and(|k| k.starts_with("text_safe_area:"))).count(),
        "subtitleIssues": findings.iter().filter(|f| f.category == "subtitles").count(),
        "maskHarshEdges": findings.iter().filter(|f| f.key.as_deref().is_some_and(|k| k.starts_with("mask_feather:"))).count(),
        "effectExtremeCount": findings.iter().filter(|f| f.key.as_deref().is_some_and(|k| k.starts_with("effect_intensity:"))).count(),
        "colorExtremeCount": findings.iter().filter(|f| f.key.as_deref().is_some_and(|k| k.starts_with("color_excessive:"))).count(),
        "motionHoldJumps": findings.iter().filter(|f| f.key.as_deref().is_some_and(|k| k.starts_with("motion_hold_jump:"))).count(),
        "speedAbruptClips": findings.iter().filter(|f| f.key.as_deref().is_some_and(|k| k.starts_with("speed_abrupt:"))).count(),
        "gaps": findings.iter().filter(|f| f.key.as_deref().is_some_and(|k| k.starts_with("timeline_gap:"))).count(),
        "overlaps": findings.iter().filter(|f| f.key.as_deref().is_some_and(|k| k.starts_with("timeline_overlap:"))).count(),
        "missingMedia": findings.iter().filter(|f| f.key.as_deref().is_some_and(|k| k.starts_with("missing_media:"))).count(),
    });
    measurements.insert("timeline".into(), timeline_summary);
    measurements.insert("visual".into(), visual_json);
    measurements.insert("audio".into(), audio_json);
    measurements.insert("motion".into(), motion_json);
    measurements.insert(
        "findings".into(),
        json!({
            "total": findings.len(),
            "critical": counts(Severity::Critical),
            "major": counts(Severity::Major),
            "minor": counts(Severity::Minor),
            "suggestion": counts(Severity::Suggestion),
        }),
    );

    usage.elapsed_ms = started.elapsed().as_millis() as u64;
    usage.temp_disk_bytes = observations
        .iter()
        .filter_map(|o| std::fs::metadata(&o.artifact_path).ok().map(|m| m.len()))
        .sum();
    if usage.elapsed_ms > budget.max_runtime_ms {
        limitations.push(format!(
            "Review exceeded configured runtime budget ({}ms > {}ms); result may cover fewer checks.",
            usage.elapsed_ms, budget.max_runtime_ms
        ));
    }
    if usage.frames_sampled > budget.max_sampled_frames * 3 {
        // motion frames counted; report actual count transparently
        limitations.push(format!(
            "Sampled frame budget guidance was {} frames (scene frames + bounded motion frames counted = {}).",
            budget.max_sampled_frames, usage.frames_sampled
        ));
    }
    let report = QualityReport {
        report_id: super::new_id("report"),
        schema_version: REVIEW_REPORT_SCHEMA_VERSION.into(),
        project_id: project.id.clone(),
        timeline_revision: project.revision,
        created_at: now_iso(),
        mode: mode.unwrap_or("technical_only").into(),
        visual_review_status: "technical_only".into(),
        reviewer_profile_id: None,
        reviewer_model_id: None,
        observations,
        findings,
        measurements: Value::Object(measurements),
        limitations,
        heuristic_ratings: None,
        budget: budget.clone(),
        resource_usage: usage,
        status: if render_ok { "complete" } else { "partial" }.into(),
    };
    super::refine::save_report(db, &project, &report)?;
    Ok(report)
}


#[cfg(test)]
pub fn smoothed_speed_curve_for_test(points: &[SpeedPoint], max_ratio: f64) -> Vec<SpeedPoint> {
    smooth_speed_curve(points, max_ratio)
}
