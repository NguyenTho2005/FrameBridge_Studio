//! Real preview observation engine for the NLE.
//!
//! Every observation renders the current timeline revision with the existing
//! single-FFmpeg timeline composer at a bounded low resolution, caches the preview
//! content-addressed by revision+digest, and extracts frames/contact sheets/segments
//! from that real render. Placeholder or stale images are never returned.
use super::{check_cancel, now_iso, ReviewBudget, Observation, ResourceUsage};
use crate::error::{AppError, AppResult};
use crate::paths::resolve_executable;
use crate::video_editor::render::{build_ffmpeg_command_args, verify_exported_file};
use crate::paths::validate_clean_subpath;
use crate::video_editor::security::NlePaths;
use crate::video_editor::storage::NleDatabase;
use crate::video_editor::types::{
    ClipKind, NleMediaAsset, NleProject, NleRenderRequest, RationalFps, TrackKind, US_PER_SEC,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct PreviewCache {
    pub key: String,
    pub dir: PathBuf,
    pub video_path: PathBuf,
    pub audio_path: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
    pub fps: RationalFps,
    pub duration_us: i64,
    pub revision: i64,
    pub cache_hit: bool,
    pub audio_status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactSheetResult {
    pub project_id: String,
    pub timeline_revision: i64,
    pub sheet: Observation,
    pub frames: Vec<Observation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameComparison {
    pub project_id: String,
    pub before_timestamp_us: i64,
    pub after_timestamp_us: i64,
    pub before: Observation,
    pub after: Observation,
    pub width: u32,
    pub height: u32,
    pub mean_absolute_pixel_diff: f64,
    pub max_channel_diff: u8,
    pub changed_pixel_ratio: f64,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn file_sha256(path: &Path) -> AppResult<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn reviews_root(paths: &NlePaths) -> PathBuf {
    paths.cache_root.join("reviews")
}

fn project_review_cache(db: &NleDatabase, project_id: &str) -> AppResult<PathBuf> {
    let rel = validate_clean_subpath(project_id)?;
    Ok(reviews_root(&db.paths).join(rel))
}

fn dir_size(path: &Path) -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                total += dir_size(&p);
            } else if let Ok(meta) = p.metadata() {
                total += meta.len();
            }
        }
    }
    total
}

fn enforce_quota(root: &Path, max_mb: u32, keep_dir: &Path) {
    let quota = (max_mb as u64).saturating_mul(1024 * 1024);
    if dir_size(root) <= quota || !root.is_dir() {
        return;
    }
    let mut dirs: Vec<(std::time::SystemTime, PathBuf, u64)> = Vec::new();
    // project dirs -> content-addressed artifact dirs
    if let Ok(projects) = fs::read_dir(root) {
        for proj in projects.flatten() {
            if let Ok(entries) = fs::read_dir(proj.path()) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() && p != keep_dir {
                        let mtime = entry
                            .metadata()
                            .and_then(|m| m.modified())
                            .unwrap_or(std::time::UNIX_EPOCH);
                        dirs.push((mtime, p.clone(), dir_size(&p)));
                    }
                }
            }
        }
    }
    dirs.sort_by_key(|(mtime, _, _)| *mtime);
    let mut total = dir_size(root);
    for (_, path, len) in dirs {
        if total <= quota {
            break;
        }
        if fs::remove_dir_all(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

pub fn run_ffmpeg_cancellable(
    args: &[String],
    cancel: Option<&AtomicBool>,
    log_path: &Path,
) -> AppResult<()> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("FFmpeg is required for review observations".into()))?;
    check_cancel(cancel)?;
    if let Some(parent) = log_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let log = fs::File::create(log_path)?;
    let log_err = log.try_clone()?;
    let mut child = Command::new(ffmpeg)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log_err))
        .spawn()?;
    let started = Instant::now();
    loop {
        if check_cancel(cancel).is_err() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(AppError::Process("Review cancelled by user".into()));
        }
        match child.try_wait()? {
            Some(status) => {
                if status.success() {
                    return Ok(());
                }
                let log_text = fs::read_to_string(log_path).unwrap_or_default();
                let tail: String = log_text
                    .chars()
                    .rev()
                    .take(800)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect();
                return Err(AppError::Process(format!("FFmpeg failed: {}", tail.trim())));
            }
            None => {
                if started.elapsed() > Duration::from_secs(600) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(AppError::Process("FFmpeg observation timed out".into()));
                }
                std::thread::sleep(Duration::from_millis(35));
            }
        }
    }
}

fn timeline_and_assets_digest(
    project: &NleProject,
    assets: &[NleMediaAsset],
    max_edge: u32,
) -> AppResult<String> {
    let mut hasher = Sha256::new();
    hasher.update(project.id.as_bytes());
    hasher.update(project.revision.to_le_bytes().as_slice());
    hasher.update(serde_json::to_vec(&project.timeline)?);
    let mut sorted: Vec<&NleMediaAsset> = assets.iter().collect();
    sorted.sort_by(|a, b| a.id.cmp(&b.id));
    for a in sorted {
        hasher.update(a.id.as_bytes());
        hasher.update(a.kind.as_bytes());
        hasher.update(a.source_path.as_bytes());
        hasher.update(a.file_size.to_le_bytes().as_slice());
        if let Ok(meta) = fs::metadata(&a.source_path) {
            if let Ok(mod_time) = meta.modified() {
                if let Ok(dur) = mod_time.duration_since(std::time::UNIX_EPOCH) {
                    hasher.update(dur.as_nanos().to_le_bytes());
                }
            }
            hasher.update(meta.len().to_le_bytes());
        } else {
            hasher.update(b"missing");
        }
    }
    hasher.update(max_edge.to_le_bytes());
    Ok(hex::encode(hasher.finalize()))
}

fn preview_dimensions(w: u32, h: u32, max_edge: u32) -> (u32, u32) {
    let max_edge = max_edge.clamp(160, 1280);
    let w = w.max(2) as f64;
    let h = h.max(2) as f64;
    let scale = (max_edge as f64 / w.max(h)).min(1.0);
    let even = |v: f64| -> u32 {
        let n = (v * scale).round() as u32;
        (n.max(16) / 2) * 2
    };
    (even(w), even(h))
}

fn preview_fps(fps: RationalFps) -> RationalFps {
    let f = fps.as_f64();
    if !(1.0..=60.0).contains(&f) {
        RationalFps { num: 15, den: 1 }
    } else if fps.den == 1 || fps.den == 1001 {
        fps
    } else {
        RationalFps { num: fps.num.max(1), den: fps.den.max(1) }
    }
}

fn base_render_request(
    project: &NleProject,
    width: u32,
    height: u32,
    fps: RationalFps,
    format: &str,
    audio: bool,
) -> NleRenderRequest {
    NleRenderRequest {
        project_id: project.id.clone(),
        output_path: String::new(),
        format: format.into(),
        width,
        height,
        fps,
        video_codec: if audio { "h264".into() } else { "h264".into() },
        audio_codec: if audio { Some("aac".into()) } else { None },
        preset: "fast".into(),
        video_bitrate_kbps: None,
        audio_bitrate_kbps: Some(96),
        crf: Some(32),
        use_hardware: false,
        burn_subtitles: true,
        transparent_alpha: false,
        range_start_us: None,
        range_end_us: None,
    }
}

fn asset_map(assets: &[NleMediaAsset]) -> HashMap<String, NleMediaAsset> {
    assets.iter().map(|a| (a.id.clone(), a.clone())).collect()
}

fn timeline_has_clips(project: &NleProject) -> bool {
    project
        .timeline
        .tracks
        .iter()
        .any(|t| t.clips.iter().any(|c| c.enabled))
}

fn timeline_has_audible_audio(project: &NleProject, assets: &HashMap<String, NleMediaAsset>) -> bool {
    let any_solo = project
        .timeline
        .tracks
        .iter()
        .any(|t| t.solo && matches!(t.kind, TrackKind::Audio | TrackKind::Video));
    for track in &project.timeline.tracks {
        if track.muted || (any_solo && !track.solo) {
            continue;
        }
        for clip in &track.clips {
            if !clip.enabled
                || clip.audio.muted
                || !matches!(track.kind, TrackKind::Audio | TrackKind::Video)
            {
                continue;
            }
            if let Some(aid) = &clip.asset_id {
                if let Some(asset) = assets.get(aid) {
                    if asset.audio_codec.is_some() && Path::new(&asset.source_path).is_file() {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Ensures a real low-resolution rendered preview exists for the current timeline revision.
pub fn ensure_preview(
    db: &NleDatabase,
    project: &NleProject,
    assets: &[NleMediaAsset],
    budget: &ReviewBudget,
    cancel: Option<&AtomicBool>,
) -> AppResult<PreviewCache> {
    if !timeline_has_clips(project) || project.timeline.duration_us <= 0 {
        return Err(AppError::Validation(
            "Timeline is empty — there is no rendered preview to observe".into(),
        ));
    }
    let digest = timeline_and_assets_digest(project, assets, budget.max_preview_max_edge)?;
    let key = digest[..24].to_string();
    let dir = project_review_cache(db, &project.id)?.join(format!("rev{}-{}", project.revision, key));
    let video_path = dir.join("preview.mp4");
    let audio_path = dir.join("audio.wav");
    let meta_path = dir.join("meta.json");
    let (width, height) = preview_dimensions(project.timeline.width, project.timeline.height, budget.max_preview_max_edge);
    let fps = preview_fps(project.timeline.fps);

    if let Ok(raw) = fs::read_to_string(&meta_path) {
        if let Ok(meta) = serde_json::from_str::<Value>(&raw) {
            let meta_rev = meta.get("timeline_revision").and_then(|v| v.as_i64());
            let meta_digest = meta.get("digest").and_then(|v| v.as_str());
            if meta_rev == Some(project.revision)
                && meta_digest == Some(digest.as_str())
                && video_path.is_file()
                && fs::metadata(&video_path).map(|m| m.len() > 500).unwrap_or(false)
            {
                let audio_ok = meta.get("audio_status").and_then(|v| v.as_str()) == Some("rendered")
                    && audio_path.is_file();
                return Ok(PreviewCache {
                    key,
                    dir,
                    video_path,
                    audio_path: audio_ok.then_some(audio_path),
                    width,
                    height,
                    fps,
                    duration_us: project.timeline.duration_us,
                    revision: project.revision,
                    cache_hit: true,
                    audio_status: meta
                        .get("audio_status")
                        .and_then(|v| v.as_str())
                        .unwrap_or("none")
                        .to_string(),
                });
            }
        }
    }

    // Old/stale content at this location is invalidated and re-rendered, never reused.
    if dir.exists() {
        let _ = fs::remove_dir_all(&dir);
    }
    let staging = dir.join("stage");
    fs::create_dir_all(&staging)?;
    let map = asset_map(assets);
    let want_audio = timeline_has_audible_audio(project, &map);
    let staged = staging.join("preview.mp4");
    let mut req = base_render_request(project, width, height, fps, "mp4", want_audio);
    let mut audio_status = if want_audio { "rendered" } else { "no_audio_clips" }.to_string();
    let (args, _) = match build_ffmpeg_command_args(&project.timeline, &map, &req, "libx264", want_audio.then_some("aac"), &staging, &staged) {
        Ok(v) => v,
        Err(e) if want_audio && e.to_string().contains("Speed curve audio retiming is unavailable") => {
            // Preserve real video observation while honestly recording audio rendering limitation.
            audio_status = "unsupported_speed_ramp_audio".into();
            req.audio_codec = None;
            build_ffmpeg_command_args(&project.timeline, &map, &req, "libx264", None, &staging, &staged)?
        }
        Err(e) => return Err(e),
    };
    run_ffmpeg_cancellable(&args, cancel, &dir.join("render.log"))?;
    verify_exported_file(&staged, true)?;
    if fs::rename(&staged, &video_path).is_err() {
        fs::copy(&staged, &video_path)?;
        let _ = fs::remove_file(&staged);
    }
    let mut audio_status = audio_status;
    // Render a lossless WAV of the real timeline audio mix for accurate measurements.
    if want_audio && audio_status == "rendered" {
        let audio_stage = staging.join("audio.wav");
        let audio_req = NleRenderRequest {
            format: "wav".into(),
            output_path: String::new(),
            video_codec: "pcm_s16le".into(),
            audio_codec: Some("pcm_s16le".into()),
            crf: None,
            burn_subtitles: false,
            ..base_render_request(project, width, height, fps, "wav", true)
        };
        match build_ffmpeg_command_args(&project.timeline, &map, &audio_req, "libx264", Some("pcm_s16le"), &staging, &audio_stage) {
            Ok((audio_args, _)) => match run_ffmpeg_cancellable(&audio_args, cancel, &dir.join("audio.log")) {
                Ok(()) => match verify_exported_file(&audio_stage, false) {
                    Ok(_) => {
                        if fs::rename(&audio_stage, &audio_path).is_err() {
                            fs::copy(&audio_stage, &audio_path)?;
                            let _ = fs::remove_file(&audio_stage);
                        }
                    }
                    Err(_) => audio_status = "audio_measurement_failed".into(),
                },
                Err(_) => audio_status = "audio_measurement_failed".into(),
            },
            Err(_) => audio_status = "audio_measurement_failed".into(),
        }
    }
    let _ = fs::remove_dir_all(&staging);
    super::save_json_artifact(
        &meta_path,
        &json!({
            "project_id": project.id,
            "timeline_revision": project.revision,
            "digest": digest,
            "key": key,
            "width": width,
            "height": height,
            "fps": { "num": fps.num, "den": fps.den },
            "duration_us": project.timeline.duration_us,
            "audio_status": audio_status,
            "created_at": now_iso(),
        }),
    )?;
    enforce_quota(&reviews_root(&db.paths), budget.max_temp_disk_mb, &dir);
    let audio_ok = audio_status == "rendered" && audio_path.is_file();
    Ok(PreviewCache {
        key,
        dir,
        video_path,
        audio_path: audio_ok.then_some(audio_path),
        width,
        height,
        fps,
        duration_us: project.timeline.duration_us,
        revision: project.revision,
        cache_hit: false,
        audio_status,
    })
}

pub fn resolve_range(project: &NleProject, args: &Value) -> AppResult<(i64, i64)> {
    let duration = project.timeline.duration_us.max(0);
    if let Some(clip_id) = args.get("clip_id").and_then(|v| v.as_str()) {
        let clip = project
            .timeline
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .find(|c| c.id == clip_id)
            .ok_or_else(|| AppError::NotFound(format!("Clip '{clip_id}' not found in project")))?;
        return Ok((clip.start_us.clamp(0, duration), clip.end_us().clamp(0, duration)));
    }
    let start = args.get("start_us").and_then(|v| v.as_i64()).unwrap_or(0).max(0);
    let end = args.get("end_us").and_then(|v| v.as_i64()).unwrap_or(duration);
    if end <= start || start > duration {
        return Err(AppError::Validation(format!(
            "Invalid review range: start_us={start}, end_us={end}, timeline duration={duration}"
        )));
    }
    Ok((start.clamp(0, duration), end.clamp(0, duration)))
}

fn validate_time(project: &NleProject, time_us: i64) -> AppResult<i64> {
    let duration = project.timeline.duration_us.max(0);
    if time_us < 0 || time_us > duration {
        return Err(AppError::Validation(format!(
            "Timestamp {time_us}us is outside timeline range 0..={duration}us"
        )));
    }
    let frame = project.timeline.fps.frame_duration_us().max(1);
    if duration == 0 {
        return Ok(0);
    }
    if time_us >= duration {
        Ok((duration - frame).max(0))
    } else {
        Ok(time_us)
    }
}

fn make_observation(
    project_id: &str,
    revision: i64,
    timestamp_us: i64,
    range_end_us: Option<i64>,
    width: u32,
    height: u32,
    media_kind: &str,
    artifact_path: &Path,
    source: &str,
    rendering_status: &str,
    cache_hit: bool,
    frame_times_us: Vec<i64>,
    frame_count: u32,
    metadata: Value,
) -> AppResult<Observation> {
    let sha = file_sha256(artifact_path)?;
    let id_seed = format!("{project_id}:{revision}:{media_kind}:{timestamp_us}:{sha}");
    let id_hash = sha256_hex(id_seed.as_bytes());
    Ok(Observation {
        id: format!("obs_{}", &id_hash[..20]),
        project_id: project_id.to_string(),
        timeline_revision: revision,
        timestamp_us,
        range_end_us,
        resolution: format!("{width}x{height} (review low-resolution render)"),
        frame_width: width,
        frame_height: height,
        preview_quality: "review_low".into(),
        rendering_status: rendering_status.into(),
        observation_source: source.into(),
        media_kind: media_kind.into(),
        artifact_path: artifact_path.to_string_lossy().into_owned(),
        artifact_sha256: sha,
        cache_hit,
        stale: false,
        observed_at: now_iso(),
        frame_times_us,
        frame_count,
        metadata,
    })
}

pub fn capture_frame(
    db: &NleDatabase,
    project: &NleProject,
    assets: &[NleMediaAsset],
    time_us: i64,
    budget: &ReviewBudget,
    cancel: Option<&AtomicBool>,
) -> AppResult<Observation> {
    check_cancel(cancel)?;
    let t = validate_time(project, time_us)?;
    let preview = ensure_preview(db, project, assets, budget, cancel)?;
    let frame_path = preview.dir.join(format!("frame_{t}.jpg"));
    let had_frame = frame_path.is_file() && fs::metadata(&frame_path).map(|m| m.len() > 200).unwrap_or(false);
    if !had_frame {
        if resolve_executable("ffmpeg").is_none() {
            return Err(AppError::Unavailable("FFmpeg is required for frame capture".into()));
        }
        let secs = t as f64 / US_PER_SEC as f64;
        let args = vec![
            "-v".into(), "error".into(), "-y".into(),
            "-ss".into(), format!("{secs:.6}"),
            "-i".into(), preview.video_path.to_string_lossy().into_owned(),
            "-frames:v".into(), "1".into(),
            "-q:v".into(), "3".into(),
            frame_path.to_string_lossy().into_owned(),
        ];
        run_ffmpeg_cancellable(&args, cancel, &preview.dir.join("frame.log"))?;
        if !frame_path.is_file() || fs::metadata(&frame_path)?.len() < 200 {
            return Err(AppError::Process(format!(
                "Frame capture produced no image at {t}us (timeline revision {})",
                project.revision
            )));
        }
    }
    make_observation(
        &project.id,
        project.revision,
        t,
        None,
        preview.width,
        preview.height,
        "frame",
        &frame_path,
        "nle_timeline_render_ffmpeg",
        "rendered",
        had_frame && preview.cache_hit,
        vec![t],
        1,
        json!({
            "previewKey": preview.key,
            "previewCacheHit": preview.cache_hit,
            "previewAudioStatus": preview.audio_status,
            "pixelFormat": "jpeg-q3",
        }),
    )
}

pub fn capture_segment(
    db: &NleDatabase,
    project: &NleProject,
    assets: &[NleMediaAsset],
    start_us: i64,
    end_us: i64,
    budget: &ReviewBudget,
    cancel: Option<&AtomicBool>,
) -> AppResult<Observation> {
    check_cancel(cancel)?;
    let preview = ensure_preview(db, project, assets, budget, cancel)?;
    let start = start_us.clamp(0, project.timeline.duration_us);
    let end = end_us.clamp(start, project.timeline.duration_us);
    if end <= start {
        return Err(AppError::Validation("Segment range is empty".into()));
    }
    let dur_us = end - start;
    if dur_us > 30 * US_PER_SEC {
        return Err(AppError::Validation(
            "Review segment is capped at 30 seconds; sample bounded ranges instead of rendering long segments".into(),
        ));
    }
    let seg_path = preview.dir.join(format!("segment_{start}_{end}.mp4"));
    let had = seg_path.is_file() && fs::metadata(&seg_path).map(|m| m.len() > 500).unwrap_or(false);
    if !had {
        if resolve_executable("ffmpeg").is_none() {
            return Err(AppError::Unavailable("FFmpeg is required".into()));
        }
        let ss = start as f64 / US_PER_SEC as f64;
        let dur = dur_us as f64 / US_PER_SEC as f64;
        let tmp = seg_path.with_extension("tmp.mp4");
        let args = vec![
            "-v".into(), "error".into(), "-y".into(),
            "-ss".into(), format!("{ss:.6}"),
            "-t".into(), format!("{dur:.6}"),
            "-i".into(), preview.video_path.to_string_lossy().into_owned(),
            "-map".into(), "0:v:0".into(),
            "-map".into(), "0:a?".into(),
            "-c:v".into(), "libx264".into(),
            "-preset".into(), "ultrafast".into(),
            "-crf".into(), "30".into(),
            "-pix_fmt".into(), "yuv420p".into(),
            "-c:a".into(), "aac".into(),
            "-b:a".into(), "96k".into(),
            "-movflags".into(), "+faststart".into(),
            tmp.to_string_lossy().into_owned(),
        ];
        run_ffmpeg_cancellable(&args, cancel, &preview.dir.join("segment.log"))?;
        verify_exported_file(&tmp, true)?;
        let _ = fs::rename(&tmp, &seg_path);
    }
    make_observation(
        &project.id,
        project.revision,
        start,
        Some(end),
        preview.width,
        preview.height,
        "segment",
        &seg_path,
        "nle_timeline_render_ffmpeg",
        "rendered",
        had && preview.cache_hit,
        vec![start, end],
        1,
        json!({
            "previewKey": preview.key,
            "previewCacheHit": preview.cache_hit,
            "durationUs": dur_us,
            "previewAudioStatus": preview.audio_status,
        }),
    )
}

/// Scene-aware, bounded sampling derived from the real timeline structure: opening hook,
/// clip/scene starts, midpoints and ends, transition boundaries, keyframe boundaries, speed
/// curve points, text/subtitle boundaries, mask/effect clips, markers and closing scene.
pub fn scene_sample_times(project: &NleProject, max_frames: u32) -> Vec<i64> {
    let duration = project.timeline.duration_us.max(0);
    if duration <= 0 {
        return Vec::new();
    }
    let frame = project.timeline.fps.frame_duration_us().max(1);
    let mut times: Vec<i64> = Vec::new();
    let push = |v: &mut Vec<i64>, t: i64| {
        if t >= 0 && t < duration {
            v.push(t);
        }
    };
    // Opening hook and closing scene
    push(&mut times, 0);
    push(&mut times, (duration / 20).clamp(frame, 500_000));
    push(&mut times, duration.saturating_sub(frame).max(0));
    push(&mut times, (duration - (duration / 10).max(500_000)).max(0));
    for marker in &project.timeline.markers {
        push(&mut times, marker.time_us);
    }
    for track in &project.timeline.tracks {
        if !track.visible && !matches!(track.kind, TrackKind::Audio) {
            continue;
        }
        let mut clips: Vec<_> = track.clips.iter().filter(|c| c.enabled).collect();
        clips.sort_by_key(|c| c.start_us);
        for clip in clips {
            let start = clip.start_us;
            let end = clip.end_us();
            let mid = start + clip.duration_us / 2;
            push(&mut times, start);
            push(&mut times, (start + frame).min(mid));
            push(&mut times, mid);
            push(&mut times, (end - frame).max(start));
            if let Some(tr) = &clip.transition_in {
                push(&mut times, start + tr.duration_us / 2);
            }
            if let Some(tr) = &clip.transition_out {
                push(&mut times, end - tr.duration_us / 2);
            }
            for track_kf in &clip.keyframes {
                for k in &track_kf.keyframes {
                    push(&mut times, start + k.time_us);
                }
            }
            for pt in &clip.speed_ramp {
                let t = start + (clip.duration_us as f64 * pt.position.clamp(0.0, 1.0)).round() as i64;
                push(&mut times, t);
            }
            if clip.kind == ClipKind::Text {
                if clip.text.is_some() {
                    push(&mut times, start + (clip.duration_us / 4));
                    push(&mut times, start + (clip.duration_us * 3 / 4));
                }
            }
            if clip.kind == ClipKind::Subtitle {
                for cue in &clip.subtitles {
                    push(&mut times, start + cue.start_us);
                    push(&mut times, start + (cue.start_us + cue.end_us) / 2);
                    push(&mut times, start + cue.end_us);
                }
            }
            if !clip.masks.is_empty() || !clip.effects.is_empty() || clip.chroma_key.enabled {
                push(&mut times, start + clip.duration_us / 3);
                push(&mut times, start + clip.duration_us * 2 / 3);
            }
        }
    }
    times.sort_unstable();
    times.dedup();
    // Collapse timestamps closer than half a frame to keep captures meaningful.
    let mut deduped: Vec<i64> = Vec::new();
    for t in times {
        if deduped.last().is_none_or(|last| t - *last >= frame / 2) {
            deduped.push(t);
        }
    }
    let limit = max_frames.clamp(1, 64) as usize;
    if deduped.len() <= limit {
        return deduped;
    }
    // Preserve endpoints and distribute the rest evenly.
    let mut selected = Vec::with_capacity(limit);
    selected.push(deduped[0]);
    if limit > 1 {
        selected.push(*deduped.last().unwrap());
    }
    let interior = limit.saturating_sub(2);
    if interior > 0 && deduped.len() > 2 {
        let inner = &deduped[1..deduped.len() - 1];
        for i in 0..interior {
            let idx = ((i as f64 + 0.5) * inner.len() as f64 / interior as f64).floor() as usize;
            selected.push(inner[idx.min(inner.len() - 1)]);
        }
    }
    selected.sort_unstable();
    selected.dedup();
    selected
}

pub fn capture_contact_sheet(
    db: &NleDatabase,
    project: &NleProject,
    assets: &[NleMediaAsset],
    times: Option<Vec<i64>>,
    budget: &ReviewBudget,
    cancel: Option<&AtomicBool>,
) -> AppResult<ContactSheetResult> {
    check_cancel(cancel)?;
    let preview = ensure_preview(db, project, assets, budget, cancel)?;
    let mut sample_times = match times {
        Some(t) if !t.is_empty() => t,
        _ => scene_sample_times(project, budget.max_sampled_frames),
    };
    sample_times.sort_unstable();
    sample_times.dedup();
    sample_times.truncate(budget.max_sampled_frames.clamp(1, 24) as usize);
    if sample_times.is_empty() {
        return Err(AppError::Validation("No sample timestamps available".into()));
    }
    let mut frames = Vec::new();
    for t in &sample_times {
        frames.push(capture_frame(db, project, assets, *t, budget, cancel)?);
    }
    let sheet_path = preview
        .dir
        .join(format!("sheet_{}_{}.jpg", sample_times.first().unwrap(), sample_times.last().unwrap()));
    let had = sheet_path.is_file() && fs::metadata(&sheet_path).map(|m| m.len() > 500).unwrap_or(false);
    let cols = 3usize.min(frames.len());
    let rows = frames.len().div_ceil(cols);
    if !had {
        if frames.len() == 1 {
            fs::copy(&frames[0].artifact_path, &sheet_path)?;
        } else {
            if resolve_executable("ffmpeg").is_none() {
                return Err(AppError::Unavailable("FFmpeg is required".into()));
            }
            let total = cols * rows;
            let mut args: Vec<String> = vec!["-v".into(), "error".into(), "-y".into()];
            for i in 0..total {
                let src = &frames[i.min(frames.len() - 1)].artifact_path;
                args.push("-i".into());
                args.push(src.clone());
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
                // Rename single row output
                let first = row_labels[0].clone();
                let last = filters.len() - 1;
                filters[last] = filters[last].replace(&format!("[{first}]"), "[out]");
            } else {
                let joined: String = row_labels.iter().map(|l| format!("[{l}]")).collect();
                filters.push(format!("{joined}vstack=inputs={rows}[out]"));
            }
            args.push("-filter_complex".into());
            args.push(filters.join(";"));
            args.push("-map".into());
            args.push("[out]".into());
            args.push("-frames:v".into());
            args.push("1".into());
            args.push("-q:v".into());
            args.push("3".into());
            args.push(sheet_path.to_string_lossy().into_owned());
            run_ffmpeg_cancellable(&args, cancel, &preview.dir.join("sheet.log"))?;
            if !sheet_path.is_file() {
                return Err(AppError::Process("Contact sheet generation produced no image".into()));
            }
        }
    }
    let sheet = make_observation(
        &project.id,
        project.revision,
        sample_times[0],
        Some(*sample_times.last().unwrap()),
        preview.width,
        preview.height,
        "contact_sheet",
        &sheet_path,
        "nle_timeline_render_ffmpeg",
        "rendered",
        had && preview.cache_hit,
        sample_times.clone(),
        sample_times.len() as u32,
        json!({
            "previewKey": preview.key,
            "previewCacheHit": preview.cache_hit,
            "grid": format!("{cols}x{rows}"),
            "frameObservationIds": frames.iter().map(|f| f.id.clone()).collect::<Vec<_>>(),
            "frameArtifactPaths": frames.iter().map(|f| f.artifact_path.clone()).collect::<Vec<_>>(),
        }),
    )?;
    Ok(ContactSheetResult {
        project_id: project.id.clone(),
        timeline_revision: project.revision,
        sheet,
        frames,
    })
}

pub fn capture_export_frames(
    db: &NleDatabase,
    project: &NleProject,
    export_path: &str,
    times_us: &[i64],
    budget: &ReviewBudget,
) -> AppResult<Vec<Observation>> {
    // Authorization: only completed render outputs registered for this project may be observed.
    let canonical_target = fs::canonicalize(export_path)
        .map_err(|_| AppError::NotFound("Export file not found".into()))?;
    let jobs = db.list_render_jobs(Some(&project.id))?;
    let authorized = jobs.iter().any(|j| {
        j.status == "completed"
            && fs::canonicalize(&j.output_path)
                .map(|p| p == canonical_target)
                .unwrap_or(false)
    });
    if !authorized {
        return Err(AppError::PermissionDenied(
            "Only completed exports belonging to this project can be inspected".into(),
        ));
    }
    let cache_dir = project_review_cache(db, &project.id)?.join(format!(
        "export_{}",
        &file_sha256(&canonical_target)?[..16]
    ));
    fs::create_dir_all(&cache_dir)?;
    let meta = probe_video_meta(&canonical_target)?;
    let duration_us = ((meta.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0)) * US_PER_SEC as f64) as i64;
    let mut out = Vec::new();
    for raw_t in times_us.iter().take(budget.max_sampled_frames.clamp(1, 24) as usize) {
        let t = (*raw_t).clamp(0, duration_us.max(0).saturating_sub(1));
        let path = cache_dir.join(format!("frame_{t}.jpg"));
        if !path.is_file() {
            if resolve_executable("ffmpeg").is_none() {
                return Err(AppError::Unavailable("FFmpeg is required".into()));
            }
            let w = meta.get("width").and_then(|v| v.as_u64()).unwrap_or(project.width as u64);
            let h = meta.get("height").and_then(|v| v.as_u64()).unwrap_or(project.height as u64);
            let (tw, th) = preview_dimensions(w as u32, h as u32, budget.max_preview_max_edge);
            let vf = format!("scale={tw}:{th}");
            let args = vec![
                "-v".into(), "error".into(), "-y".into(),
                "-ss".into(), format!("{:.6}", t as f64 / US_PER_SEC as f64),
                "-i".into(), canonical_target.to_string_lossy().into_owned(),
                "-frames:v".into(), "1".into(),
                "-vf".into(), vf,
                "-q:v".into(), "3".into(),
                path.to_string_lossy().into_owned(),
            ];
            run_ffmpeg_cancellable(&args, None, &cache_dir.join("export.log"))?;
        }
        out.push(make_observation(
            &project.id,
            project.revision,
            t,
            None,
            meta.get("width").and_then(|v| v.as_u64()).unwrap_or(project.width as u64) as u32,
            meta.get("height").and_then(|v| v.as_u64()).unwrap_or(project.height as u64) as u32,
            "export_frame",
            &path,
            "nle_final_export_ffmpeg",
            "completed_export",
            false,
            vec![t],
            1,
            json!({ "exportPath": canonical_target.to_string_lossy(), "exportSha256": file_sha256(&canonical_target)? }),
        )?);
    }
    Ok(out)
}

fn probe_video_meta(path: &Path) -> AppResult<Value> {
    let ffprobe = resolve_executable("ffprobe")
        .ok_or_else(|| AppError::Unavailable("ffprobe not installed".into()))?;
    let output = Command::new(ffprobe)
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height,duration", "-of", "json"])
        .arg(path)
        .stdin(Stdio::null())
        .output()?;
    let val: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|_| json!({}));
    let stream = val.get("streams").and_then(|s| s.as_array()).and_then(|a| a.first()).cloned().unwrap_or_else(|| json!({}));
    Ok(json!({
        "width": stream.get("width").and_then(|v| v.as_u64()).unwrap_or(0),
        "height": stream.get("height").and_then(|v| v.as_u64()).unwrap_or(0),
        "duration": stream.get("duration").and_then(|v| v.as_str()).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0),
    }))
}

pub fn find_cached_preview_for_revision(
    db: &NleDatabase,
    project_id: &str,
    revision: i64,
) -> Option<PreviewCache> {
    let root = project_review_cache(db, project_id).ok()?;
    let entries = fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let Ok(raw) = fs::read_to_string(dir.join("meta.json")) else {
            continue;
        };
        let Ok(meta) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        if meta.get("timeline_revision").and_then(|v| v.as_i64()) != Some(revision) {
            continue;
        }
        let video = dir.join("preview.mp4");
        if !video.is_file() {
            continue;
        }
        let audio = dir.join("audio.wav");
        let audio_status = meta.get("audio_status").and_then(|v| v.as_str()).unwrap_or("none").to_string();
        return Some(PreviewCache {
            key: meta.get("key").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            dir,
            video_path: video,
            audio_path: (audio_status == "rendered" && audio.is_file()).then_some(audio),
            width: meta.get("width").and_then(|v| v.as_u64()).unwrap_or(480) as u32,
            height: meta.get("height").and_then(|v| v.as_u64()).unwrap_or(270) as u32,
            fps: RationalFps {
                num: meta.pointer("/fps/num").and_then(|v| v.as_u64()).unwrap_or(30) as u32,
                den: meta.pointer("/fps/den").and_then(|v| v.as_u64()).unwrap_or(1) as u32,
            },
            duration_us: meta.get("duration_us").and_then(|v| v.as_i64()).unwrap_or(0),
            revision,
            cache_hit: true,
            audio_status,
        });
    }
    None
}

/// Decode an image file into raw RGB24 bytes using FFmpeg and return the pixel buffer.
pub fn decode_image_rgb(path: &Path, width: u32, height: u32) -> AppResult<Vec<u8>> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("FFmpeg is required for pixel analysis".into()))?;
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()?;
    if !output.status.success() {
        return Err(AppError::Process("FFmpeg failed to decode observation image".into()));
    }
    let expected = (width as usize) * (height as usize) * 3;
    if output.stdout.len() < expected {
        return Err(AppError::Process(format!(
            "Decoded frame is smaller than expected ({}/{expected} bytes)",
            output.stdout.len()
        )));
    }
    Ok(output.stdout[..expected].to_vec())
}

/// Read raw RGB frames at a bounded sampling rate from a preview segment/video.
pub fn decode_preview_rgb_frames(
    video_path: &Path,
    start_us: i64,
    duration_us: i64,
    fps: f64,
    sample_width: u32,
    max_frames: usize,
) -> AppResult<(u32, u32, Vec<Vec<u8>>)> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("FFmpeg is required".into()))?;
    let meta = probe_video_meta(video_path)?;
    let src_w = meta.get("width").and_then(|v| v.as_u64()).unwrap_or(480) as u32;
    let src_h = meta.get("height").and_then(|v| v.as_u64()).unwrap_or(270) as u32;
    let (sw, sh) = preview_dimensions(src_w, src_h, sample_width);
    let vf = format!("fps={fps:.3},scale={sw}:{sh}");
    let mut child = Command::new(ffmpeg)
        .args(["-v", "error"])
        .args(["-ss", &format!("{:.6}", start_us as f64 / US_PER_SEC as f64)])
        .args(["-t", &format!("{:.6}", duration_us as f64 / US_PER_SEC as f64)])
        .arg("-i")
        .arg(video_path)
        .args(["-vf", &vf, "-frames:v", &max_frames.to_string(), "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut buf = Vec::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_end(&mut buf);
    }
    let _ = child.wait();
    let frame_size = (sw as usize) * (sh as usize) * 3;
    if frame_size == 0 {
        return Err(AppError::Process("Invalid decoded preview dimensions".into()));
    }
    let mut frames = Vec::new();
    for chunk in buf.chunks_exact(frame_size).take(max_frames) {
        frames.push(chunk.to_vec());
    }
    Ok((sw, sh, frames))
}

/// Returns a small base64 data URL for UI display only (images <= 2 MiB). Agents should use
/// the artifact file path instead.
pub fn artifact_data_url(db: &NleDatabase, project_id: &str, artifact_path: &str) -> AppResult<String> {
    let project_root = project_review_cache(db, project_id)?;
    let root_canon = fs::canonicalize(&project_root)
        .or_else(|_| fs::canonicalize(project_root.parent().unwrap_or(&project_root)))
        .map_err(|_| AppError::InvalidPath("Review cache root unavailable".into()))?;
    let target = fs::canonicalize(artifact_path)?;
    if !target.starts_with(&root_canon) {
        return Err(AppError::PermissionDenied(
            "Artifact path is outside the authorized review cache".into(),
        ));
    }
    let meta = fs::metadata(&target)?;
    if meta.len() > 2 * 1024 * 1024 {
        return Err(AppError::Validation("Artifact too large for inline preview".into()));
    }
    let bytes = fs::read(&target)?;
    use base64::Engine;
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    let mime = match target.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => "image/jpeg",
    };
    Ok(format!("data:{mime};base64,{encoded}"))
}

/// Extract (or reuse) a frame from any cached preview belonging to a specific revision.
pub fn frame_from_preview(
    project_id: &str,
    revision: i64,
    preview: &PreviewCache,
    time_us: i64,
) -> AppResult<Observation> {
    let clamped = if preview.duration_us > 0 {
        let frame = preview.fps.frame_duration_us().max(1);
        time_us.clamp(0, preview.duration_us.saturating_sub(1)).min((preview.duration_us - frame).max(0))
    } else {
        0
    };
    let frame_path = preview.dir.join(format!("compare_frame_{clamped}.jpg"));
    if !frame_path.is_file() || fs::metadata(&frame_path).map(|m| m.len() < 200).unwrap_or(true) {
        if resolve_executable("ffmpeg").is_none() {
            return Err(AppError::Unavailable("FFmpeg is required for frame comparison".into()));
        }
        let args = vec![
            "-v".into(), "error".into(), "-y".into(),
            "-ss".into(), format!("{:.6}", clamped as f64 / US_PER_SEC as f64),
            "-i".into(), preview.video_path.to_string_lossy().into_owned(),
            "-frames:v".into(), "1".into(),
            "-q:v".into(), "3".into(),
            frame_path.to_string_lossy().into_owned(),
        ];
        run_ffmpeg_cancellable(&args, None, &preview.dir.join("compare.log"))?;
        if !frame_path.is_file() {
            return Err(AppError::Process("Comparison frame extraction produced no image".into()));
        }
    }
    make_observation(
        project_id,
        revision,
        clamped,
        None,
        preview.width,
        preview.height,
        "frame",
        &frame_path,
        "nle_cached_preview_revision",
        "rendered",
        true,
        vec![clamped],
        1,
        json!({ "previewKey": preview.key, "previewRevision": revision }),
    )
}

/// Observation record for the cached low-resolution rendered preview itself.
pub fn preview_observation(
    project: &NleProject,
    preview: &PreviewCache,
    max_edge: u32,
) -> AppResult<Observation> {
    let mut obs = make_observation(
        &project.id,
        preview.revision,
        preview.duration_us / 2,
        Some(preview.duration_us),
        preview.width,
        preview.height,
        "preview_video",
        &preview.video_path,
        "nle_timeline_render_ffmpeg",
        "rendered",
        preview.cache_hit,
        vec![0, preview.duration_us],
        1,
        json!({
            "previewKey": preview.key,
            "previewCacheHit": preview.cache_hit,
            "previewAudioStatus": preview.audio_status,
            "fps": { "num": preview.fps.num, "den": preview.fps.den },
            "maxPreviewMaxEdge": max_edge,
            "durationUs": preview.duration_us,
        }),
    )?;
    obs.resolution = format!("{}x{} (max edge {} review render)", preview.width, preview.height, max_edge);
    Ok(obs)
}

/// Observation record for an auxiliary artifact (e.g. the lossless mixed-timeline WAV).
#[allow(clippy::too_many_arguments)]
pub fn artifact_observation(
    project: &NleProject,
    artifact_path: &Path,
    preview: &PreviewCache,
    media_kind: &str,
    timestamp_us: i64,
    range_end_us: Option<i64>,
    source: &str,
    status: &str,
    frame_times_us: Vec<i64>,
    frame_count: u32,
    metadata: Value,
) -> AppResult<Observation> {
    make_observation(
        &project.id,
        preview.revision,
        timestamp_us,
        range_end_us,
        preview.width,
        preview.height,
        media_kind,
        artifact_path,
        source,
        status,
        preview.cache_hit,
        frame_times_us,
        frame_count,
        metadata,
    )
}

pub fn touch_usage(usage: &mut ResourceUsage, preview: &PreviewCache) {
    if preview.cache_hit {
        usage.preview_cache_hits += 1;
    } else {
        usage.previews_rendered += 1;
    }
    usage.temp_disk_bytes = dir_size(&preview.dir);
}

pub fn write_stdin_note(path: &Path, text: &str) -> AppResult<()> {
    let mut f = fs::File::create(path)?;
    f.write_all(text.as_bytes())?;
    Ok(())
}
