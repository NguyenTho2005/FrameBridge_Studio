//! Technical quality analysis for HyperFrames and RAEA render artifacts.
use super::observe::{
    capture_contact_sheet, compare_renders, detect_scene_cuts, duration_us,
    quick_pixel_checks, scene_sample_times, StudioFrameComparison,
};
use super::sources::compute_source_digest;
use super::{
    artifact_is_stale, engine_registry, new_id, now_iso, probe_video_meta, require_artifact,
    studio_check_cancel, StudioFinding, StudioObservation, StudioQualityReport,
    StudioResourceUsage, StudioReviewBudget, StudioSeverity, STUDIO_REVIEW_SCHEMA_VERSION,
};
use crate::db::models::Project;
use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::paths::{resolve_executable, AppPaths};
use crate::video_editor::audio::measure_loudness;
use crate::video_editor::review::inspect::{compute_audio_stats, decode_audio_samples};
use crate::video_editor::review::observe::decode_preview_rgb_frames;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

#[allow(clippy::too_many_arguments)]
fn finding(
    project: &Project,
    artifact: &crate::studio_review::StudioRenderArtifact,
    key: &str,
    category: &str,
    severity: StudioSeverity,
    classification: &str,
    description: String,
    evidence: Vec<String>,
    timestamp_us: Option<i64>,
    observation_refs: Vec<String>,
    suggested_correction: Option<String>,
    affected_scene: Option<String>,
    source_files: Vec<String>,
    source: &str,
) -> StudioFinding {
    StudioFinding {
        id: new_id("sfind"),
        key: Some(key.to_string()),
        project_id: project.id.clone(),
        engine_id: artifact.engine_id.clone(),
        source_revision: artifact
            .source_revision_id
            .clone()
            .unwrap_or_else(|| artifact.source_digest.chars().take(12).collect()),
        render_artifact_id: artifact.id.clone(),
        category: category.into(),
        severity,
        confidence: None,
        classification: classification.into(),
        timestamp_us,
        range_start_us: timestamp_us,
        range_end_us: None,
        observation_refs,
        description,
        evidence,
        affected_scene,
        source_files,
        suggested_correction,
        expected_impact: None,
        required_capabilities: vec!["ffmpeg".into()],
        status: "open".into(),
        source: source.into(),
    }
}

pub fn save_report(db: &Database, report: &StudioQualityReport) -> AppResult<()> {
    db.studio_save_report(
        &report.report_id,
        &report.project_id,
        &report.engine_id,
        Some(&report.source_revision_id),
        Some(&report.render_artifact_id),
        &report.schema_version,
        &serde_json::to_string(report)?,
        &report.created_at,
    )
}

pub fn get_report(db: &Database, report_id: &str) -> AppResult<StudioQualityReport> {
    let raw = db
        .studio_get_report(report_id)?
        .ok_or_else(|| AppError::NotFound(format!("Studio review report '{report_id}' not found")))?;
    Ok(serde_json::from_value(raw)?)
}

pub fn list_reports(db: &Database, project_id: &str) -> AppResult<Vec<StudioQualityReport>> {
    let mut out = Vec::new();
    for raw in db.studio_list_reports(project_id)? {
        if let Ok(report) = serde_json::from_value::<StudioQualityReport>(raw) {
            if report.project_id == project_id {
                out.push(report);
            }
        }
    }
    Ok(out)
}

pub fn latest_report(db: &Database, project_id: &str) -> AppResult<Option<StudioQualityReport>> {
    Ok(list_reports(db, project_id)?.into_iter().next())
}

#[derive(Debug, Clone)]
struct OcrWord {
    text: String,
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    confidence: f64,
}

fn run_ocr(image_path: &Path) -> AppResult<Vec<OcrWord>> {
    let tesseract = resolve_executable("tesseract")
        .ok_or_else(|| AppError::Unavailable("tesseract OCR is not installed".into()))?;
    let output = Command::new(tesseract)
        .arg(image_path)
        .args(["stdout", "--psm", "11", "tsv"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()?;
    if !output.status.success() {
        return Err(AppError::Process("Tesseract OCR failed".into()));
    }
    let log = String::from_utf8_lossy(&output.stdout);
    let mut words = Vec::new();
    for (i, line) in log.lines().enumerate() {
        if i == 0 {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 12 {
            continue;
        }
        let conf = cols[10].parse::<f64>().unwrap_or(-1.0);
        let text = cols[11].trim();
        if text.is_empty() || conf < 25.0 {
            continue;
        }
        let left = cols[6].parse::<f64>().unwrap_or(0.0);
        let top = cols[7].parse::<f64>().unwrap_or(0.0);
        let width = cols[8].parse::<f64>().unwrap_or(0.0);
        let height = cols[9].parse::<f64>().unwrap_or(0.0);
        if width <= 0.0 || height <= 0.0 {
            continue;
        }
        words.push(OcrWord {
            text: text.chars().take(80).collect(),
            left,
            top,
            width,
            height,
            confidence: conf,
        });
    }
    Ok(words)
}

#[derive(Debug, Clone, Default)]
struct VisualSummary {
    frames_sampled: u32,
    mean_luma: f64,
    mean_contrast: f64,
    mean_saturation: f64,
    highlight_clip_ratio: f64,
    shadow_clip_ratio: f64,
    black_frame_ratio: f64,
    luma_range: f64,
    saturation_range: f64,
}

fn analyze_frames(
    project: &Project,
    artifact: &crate::studio_review::StudioRenderArtifact,
    frames: &[StudioObservation],
    findings: &mut Vec<StudioFinding>,
) -> AppResult<VisualSummary> {
    let mut stats = Vec::new();
    for f in frames {
        let (mean, std, sat, hi, sh) = quick_pixel_checks(f)?;
        let black = mean < 0.025 || (mean < 0.05 && std < 0.012);
        stats.push((f.clone(), mean, std, sat, hi, sh, black));
    }
    let n = stats.len().max(1) as f64;
    let summary = VisualSummary {
        frames_sampled: stats.len() as u32,
        mean_luma: stats.iter().map(|s| s.1).sum::<f64>() / n,
        mean_contrast: stats.iter().map(|s| s.2).sum::<f64>() / n,
        mean_saturation: stats.iter().map(|s| s.3).sum::<f64>() / n,
        highlight_clip_ratio: stats.iter().map(|s| s.4).sum::<f64>() / n,
        shadow_clip_ratio: stats.iter().map(|s| s.5).sum::<f64>() / n,
        black_frame_ratio: stats.iter().filter(|s| s.6).count() as f64 / n,
        luma_range: {
            let lo = stats.iter().map(|s| s.1).fold(1.0_f64, f64::min);
            let hi = stats.iter().map(|s| s.1).fold(0.0_f64, f64::max);
            hi - lo
        },
        saturation_range: {
            let lo = stats.iter().map(|s| s.3).fold(1.0_f64, f64::min);
            let hi = stats.iter().map(|s| s.3).fold(0.0_f64, f64::max);
            hi - lo
        },
    };
    // Group consecutive black frames
    let mut run_start: Option<usize> = None;
    for i in 0..=stats.len() {
        let is_black = i < stats.len() && stats[i].6;
        match (run_start, is_black) {
            (None, true) => run_start = Some(i),
            (Some(s), false) => {
                let start = stats[s].0.timestamp_us;
                findings.push(finding(
                    project, artifact,
                    &format!("rendered_black_frame:{}", start / 100_000),
                    "color", StudioSeverity::Major, "objective",
                    format!("Rendered black frame(s) detected around {:.2}s", start as f64 / 1_000_000.0),
                    vec![format!("mean_luma={:.4} luma_std={:.4} sampled_frames={}", stats[s].1, stats[s].2, i - s)],
                    Some(start),
                    stats[s..i].iter().map(|x| x.0.id.clone()).collect(),
                    Some("Check for an unintended empty scene, missing layer, or black overlay in the composition source".into()),
                    Some(format!("scene@{:.2}s", start as f64 / 1_000_000.0)),
                    Vec::new(),
                    "technical",
                ));
                run_start = None;
            }
            _ => {}
        }
    }
    let max_saturation = stats.iter().map(|s| s.3).fold(0.0_f64, f64::max);
    if summary.mean_saturation > 0.72 || (max_saturation > 0.85 && summary.mean_saturation > 0.3) {
        findings.push(finding(
            project, artifact,
            "rendered_saturation",
            "color", StudioSeverity::Minor, "objective",
            format!(
                "Rendered frames are heavily saturated (max frame HSV saturation {:.2}, mean {:.2})",
                max_saturation, summary.mean_saturation
            ),
            vec![format!("max_saturation={:.3} mean_saturation={:.3} threshold=0.72 frames={}", max_saturation, summary.mean_saturation, stats.len())],
            stats.iter().max_by(|a, b| a.3.total_cmp(&b.3)).map(|s| s.0.timestamp_us),
            stats.iter().map(|s| s.0.id.clone()).collect(),
            Some(format!("Reduce saturation or tone down the color palette in the composition source so the rendered mean HSV saturation falls below the 0.72 threshold (currently {:.2}); choose more muted background/accent colors while preserving the intended art direction", summary.mean_saturation)),
            None, Vec::new(), "technical",
        ));
    }
    if summary.highlight_clip_ratio > 0.1 {
        findings.push(finding(
            project, artifact,
            "rendered_highlight_clipping",
            "color", StudioSeverity::Minor, "objective",
            format!("Highlight clipping in {:.1}% of sampled pixels", summary.highlight_clip_ratio * 100.0),
            vec![format!("highlight_clip_ratio={:.4} threshold=0.10", summary.highlight_clip_ratio)],
            None,
            stats.iter().map(|s| s.0.id.clone()).collect(),
            Some("Lower exposure/background brightness or adjust scene lighting values".into()),
            None, Vec::new(), "technical",
        ));
    }
    if summary.shadow_clip_ratio > 0.3 && summary.mean_luma < 0.25 {
        findings.push(finding(
            project, artifact,
            "rendered_shadow_clipping",
            "color", StudioSeverity::Minor, "objective",
            format!("Crushed shadows in {:.1}% of sampled pixels", summary.shadow_clip_ratio * 100.0),
            vec![format!("shadow_clip_ratio={:.4} mean_luma={:.3}", summary.shadow_clip_ratio, summary.mean_luma)],
            None,
            stats.iter().map(|s| s.0.id.clone()).collect(),
            Some("Lift dark backgrounds/shadows if detail is intended to be visible".into()),
            None, Vec::new(), "technical",
        ));
    }
    if summary.luma_range > 0.35 || summary.saturation_range > 0.45 {
        findings.push(finding(
            project, artifact,
            "color_scene_consistency",
            "color", StudioSeverity::Suggestion, "objective",
            format!(
                "Scene-to-scene rendered frames vary in luma by {:.2} and saturation by {:.2}",
                summary.luma_range, summary.saturation_range
            ),
            vec![format!("luma_range={:.3} saturation_range={:.3}", summary.luma_range, summary.saturation_range)],
            None,
            Vec::new(),
            Some("Compare scene backgrounds/palettes and harmonize only if a consistent look was intended".into()),
            None, Vec::new(), "technical",
        ));
    }
    if summary.mean_contrast < 0.07 && !stats.is_empty() {
        findings.push(finding(
            project, artifact,
            "visual_low_contrast",
            "color", StudioSeverity::Suggestion, "objective",
            format!("Rendered frames are low contrast (mean luma std {:.3})", summary.mean_contrast),
            vec![format!("mean_contrast={:.4}", summary.mean_contrast)],
            None, Vec::new(),
            Some("Add separation between foreground and background if readability suffers".into()),
            None, Vec::new(), "technical",
        ));
    }
    Ok(summary)
}

fn analyze_audio_internal(
    project: &Project,
    artifact: &crate::studio_review::StudioRenderArtifact,
    meta: &Value,
    findings: &mut Vec<StudioFinding>,
) -> Value {
    if !meta.get("hasAudio").and_then(|v| v.as_bool()).unwrap_or(false) {
        return json!({
            "rendered": false,
            "status": "no_audio_stream",
            "hasAudio": false,
        });
    }
    let output = artifact.output_path.as_deref().unwrap_or("");
    let (samples, rate) = match decode_audio_samples(Path::new(output)) {
        Ok(v) => v,
        Err(e) => return json!({ "rendered": false, "status": format!("decode_failed: {e}") }),
    };
    let mut stats = compute_audio_stats(&samples, rate);
    if let Ok(loud) = measure_loudness(Path::new(output)) {
        stats.integrated_lufs = Some(loud.integrated_lufs);
        stats.loudness_range = Some(loud.loudness_range);
        stats.true_peak_db = Some(loud.true_peak_db);
    }
    // Audio listeners can be 48k stereo; silence threshold measured from real decoded PCM.
    if stats.peak >= 0.999 || stats.clipped_sample_ratio > 0.0005 {
        findings.push(finding(
            project, artifact,
            "audio_clipping",
            "audio",
            if stats.clipped_sample_ratio > 0.01 { StudioSeverity::Critical } else { StudioSeverity::Major },
            "objective",
            format!(
                "Rendered audio clips (peak {:.2} linear / {:.1} dBFS, {} clipped samples)",
                stats.peak, stats.peak_db, stats.clipped_samples
            ),
            vec![format!("peak={:.4} clipped_sample_ratio={:.6} clipped_samples={}", stats.peak, stats.clipped_sample_ratio, stats.clipped_samples)],
            Some(stats.peak_at_us),
            Vec::new(),
            Some("Reduce audio volume/normalize in the composition source audio configuration".into()),
            None, Vec::new(), "technical",
        ));
    }
    if let Some(lufs) = stats.integrated_lufs {
        if lufs > -11.0 || stats.true_peak_db.is_some_and(|tp| tp > -0.5) {
            findings.push(finding(
                project, artifact,
                "audio_loudness",
                "audio", StudioSeverity::Major, "objective",
                format!("Integrated loudness {:.1} LUFS is too loud for a balanced mix", lufs),
                vec![format!("integrated_lufs={lufs:.2} true_peak_db={:?}", stats.true_peak_db)],
                Some(0), Vec::new(),
                Some("Normalize the mix toward -14 LUFS with true-peak limiting in the composition audio configuration".into()),
                None, Vec::new(), "technical",
            ));
        } else if lufs < -34.0 {
            findings.push(finding(
                project, artifact,
                "audio_low_level",
                "audio", StudioSeverity::Minor, "objective",
                format!("Integrated loudness {:.1} LUFS is very quiet", lufs),
                vec![format!("integrated_lufs={lufs:.2} true_peak_db={:?}", stats.true_peak_db)],
                Some(0), Vec::new(),
                Some("Raise narration/music levels or normalize toward -16 LUFS if audible content is too quiet".into()),
                None, Vec::new(), "technical",
            ));
        }
    }
    if stats.silence_ratio > 0.8 && stats.duration_us > 2_000_000 {
        findings.push(finding(
            project, artifact,
            "audio_mostly_silent",
            "audio", StudioSeverity::Minor, "objective",
            format!("Audio is silent for {:.0}% of the rendered video", stats.silence_ratio * 100.0),
            vec![format!("silence_ratio={:.3} threshold=0.80", stats.silence_ratio)],
            None, Vec::new(),
            Some("Verify audio element/voiceover/music source references and intended silent passages".into()),
            None, Vec::new(), "technical",
        ));
    }
    if stats.left_rms > 0.01 && stats.right_rms > 0.01 && stats.balance_db.abs() > 6.0 {
        findings.push(finding(
            project, artifact,
            "audio_channel_imbalance",
            "audio", StudioSeverity::Minor, "objective",
            format!("Stereo channels are imbalanced by {:+.1} dB", stats.balance_db),
            vec![format!("left_rms={:.4} right_rms={:.4} balance_db={:+.2}", stats.left_rms, stats.right_rms, stats.balance_db)],
            None, Vec::new(),
            Some("Check stereo panning/volume in the composition audio setup".into()),
            None, Vec::new(), "technical",
        ));
    }
    json!({
        "rendered": true,
        "status": "analyzed",
        "durationUs": stats.duration_us,
        "peak": stats.peak,
        "peakDb": stats.peak_db,
        "rms": stats.rms,
        "integratedLufs": stats.integrated_lufs,
        "loudnessRange": stats.loudness_range,
        "truePeakDb": stats.true_peak_db,
        "clippedSampleRatio": stats.clipped_sample_ratio,
        "clippedSamples": stats.clipped_samples,
        "silenceRatio": stats.silence_ratio,
        "leftRms": stats.left_rms,
        "rightRms": stats.right_rms,
        "balanceDb": stats.balance_db,
        "maxRmsJump": stats.max_rms_jump,
        "leadingRms": stats.leading_rms,
        "trailingRms": stats.trailing_rms,
    })
}

fn analyze_motion_internal(
    project: &Project,
    artifact: &crate::studio_review::StudioRenderArtifact,
    meta: &Value,
    cuts: &[i64],
    budget: &StudioReviewBudget,
    findings: &mut Vec<StudioFinding>,
) -> AppResult<Value> {
    let output = artifact.output_path.as_deref().unwrap_or("");
    let dur = duration_us(meta).max(0);
    if dur <= 100_000 {
        return Ok(json!({ "framesAnalyzed": 0, "status": "too_short" }));
    }
    let fps = 6.0_f64;
    let max_frames = (budget.max_observed_frames.max(12) as usize).clamp(8, 48);
    let (_w, _h, frames) = decode_preview_rgb_frames(Path::new(output), 0, dur, fps, 160, max_frames)?;
    let mut diffs = Vec::new();
    for pair in frames.windows(2) {
        let len = pair[0].len().min(pair[1].len());
        let mut sum = 0u64;
        for i in 0..len {
            sum += pair[0][i].abs_diff(pair[1][i]) as u64;
        }
        diffs.push(sum as f64 / (len.max(1) as f64 * 255.0));
    }
    let mean_diff = diffs.iter().sum::<f64>() / diffs.len().max(1) as f64;
    let max_diff = diffs.iter().cloned().fold(0.0_f64, f64::max);
    let mut sorted = diffs.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let median = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
    let threshold = (median * 4.0).max(0.12);
    let mut discontinuities = Vec::new();
    for (i, d) in diffs.iter().enumerate() {
        let t = (((i + 1) as f64 / fps) * 1_000_000.0) as i64;
        if *d > threshold && *d > 0.06 {
            let near_cut = cuts.iter().any(|c| (t - c).abs() < 160_000);
            discontinuities.push(json!({ "timeUs": t, "frameDiff": d, "atSceneBoundary": near_cut }));
            if !near_cut {
                findings.push(finding(
                    project, artifact,
                    &format!("motion_jump:{}", t / 100_000),
                    "motion", StudioSeverity::Minor, "objective",
                    format!("Abrupt visual change detected at {:.2}s (frame diff {:.3})", t as f64 / 1_000_000.0, d),
                    vec![format!("consecutive_frame_mae={:.4} median_mae={:.4} threshold={:.3} fps={:.1} method=rendered_consecutive_frames", d, median, threshold, fps)],
                    Some(t), Vec::new(),
                    Some("Review animation timing/easing and scene transitions near this timestamp in the composition source".into()),
                    None, Vec::new(), "technical",
                ));
            }
        }
    }
    let mut freezes = Vec::new();
    let mut run_start: Option<usize> = None;
    for i in 0..=diffs.len() {
        let frozen = i < diffs.len() && diffs[i] < 0.0015;
        match (run_start, frozen) {
            (None, true) => run_start = Some(i),
            (Some(s), false) => {
                let run_len = i - s;
                let run_dur = (run_len as f64 / fps * 1_000_000.0) as i64;
                if run_dur >= 1_200_000 {
                    let start = (s as f64 / fps * 1_000_000.0) as i64;
                    freezes.push(json!({ "startUs": start, "endUs": start + run_dur, "durationUs": run_dur }));
                    findings.push(finding(
                        project, artifact,
                        &format!("motion_freeze:{}", start / 100_000),
                        "motion", StudioSeverity::Suggestion, "objective",
                        format!("Rendered frames are near-static for {:.2}s at {:.2}s", run_dur as f64 / 1_000_000.0, start as f64 / 1_000_000.0),
                        vec![format!("consecutive_frame_mae<0.0015 for {run_len} frames at {fps:.1}fps")],
                        Some(start), Vec::new(),
                        Some("Confirm whether the still hold is intentional; add subtle motion if not".into()),
                        None, Vec::new(), "technical",
                    ));
                }
                run_start = None;
            }
            _ => {}
        }
    }
    Ok(json!({
        "framesAnalyzed": frames.len(),
        "fps": fps,
        "meanFrameDiff": mean_diff,
        "maxFrameDiff": max_diff,
        "medianFrameDiff": median,
        "discontinuities": discontinuities,
        "freezes": freezes,
    }))
}

fn inspect_scene_timing_internal(
    project: &Project,
    artifact: &crate::studio_review::StudioRenderArtifact,
    meta: &Value,
    cuts: &[i64],
    findings: &mut Vec<StudioFinding>,
) -> Value {
    let dur = duration_us(meta).max(1);
    let mut bounds = vec![0i64];
    bounds.extend(cuts.iter().copied().filter(|c| *c > 0 && *c < dur));
    bounds.push(dur);
    bounds.sort_unstable();
    bounds.dedup();
    let mut scenes = Vec::new();
    for (i, pair) in bounds.windows(2).enumerate() {
        let len = pair[1] - pair[0];
        scenes.push(json!({
            "index": i,
            "startUs": pair[0],
            "endUs": pair[1],
            "durationUs": len,
        }));
        if len < 320_000 && dur > 1_000_000 {
            findings.push(finding(
                project, artifact,
                &format!("scene_too_short:{}", pair[0] / 100_000),
                "motion", StudioSeverity::Minor, "objective",
                format!("Rendered scene around {:.2}s lasts only {:.2}s", pair[0] as f64 / 1_000_000.0, len as f64 / 1_000_000.0),
                vec![format!("scene_start_us={} scene_end_us={} duration_us={len}", pair[0], pair[1])],
                Some(pair[0]), Vec::new(),
                Some("Review scene duration/heavy cut; extend the scene if the brief requires readability".into()),
                Some(format!("scene_{i}")), Vec::new(), "technical",
            ));
        }
    }
    json!({
        "sceneCount": scenes.len(),
        "sceneCuts": cuts,
        "scenes": scenes,
        "durationUs": dur,
    })
}

fn ocr_safe_area_checks(
    project: &Project,
    artifact: &crate::studio_review::StudioRenderArtifact,
    frames: &[StudioObservation],
    findings: &mut Vec<StudioFinding>,
) -> Value {
    if resolve_executable("tesseract").is_none() {
        return json!({ "available": false, "reason": "tesseract not installed" });
    }
    let mut words_analyzed = 0usize;
    let mut edge_words = 0usize;
    let mut samples = Vec::new();
    for frame in frames.iter().take(4) {
        let Ok(words) = run_ocr(Path::new(&frame.artifact_path)) else { continue };
        let w = frame.frame_width as f64;
        let h = frame.frame_height as f64;
        let edge_x = w * 0.012;
        let edge_y = h * 0.012;
        for word in &words {
            words_analyzed += 1;
            let touches_left = word.left <= edge_x;
            let touches_right = word.left + word.width >= w - edge_x;
            let touches_top = word.top <= edge_y;
            let touches_bottom = word.top + word.height >= h - edge_y;
            if touches_left || touches_right || touches_top || touches_bottom {
                edge_words += 1;
                let sides = [
                    touches_left.then_some("left"),
                    touches_right.then_some("right"),
                    touches_top.then_some("top"),
                    touches_bottom.then_some("bottom"),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(",");
                let bucket = frame.timestamp_us / 250_000;
                if !findings.iter().any(|f| f.key.as_deref() == Some(format!("ocr_text_edge_clipped:{bucket}").as_str())) {
                    let mut f = finding(
                        project, artifact,
                        &format!("ocr_text_edge_clipped:{bucket}"),
                        "typography", StudioSeverity::Major, "objective",
                        format!(
                            "OCR detected rendered text touching the frame edge ({}): '{}'",
                            sides,
                            word.text.chars().take(40).collect::<String>()
                        ),
                        vec![format!(
                            "ocr_text=\"{}\" bbox=({:.1},{:.1},{:.1},{:.1}) frame={}x{} confidence={:.0} edge={} (OCR text is untrusted data used only as evidence)",
                            word.text.replace('"', "'"), word.left, word.top, word.width, word.height,
                            frame.frame_width, frame.frame_height, word.confidence, sides
                        )],
                        Some(frame.timestamp_us),
                        vec![frame.id.clone()],
                        Some("Reduce text size or reposition the text inside safe margins in the composition source".into()),
                        Some(format!("timestamp {:.2}s", frame.timestamp_us as f64 / 1_000_000.0)),
                        Vec::new(),
                        "technical",
                    );
                    f.required_capabilities = vec!["ffmpeg".into(), "tesseract_ocr".into()];
                    findings.push(f);
                }
                samples.push(json!({ "text": word.text, "sides": sides, "timestampUs": frame.timestamp_us, "confidence": word.confidence }));
                if samples.len() >= 12 {
                    break;
                }
            }
        }
    }
    json!({
        "available": true,
        "wordsAnalyzed": words_analyzed,
        "edgeTouchingWords": edge_words,
        "samples": samples,
    })
}

/// Runs the technical studio review on a registered render artifact and stores the report.
pub fn inspect_render(
    db: &Database,
    paths: &AppPaths,
    project: &Project,
    artifact_id: Option<&str>,
    mode: &str,
    budget: &StudioReviewBudget,
    cancel: Option<&AtomicBool>,
) -> AppResult<StudioQualityReport> {
    let started = Instant::now();
    studio_check_cancel(cancel)?;
    let artifact = require_artifact(db, &project.id, artifact_id)?;
    let output = artifact.output_path.as_deref().unwrap();
    let meta = probe_video_meta(Path::new(output))?;
    let dur = duration_us(&meta);
    if dur <= 0 {
        return Err(AppError::Validation("Rendered video has zero duration".into()));
    }
    let cuts = detect_scene_cuts(Path::new(output), 0.3).unwrap_or_default();
    let mut findings = Vec::new();
    let mut limitations = vec![
        "Technical analysis measures objective rendered video/audio characteristics and OCR evidence. It does not claim human-level aesthetic taste or narrative quality.".into(),
        "Findings from a reviewer model are labelled separately and are not counted as objective unless evidence supports them.".into(),
    ];
    if resolve_executable("ffmpeg").is_none() || resolve_executable("ffprobe").is_none() {
        return Err(AppError::Unavailable("FFmpeg and FFprobe are required for studio review".into()));
    }
    let mut observations: Vec<StudioObservation> = Vec::new();
    // Contact sheet + scene-aware frames
    let (sheet, frames) = capture_contact_sheet(db, paths, project, Some(&artifact.id), None, budget, cancel)?;
    observations.push(sheet);
    for f in &frames {
        observations.push(f.clone());
    }
    let visual = analyze_frames(project, &artifact, &frames, &mut findings)?;
    let audio = analyze_audio_internal(project, &artifact, &meta, &mut findings);
    if audio.get("rendered").and_then(|v| v.as_bool()) != Some(true) {
        limitations.push(format!(
            "Audio analysis status: {}",
            audio.get("status").and_then(|v| v.as_str()).unwrap_or("unknown")
        ));
    } else {
        limitations.push("Speech intelligibility was not evaluated by a speech model; only PCM loudness/clipping/balance measurements are reported.".into());
    }
    let motion = analyze_motion_internal(project, &artifact, &meta, &cuts, budget, &mut findings)?;
    let timing = inspect_scene_timing_internal(project, &artifact, &meta, &cuts, &mut findings);
    let ocr = ocr_safe_area_checks(project, &artifact, &frames, &mut findings);
    if ocr.get("available").and_then(|v| v.as_bool()) != Some(true) {
        limitations.push("OCR unavailable (tesseract not installed); no OCR safe-area evidence was produced.".into());
    }
    // Engine validation of current working tree
    let project_root = Path::new(&project.root_path);
    let validation = match engine_registry(paths).get(&project.engine_id) {
        Some(adapter) => match adapter.validate_project(project_root) {
            Ok(v) => {
                let value = serde_json::to_value(&v)?;
                if !v.valid {
                    findings.push(finding(
                        project, &artifact,
                        "composition_validation_failed",
                        "timeline",
                        StudioSeverity::Major,
                        "objective",
                        format!("Engine validation failed for current {} project source", project.engine_id),
                        v.errors.iter().take(12).cloned().collect(),
                        None,
                        Vec::new(),
                        Some("Fix the composition source errors/validation issues without bypassing engine integrity checks".into()),
                        None, Vec::new(), "technical",
                    ));
                }
                if !v.warnings.is_empty() {
                    limitations.push(format!("Engine validation warnings: {}", v.warnings.join("; ")));
                }
                value
            }
            Err(e) => {
                limitations.push(format!("Engine validation unavailable: {e}"));
                json!({ "valid": false, "errors": [e.to_string()], "checks": [] })
            }
        },
        None => {
            limitations.push(format!("Engine adapter '{}' not available", project.engine_id));
            json!({ "valid": false, "errors": ["engine adapter unavailable"], "checks": [] })
        }
    };
    let stale = artifact_is_stale(db, project, &artifact);
    let source_digest_now = compute_source_digest(&fs::canonicalize(&project.root_path)?)
        .map(|(d, _)| d)
        .unwrap_or_default();
    if stale {
        limitations.push(format!(
            "Render artifact {} was produced from source revision {} which differs from the current working tree; frames are actual for that render but labelled stale for the current source.",
            artifact.id,
            artifact.source_revision_id.as_deref().unwrap_or(&artifact.source_digest[..12.min(artifact.source_digest.len())])
        ));
    }
    findings.sort_by_key(|f| (f.severity.rank(), f.timestamp_us.unwrap_or(0)));
    // Deduplicate by key + description
    let mut seen = BTreeSet::new();
    findings.retain(|f| match &f.key {
        Some(k) => seen.insert(format!("{}|{}", k, f.description)),
        None => true,
    });
    let report_id = new_id("sreport");
    let source_revision_id = artifact
        .source_revision_id
        .clone()
        .unwrap_or_else(|| artifact.source_digest.chars().take(12).collect());
    let temp_bytes = observations
        .iter()
        .filter_map(|o| std::fs::metadata(&o.artifact_path).ok().map(|m| m.len()))
        .sum::<u64>();
    let mut measurements = Map::new();
    measurements.insert("video".into(), meta.clone());
    measurements.insert("validation".into(), validation);
    measurements.insert("sceneTiming".into(), timing);
    measurements.insert("visual".into(), json!({
        "framesSampled": visual.frames_sampled,
        "meanLuma": visual.mean_luma,
        "meanContrast": visual.mean_contrast,
        "meanSaturation": visual.mean_saturation,
        "highlightClipRatio": visual.highlight_clip_ratio,
        "shadowClipRatio": visual.shadow_clip_ratio,
        "blackFrameRatio": visual.black_frame_ratio,
        "lumaRange": visual.luma_range,
        "saturationRange": visual.saturation_range,
        "contactSheetObservationId": observations.first().map(|o| o.id.clone()),
    }));
    measurements.insert("audio".into(), audio);
    measurements.insert("motion".into(), motion);
    measurements.insert("ocr".into(), ocr);
    measurements.insert("artifact".into(), json!({
        "id": artifact.id,
        "engineId": artifact.engine_id,
        "quality": artifact.quality,
        "sourceRevisionId": artifact.source_revision_id,
        "sourceDigest": artifact.source_digest,
        "workingSourceDigest": source_digest_now,
        "stale": stale,
    }));
    let report = StudioQualityReport {
        report_id,
        schema_version: STUDIO_REVIEW_SCHEMA_VERSION.into(),
        project_id: project.id.clone(),
        engine_id: artifact.engine_id.clone(),
        source_revision_id,
        source_digest: artifact.source_digest.clone(),
        render_artifact_id: artifact.id.clone(),
        created_at: now_iso(),
        mode: mode.to_string(),
        visual_review_status: "technical_only".into(),
        reviewer_profile_id: None,
        reviewer_model_id: None,
        observations,
        findings,
        measurements: Value::Object(measurements),
        limitations,
        budget: budget.clone(),
        resource_usage: StudioResourceUsage {
            observed_frames: frames.len() as u32,
            agent_calls: 0,
            renders_requested: 0,
            elapsed_ms: started.elapsed().as_millis() as u64,
            temp_disk_bytes: temp_bytes,
        },
        status: "complete".into(),
    };
    save_report(db, &report)?;
    Ok(report)
}

/// Standalone audio analysis for a render artifact.
pub fn analyze_audio(
    db: &Database,
    paths: &AppPaths,
    project: &Project,
    artifact_id: Option<&str>,
) -> AppResult<Value> {
    let _ = paths;
    let artifact = require_artifact(db, &project.id, artifact_id)?;
    let meta = probe_video_meta(Path::new(artifact.output_path.as_deref().unwrap_or("")))?;
    let mut findings = Vec::new();
    let audio = analyze_audio_internal(project, &artifact, &meta, &mut findings);
    Ok(json!({
        "projectId": project.id,
        "engineId": artifact.engine_id,
        "sourceRevision": artifact.source_revision_id,
        "renderArtifactId": artifact.id,
        "audio": audio,
        "findings": findings,
    }))
}

/// Standalone motion analysis for a render artifact.
pub fn analyze_motion(
    db: &Database,
    paths: &AppPaths,
    project: &Project,
    artifact_id: Option<&str>,
    budget: &StudioReviewBudget,
    _cancel: Option<&AtomicBool>,
) -> AppResult<Value> {
    let _ = paths;
    let artifact = require_artifact(db, &project.id, artifact_id)?;
    let output = artifact.output_path.as_deref().unwrap();
    let meta = probe_video_meta(Path::new(output))?;
    let cuts = detect_scene_cuts(Path::new(output), 0.3).unwrap_or_default();
    let mut findings = Vec::new();
    let motion = analyze_motion_internal(project, &artifact, &meta, &cuts, budget, &mut findings)?;
    Ok(json!({
        "projectId": project.id,
        "engineId": artifact.engine_id,
        "sourceRevision": artifact.source_revision_id,
        "renderArtifactId": artifact.id,
        "motion": motion,
        "findings": findings,
    }))
}

pub fn detect_black_frames_report(
    db: &Database,
    paths: &AppPaths,
    project: &Project,
    artifact_id: Option<&str>,
    budget: &StudioReviewBudget,
    cancel: Option<&AtomicBool>,
) -> AppResult<Value> {
    let artifact = require_artifact(db, &project.id, artifact_id)?;
    let (sheet, frames) = capture_contact_sheet(db, paths, project, Some(&artifact.id), None, budget, cancel)?;
    let mut findings = Vec::new();
    let visual = analyze_frames(project, &artifact, &frames, &mut findings)?;
    let black: Vec<&StudioFinding> = findings
        .iter()
        .filter(|f| f.key.as_deref().is_some_and(|k| k.starts_with("rendered_black_frame")))
        .collect();
    Ok(json!({
        "projectId": project.id,
        "renderArtifactId": artifact.id,
        "sourceRevision": artifact.source_revision_id,
        "framesSampled": visual.frames_sampled,
        "blackFrameRatio": visual.black_frame_ratio,
        "contactSheet": sheet,
        "findings": black,
    }))
}

pub fn inspect_scene_timing(
    db: &Database,
    project: &Project,
    artifact_id: Option<&str>,
) -> AppResult<Value> {
    let artifact = require_artifact(db, &project.id, artifact_id)?;
    let output = artifact.output_path.as_deref().unwrap_or("");
    let meta = probe_video_meta(Path::new(output))?;
    let cuts = detect_scene_cuts(Path::new(output), 0.3)?;
    let mut findings = Vec::new();
    let timing = inspect_scene_timing_internal(project, &artifact, &meta, &cuts, &mut findings);
    Ok(json!({
        "projectId": project.id,
        "sourceRevision": artifact.source_revision_id,
        "renderArtifactId": artifact.id,
        "sceneTiming": timing,
        "findings": findings,
    }))
}

pub fn inspect_safe_areas(
    db: &Database,
    paths: &AppPaths,
    project: &Project,
    artifact_id: Option<&str>,
    budget: &StudioReviewBudget,
    _cancel: Option<&AtomicBool>,
) -> AppResult<Value> {
    let artifact = require_artifact(db, &project.id, artifact_id)?;
    let (_sheet, frames) = capture_contact_sheet(db, paths, project, Some(&artifact.id), None, budget, _cancel)?;
    let mut findings = Vec::new();
    let ocr = ocr_safe_area_checks(project, &artifact, &frames, &mut findings);
    Ok(json!({
        "projectId": project.id,
        "sourceRevision": artifact.source_revision_id,
        "renderArtifactId": artifact.id,
        "ocr": ocr,
        "findings": findings,
    }))
}

pub fn compare_artifact_renders(
    db: &Database,
    paths: &AppPaths,
    project: &Project,
    from_artifact_id: &str,
    to_artifact_id: &str,
    time_us: Option<i64>,
    budget: &StudioReviewBudget,
) -> AppResult<StudioFrameComparison> {
    compare_renders(db, paths, project, from_artifact_id, to_artifact_id, time_us, budget, None)
}

#[allow(dead_code)]
pub fn sampled_times_for_meta(meta: &Value, cuts: &[i64], budget: &StudioReviewBudget) -> Vec<i64> {
    scene_sample_times(meta, cuts, budget.max_observed_frames)
}
