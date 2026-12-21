//! Real observation extraction from registered render artifacts for HyperFrames/RAEA.
use super::{
    artifact_is_stale, new_id, now_iso, project_cache_dir, probe_video_meta, require_artifact,
    studio_check_cancel, studio_artifact, StudioObservation, StudioRenderArtifact,
    StudioReviewBudget,
};
use crate::db::models::Project;
use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::paths::AppPaths;
use crate::video_editor::review::observe::{
    decode_image_rgb, file_sha256, run_ffmpeg_cancellable, sha256_hex,
};
use crate::video_editor::review::inspect::pixel_stats;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioFrameComparison {
    pub project_id: String,
    pub from_artifact_id: String,
    pub to_artifact_id: String,
    pub timestamp_us: i64,
    pub before: StudioObservation,
    pub after: StudioObservation,
    pub mean_absolute_pixel_diff: f64,
    pub max_channel_diff: u8,
    pub changed_pixel_ratio: f64,
}

pub fn scaled_dims(w: u32, h: u32, max_edge: u32) -> (u32, u32) {
    let max_edge = max_edge.clamp(160, 1280);
    let w = w.max(2) as f64;
    let h = h.max(2) as f64;
    let scale = (max_edge as f64 / w.max(h)).min(1.0);
    let even = |v: f64| -> u32 { ((v * scale).round() as u32).max(16) / 2 * 2 };
    (even(w), even(h))
}

pub fn duration_us(meta: &Value) -> i64 {
    (meta.get("durationSecs").and_then(|v| v.as_f64()).unwrap_or(0.0) * 1_000_000.0) as i64
}

/// Detects scene changes in a real rendered artifact via FFmpeg's scene score.
pub fn detect_scene_cuts(path: &Path, threshold: f64) -> AppResult<Vec<i64>> {
    let ffmpeg = crate::paths::resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("FFmpeg is required for scene inspection".into()))?;
    let output = Command::new(ffmpeg)
        .args(["-v", "info", "-i"])
        .arg(path)
        .args([
            "-vf",
            &format!("select='gt(scene,{threshold:.3})',showinfo"),
            "-an",
            "-f",
            "null",
            "-",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .output()?;
    let log = String::from_utf8_lossy(&output.stderr);
    let mut cuts = Vec::new();
    for line in log.lines() {
        if let Some(idx) = line.find("pts_time:") {
            let val: String = line[idx + 9..]
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            if let Ok(secs) = val.parse::<f64>() {
                let us = (secs * 1_000_000.0).round() as i64;
                if us > 0 {
                    cuts.push(us);
                }
            }
        }
    }
    cuts.sort_unstable();
    cuts.dedup();
    Ok(cuts)
}

/// Scene-aware sampling: opening, scene boundaries and midpoints, closing CTA.
pub fn scene_sample_times(meta: &Value, cuts: &[i64], max_frames: u32) -> Vec<i64> {
    let dur = duration_us(meta).max(1);
    let mut times: Vec<i64> = vec![0, dur / 2, (dur - 100_000).max(0)];
    let mut boundaries = vec![0i64];
    boundaries.extend(cuts.iter().copied().filter(|c| *c > 0 && *c < dur));
    boundaries.push(dur);
    boundaries.sort_unstable();
    boundaries.dedup();
    for pair in boundaries.windows(2) {
        let (s, e) = (pair[0], pair[1]);
        if e - s > 250_000 {
            times.push(s + ((e - s) * 1 / 8).max(80_000));
            times.push(s + (e - s) / 2);
            times.push(e - ((e - s) / 8).max(80_000));
        }
    }
    times.sort_unstable();
    let min_gap = 60_000;
    let mut deduped = Vec::new();
    for t in times {
        if t >= 0 && t < dur && deduped.last().is_none_or(|last| t - *last >= min_gap) {
            deduped.push(t);
        }
    }
    let limit = max_frames.clamp(1, 32) as usize;
    if deduped.len() <= limit {
        return deduped;
    }
    let mut selected = vec![deduped[0], *deduped.last().unwrap()];
    let inner = &deduped[1..deduped.len() - 1];
    let need = limit.saturating_sub(2);
    if need > 0 && !inner.is_empty() {
        for i in 0..need {
            let idx = ((i as f64 + 0.5) * inner.len() as f64 / need as f64).floor() as usize;
            selected.push(inner[idx.min(inner.len() - 1)]);
        }
    }
    selected.sort_unstable();
    selected.dedup();
    selected
}

#[allow(clippy::too_many_arguments)]
fn make_observation(
    project: &Project,
    artifact: &StudioRenderArtifact,
    media_kind: &str,
    timestamp_us: i64,
    range_end_us: Option<i64>,
    frame_width: u32,
    frame_height: u32,
    artifact_path: &Path,
    observation_source: &str,
    capture_status: &str,
    stale: bool,
    frame_times_us: Vec<i64>,
    frame_count: u32,
    metadata: Value,
) -> AppResult<StudioObservation> {
    let sha = file_sha256(artifact_path)?;
    let seed = format!(
        "{}:{}:{}:{}:{}:{}",
        project.id, artifact.id, media_kind, timestamp_us, frame_width, sha
    );
    let id = format!("sobs_{}", &sha256_hex(seed.as_bytes())[..20]);
    Ok(StudioObservation {
        id,
        project_id: project.id.clone(),
        engine_id: artifact.engine_id.clone(),
        source_revision: artifact
            .source_revision_id
            .clone()
            .unwrap_or_else(|| artifact.source_digest.chars().take(12).collect()),
        source_digest: artifact.source_digest.clone(),
        render_job_id: artifact.render_job_id.clone(),
        render_artifact_id: artifact.id.clone(),
        timestamp_us,
        range_end_us,
        resolution: format!("{frame_width}x{frame_height} (review low-resolution extraction)"),
        frame_width,
        frame_height,
        observation_type: media_kind.into(),
        capture_status: capture_status.into(),
        observation_source: observation_source.into(),
        artifact_path: artifact_path.to_string_lossy().into_owned(),
        artifact_sha256: sha,
        preview_quality: "review_low".into(),
        stale,
        observed_at: now_iso(),
        frame_times_us,
        frame_count,
        metadata,
    })
}

fn clamp_timestamp(meta: &Value, time_us: i64) -> AppResult<i64> {
    let dur = duration_us(meta).max(0);
    if time_us < 0 || time_us > dur {
        return Err(AppError::Validation(format!(
            "Timestamp {time_us}us is outside rendered video duration 0..={dur}us"
        )));
    }
    Ok(if dur > 0 && time_us >= dur {
        (dur - 100_000).max(0)
    } else {
        time_us
    })
}

pub fn capture_frame(
    db: &Database,
    paths: &AppPaths,
    project: &Project,
    artifact_id: Option<&str>,
    time_us: i64,
    budget: &StudioReviewBudget,
    cancel: Option<&AtomicBool>,
) -> AppResult<StudioObservation> {
    studio_check_cancel(cancel)?;
    let artifact = require_artifact(db, &project.id, artifact_id)?;
    let output = artifact.output_path.as_deref().unwrap();
    let meta = probe_video_meta(Path::new(output))?;
    let t = clamp_timestamp(&meta, time_us)?;
    let w = meta.get("width").and_then(|v| v.as_u64()).unwrap_or(project_width(project)) as u32;
    let h = meta.get("height").and_then(|v| v.as_u64()).unwrap_or(1080) as u32;
    let (tw, th) = scaled_dims(w, h, budget.max_review_max_edge);
    let cache = project_cache_dir(paths, &project.id)?.join(&artifact.id);
    fs::create_dir_all(&cache)?;
    let frame_path = cache.join(format!("frame_{t}_{tw}.jpg"));
    if !frame_path.is_file() || fs::metadata(&frame_path).map(|m| m.len() < 200).unwrap_or(true) {
        let args = vec![
            "-v".into(), "error".into(), "-y".into(),
            "-ss".into(), format!("{:.6}", t as f64 / 1_000_000.0),
            "-i".into(), output.to_string(),
            "-frames:v".into(), "1".into(),
            "-vf".into(), format!("scale={tw}:{th}"),
            "-q:v".into(), "3".into(),
            frame_path.to_string_lossy().into_owned(),
        ];
        run_ffmpeg_cancellable(&args, cancel, &cache.join("frame.log"))?;
        if !frame_path.is_file() || fs::metadata(&frame_path)?.len() < 200 {
            return Err(AppError::Process(format!(
                "FFmpeg produced no frame at {t}us from render artifact {}",
                artifact.id
            )));
        }
    }
    let stale = artifact_is_stale(db, project, &artifact);
    make_observation(
        project,
        &artifact,
        "frame",
        t,
        None,
        tw,
        th,
        &frame_path,
        "studio_render_artifact_ffmpeg",
        "captured",
        stale,
        vec![t],
        1,
        json!({
            "sourceRevisionStale": stale,
            "sourceRevisionId": artifact.source_revision_id,
            "renderQuality": artifact.quality,
            "outputDurationUs": duration_us(&meta),
        }),
    )
}

fn project_width(project: &Project) -> u64 {
    let _ = project;
    1920
}

pub fn capture_frame_sequence(
    db: &Database,
    paths: &AppPaths,
    project: &Project,
    artifact_id: Option<&str>,
    times_us: Option<Vec<i64>>,
    budget: &StudioReviewBudget,
    cancel: Option<&AtomicBool>,
) -> AppResult<Vec<StudioObservation>> {
    let artifact = require_artifact(db, &project.id, artifact_id)?;
    let output = artifact.output_path.as_deref().unwrap();
    let meta = probe_video_meta(Path::new(output))?;
    let times = match times_us {
        Some(t) if !t.is_empty() => t,
        _ => {
            let cuts = detect_scene_cuts(Path::new(output), 0.3).unwrap_or_default();
            scene_sample_times(&meta, &cuts, budget.max_observed_frames)
        }
    };
    let mut out = Vec::new();
    for t in times.into_iter().take(budget.max_observed_frames.max(1) as usize) {
        out.push(capture_frame(db, paths, project, Some(&artifact.id), t, budget, cancel)?);
    }
    Ok(out)
}

pub fn capture_contact_sheet(
    db: &Database,
    paths: &AppPaths,
    project: &Project,
    artifact_id: Option<&str>,
    times_us: Option<Vec<i64>>,
    budget: &StudioReviewBudget,
    cancel: Option<&AtomicBool>,
) -> AppResult<(StudioObservation, Vec<StudioObservation>)> {
    studio_check_cancel(cancel)?;
    let artifact = require_artifact(db, &project.id, artifact_id)?;
    let output = artifact.output_path.as_deref().unwrap();
    let meta = probe_video_meta(Path::new(output))?;
    let times = match times_us {
        Some(t) if !t.is_empty() => {
            let mut v = t;
            v.truncate(budget.max_observed_frames.max(1) as usize);
            v
        }
        _ => {
            let cuts = detect_scene_cuts(Path::new(output), 0.3).unwrap_or_default();
            scene_sample_times(&meta, &cuts, budget.max_observed_frames.min(12))
        }
    };
    if times.is_empty() {
        return Err(AppError::Validation("No sample timestamps available".into()));
    }
    let mut frames = Vec::new();
    for t in &times {
        frames.push(capture_frame(db, paths, project, Some(&artifact.id), *t, budget, cancel)?);
    }
    let cache = project_cache_dir(paths, &project.id)?.join(&artifact.id);
    let sheet_path = cache.join(format!(
        "sheet_{}_{}_{}.jpg",
        frames[0].frame_width,
        times.first().unwrap(),
        times.last().unwrap()
    ));
    let cols = 3usize.min(frames.len());
    let rows = frames.len().div_ceil(cols);
    if !sheet_path.is_file() {
        if frames.len() == 1 {
            fs::copy(&frames[0].artifact_path, &sheet_path)?;
        } else {
            let total = cols * rows;
            let mut args: Vec<String> = vec!["-v".into(), "error".into(), "-y".into()];
            for i in 0..total {
                args.push("-i".into());
                args.push(frames[i.min(frames.len() - 1)].artifact_path.clone());
            }
            let mut filters: Vec<String> = Vec::new();
            for i in 0..total {
                filters.push(format!("[{i}:v]scale=320:-2,setsar=1[s{i}]"));
            }
            let mut row_labels = Vec::new();
            for r in 0..rows {
                let mut inputs = String::new();
                for c in 0..cols {
                    inputs.push_str(&format!("[s{}]", r * cols + c));
                }
                let label = format!("r{r}");
                filters.push(format!("{inputs}hstack=inputs={cols}[{label}]"));
                row_labels.push(label);
            }
            if rows == 1 {
                let first = row_labels[0].clone();
                let last = filters.len() - 1;
                filters[last] = filters[last].replace(&format!("[{first}]"), "[out]");
            } else {
                let joined: String = row_labels.iter().map(|l| format!("[{l}]")).collect();
                filters.push(format!("{joined}vstack=inputs={rows}[out]"));
            }
            args.push("-filter_complex".into());
            args.push(filters.join(";"));
            args.extend(["-map".into(), "[out]".into(), "-frames:v".into(), "1".into(), "-q:v".into(), "3".into()]);
            args.push(sheet_path.to_string_lossy().into_owned());
            run_ffmpeg_cancellable(&args, cancel, &cache.join("sheet.log"))?;
        }
    }
    let stale = artifact_is_stale(db, project, &artifact);
    let w = frames[0].frame_width;
    let h = frames[0].frame_height;
    let sheet = make_observation(
        project,
        &artifact,
        "contact_sheet",
        times[0],
        Some(*times.last().unwrap()),
        w,
        h,
        &sheet_path,
        "studio_render_artifact_ffmpeg",
        "captured",
        stale,
        times.clone(),
        times.len() as u32,
        json!({
            "grid": format!("{cols}x{rows}"),
            "frameObservationIds": frames.iter().map(|f| f.id.clone()).collect::<Vec<_>>(),
            "frameArtifactPaths": frames.iter().map(|f| f.artifact_path.clone()).collect::<Vec<_>>(),
            "sourceRevisionId": artifact.source_revision_id,
        }),
    )?;
    Ok((sheet, frames))
}

pub fn capture_segment(
    db: &Database,
    paths: &AppPaths,
    project: &Project,
    artifact_id: Option<&str>,
    start_us: i64,
    end_us: i64,
    budget: &StudioReviewBudget,
    cancel: Option<&AtomicBool>,
) -> AppResult<StudioObservation> {
    studio_check_cancel(cancel)?;
    let artifact = require_artifact(db, &project.id, artifact_id)?;
    let output = artifact.output_path.as_deref().unwrap();
    let meta = probe_video_meta(Path::new(output))?;
    let dur_total = duration_us(&meta);
    let start = start_us.clamp(0, dur_total);
    let end = end_us.clamp(start, dur_total);
    if end <= start {
        return Err(AppError::Validation("Segment range is empty or outside video duration".into()));
    }
    if end - start > 30_000_000 {
        return Err(AppError::Validation("Studio preview segments are capped at 30 seconds".into()));
    }
    let (tw, th) = scaled_dims(
        meta.get("width").and_then(|v| v.as_u64()).unwrap_or(1920) as u32,
        meta.get("height").and_then(|v| v.as_u64()).unwrap_or(1080) as u32,
        budget.max_review_max_edge,
    );
    let cache = project_cache_dir(paths, &project.id)?.join(&artifact.id);
    fs::create_dir_all(&cache)?;
    let seg_path = cache.join(format!("segment_{start}_{end}_{tw}.mp4"));
    if !seg_path.is_file() {
        let tmp = seg_path.with_extension("tmp.mp4");
        let args = vec![
            "-v".into(), "error".into(), "-y".into(),
            "-ss".into(), format!("{:.6}", start as f64 / 1_000_000.0),
            "-t".into(), format!("{:.6}", (end - start) as f64 / 1_000_000.0),
            "-i".into(), output.to_string(),
            "-map".into(), "0:v:0".into(),
            "-map".into(), "0:a?".into(),
            "-vf".into(), format!("scale={tw}:{th}"),
            "-c:v".into(), "libx264".into(),
            "-preset".into(), "ultrafast".into(),
            "-crf".into(), "30".into(),
            "-pix_fmt".into(), "yuv420p".into(),
            "-c:a".into(), "aac".into(),
            "-b:a".into(), "96k".into(),
            "-movflags".into(), "+faststart".into(),
            tmp.to_string_lossy().into_owned(),
        ];
        run_ffmpeg_cancellable(&args, cancel, &cache.join("segment.log"))?;
        crate::video_editor::render::verify_exported_file(&tmp, true)?;
        let _ = fs::rename(&tmp, &seg_path);
    }
    let stale = artifact_is_stale(db, project, &artifact);
    make_observation(
        project,
        &artifact,
        "segment",
        start,
        Some(end),
        tw,
        th,
        &seg_path,
        "studio_render_artifact_ffmpeg",
        "captured",
        stale,
        vec![start, end],
        1,
        json!({
            "durationUs": end - start,
            "sourceRevisionId": artifact.source_revision_id,
        }),
    )
}

pub fn compare_renders(
    db: &Database,
    paths: &AppPaths,
    project: &Project,
    from_artifact_id: &str,
    to_artifact_id: &str,
    time_us: Option<i64>,
    budget: &StudioReviewBudget,
    cancel: Option<&AtomicBool>,
) -> AppResult<StudioFrameComparison> {
    let from = studio_artifact(db, &project.id, from_artifact_id)?;
    let to = studio_artifact(db, &project.id, to_artifact_id)?;
    let from_meta = probe_video_meta(Path::new(from.output_path.as_deref().unwrap_or("")))?;
    let to_meta = probe_video_meta(Path::new(to.output_path.as_deref().unwrap_or("")))?;
    let default_t = (duration_us(&from_meta).min(duration_us(&to_meta)) / 2).max(0);
    let t = time_us.unwrap_or(default_t);
    let before = capture_frame(db, paths, project, Some(&from.id), t.min(duration_us(&from_meta).saturating_sub(100_000).max(0)), budget, cancel)?;
    let after = capture_frame(db, paths, project, Some(&to.id), t.min(duration_us(&to_meta).saturating_sub(100_000).max(0)), budget, cancel)?;
    if before.frame_width != after.frame_width || before.frame_height != after.frame_height {
        return Err(AppError::Validation(
            "Compared render frames have different dimensions; compare same resolution renders".into(),
        ));
    }
    // Re-extract at matched timestamp with the same max-edge scaling used by before.
    let after = if after.timestamp_us != before.timestamp_us {
        capture_frame(db, paths, project, Some(&to.id), before.timestamp_us.min(duration_us(&to_meta).saturating_sub(100_000).max(0)), budget, cancel)?
    } else {
        after
    };
    let b_rgb = decode_image_rgb(Path::new(&before.artifact_path), before.frame_width, before.frame_height)?;
    let a_rgb = decode_image_rgb(Path::new(&after.artifact_path), after.frame_width, after.frame_height)?;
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
    Ok(StudioFrameComparison {
        project_id: project.id.clone(),
        from_artifact_id: from.id.clone(),
        to_artifact_id: to.id.clone(),
        timestamp_us: before.timestamp_us,
        before,
        after,
        mean_absolute_pixel_diff: sum as f64 / len.max(1) as f64,
        max_channel_diff: max_ch,
        changed_pixel_ratio: changed as f64 / len.max(1) as f64,
    })
}

/// Lightweight metadata observation (no frame capture).
pub fn metadata_observation(
    db: &Database,
    project: &Project,
    artifact: &StudioRenderArtifact,
) -> AppResult<Value> {
    let meta = probe_video_meta(Path::new(artifact.output_path.as_deref().unwrap_or("")))?;
    Ok(json!({
        "projectId": project.id,
        "engineId": artifact.engine_id,
        "sourceRevision": artifact.source_revision_id,
        "sourceDigest": artifact.source_digest,
        "renderJobId": artifact.render_job_id,
        "renderArtifactId": artifact.id,
        "timestampUs": 0,
        "observationType": "metadata",
        "captureStatus": "captured",
        "observationSource": "ffprobe_render_artifact",
        "stale": artifact_is_stale(db, project, artifact),
        "resolution": format!("{}x{}", meta.get("width").and_then(|v| v.as_u64()).unwrap_or(0), meta.get("height").and_then(|v| v.as_u64()).unwrap_or(0)),
        "frameWidth": meta.get("width").and_then(|v| v.as_u64()).unwrap_or(0),
        "frameHeight": meta.get("height").and_then(|v| v.as_u64()).unwrap_or(0),
        "metadata": meta,
    }))
}

pub fn quick_pixel_checks(observation: &StudioObservation) -> AppResult<(f64, f64, f64, f64, f64)> {
    let rgb = decode_image_rgb(
        Path::new(&observation.artifact_path),
        observation.frame_width,
        observation.frame_height,
    )?;
    Ok(pixel_stats(&rgb))
}

#[allow(dead_code)]
pub fn touch_disk_usage(dir: &Path) -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                total += touch_disk_usage(&p);
            } else if let Ok(m) = p.metadata() {
                total += m.len();
            }
        }
    }
    total
}

#[allow(dead_code)]
pub fn new_observation_id() -> String {
    new_id("sobs")
}

#[allow(dead_code)]
pub fn ffmpeg_timeout_note() -> Duration {
    Duration::from_secs(600)
}
