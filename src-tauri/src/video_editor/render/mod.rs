mod animation;
mod retime;

use crate::error::{AppError, AppResult};
use crate::paths::resolve_executable;
use crate::video_editor::audio::build_audio_filters;
use crate::video_editor::color::build_color_filters;
use crate::video_editor::effects::build_effect_filters;
use crate::video_editor::export::{probe_capabilities, validate_export_combo};
use crate::video_editor::masking::{build_chroma_key_filter, build_luma_key_filter, build_mask_filters};
use crate::video_editor::security::{escape_ffmpeg_filter_path, validate_safe_output_path, NlePaths};
use crate::video_editor::storage::NleDatabase;
use crate::video_editor::subtitles::compile_timeline_ass;
use crate::video_editor::types::{
    ClipKind, NleClip, NleMediaAsset, NleRenderJob, NleRenderProgressEvent, NleRenderRequest,
    NleTimeline, TrackKind, US_PER_SEC,
};
use chrono::Utc;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{watch, Mutex, Semaphore};

struct ActiveJob {
    destination: std::path::PathBuf,
    cancel_tx: watch::Sender<bool>,
}

pub struct NleRenderQueue {
    active: Arc<Mutex<HashMap<String, ActiveJob>>>,
    concurrency: Arc<Semaphore>,
}

impl Default for NleRenderQueue {
    fn default() -> Self {
        Self {
            active: Arc::new(Mutex::new(HashMap::new())),
            concurrency: Arc::new(Semaphore::new(1)),
        }
    }
}

impl NleRenderQueue {
    pub async fn start_export(
        &self,
        app: Option<AppHandle>,
        db: Arc<NleDatabase>,
        paths: NlePaths,
        req: NleRenderRequest,
    ) -> AppResult<NleRenderJob> {
        let project = db
            .get_project(&req.project_id)?
            .ok_or_else(|| AppError::NotFound(format!("Project '{}' not found", req.project_id)))?;
        let assets = db.list_assets(&req.project_id)?;
        let asset_map: HashMap<String, NleMediaAsset> =
            assets.into_iter().map(|a| (a.id.clone(), a)).collect();

        let caps = probe_capabilities();
        let (video_enc, audio_enc, is_hw) =
            validate_export_combo(&req, &caps).map_err(AppError::Internal)?;
        let output_path = validate_safe_output_path(Path::new(&req.output_path))?;

        let job_id = uuid::Uuid::new_v4().to_string();
        let started_at = Utc::now().to_rfc3339();
        let job = NleRenderJob {
            id: job_id.clone(),
            project_id: req.project_id.clone(),
            output_path: output_path.to_string_lossy().into_owned(),
            format: req.format.clone(),
            video_codec: req.video_codec.clone(),
            audio_codec: req.audio_codec.clone(),
            width: req.width,
            height: req.height,
            fps: req.fps,
            status: "queued".into(),
            progress: 0.0,
            eta_secs: None,
            error: None,
            hardware_encoder: is_hw,
            encoder_used: Some(video_enc.clone()),
            file_size_bytes: None,
            started_at,
            finished_at: None,
        };
        let destination = output_path.parent().and_then(|p| p.canonicalize().ok())
            .zip(output_path.file_name()).map(|(p,n)| p.join(n))
            .ok_or_else(|| AppError::InvalidPath("Invalid export destination".into()))?;
        let (cancel_tx, mut cancel_rx) = watch::channel(false);
        {
            let mut active = self.active.lock().await;
            if active.values().any(|entry| entry.destination == destination) {
                return Err(AppError::Conflict("Another export owns this destination".into()));
            }
            db.upsert_render_job(&job)?;
            active.insert(job_id.clone(), ActiveJob { destination, cancel_tx });
        }

        let active_map = Arc::clone(&self.active);
        let permit_sem = Arc::clone(&self.concurrency);
        let job_clone = job.clone();
        emit_progress(&app, &job, None);
        let production = app.as_ref().and_then(|a| a.try_state::<crate::state::AppState>())
            .map(|state| state.db.clone());

        tokio::spawn(async move {
            let mut cur_job = job_clone;
            let _permit = tokio::select! {
                permit = permit_sem.acquire() => permit.ok(),
                _ = cancel_rx.changed() => None,
            };
            let _global = if let Some(db) = production.as_ref() {
                db.acquire_production(&format!("nle:{}", cur_job.project_id),
                    crate::db::production::Kind::Render, cancel_rx.clone(), || {}).await
            } else { None };
            if _permit.is_none() || (production.is_some() && _global.is_none()) || *cancel_rx.borrow() {
                finish_cancelled(&app, &db, &mut cur_job, None);
                active_map.lock().await.remove(&cur_job.id);
                return;
            }
            cur_job.status = "running".into();
            let _ = db.upsert_render_job(&cur_job);
            emit_progress(&app, &cur_job, None);

            let staging_dir = paths.staging_dir.join(format!("job-{}", cur_job.id));
            let _ = fs::create_dir_all(&staging_dir);

            let result = execute_single_ffmpeg_render(
                &project.timeline,
                &asset_map,
                &req,
                &video_enc,
                audio_enc.as_deref(),
                &staging_dir,
                &output_path,
                &app,
                &mut cur_job,
                &db,
                &mut cancel_rx,
            )
            .await;

            match result {
                Ok(file_size) => {
                    cur_job.status = "completed".into();
                    cur_job.progress = 1.0;
                    cur_job.file_size_bytes = Some(file_size);
                    cur_job.finished_at = Some(Utc::now().to_rfc3339());
                    cur_job.error = None;
                    let _ = db.upsert_render_job(&cur_job);
                    emit_progress(&app, &cur_job, None);
                }
                Err(e) if *cancel_rx.borrow() => {
                    finish_cancelled(&app, &db, &mut cur_job, Some(&staging_dir));
                    let _ = e;
                }
                Err(e) => {
                    cur_job.status = "failed".into();
                    cur_job.error = Some(e.to_string());
                    cur_job.finished_at = Some(Utc::now().to_rfc3339());
                    let _ = db.upsert_render_job(&cur_job);
                    emit_progress(&app, &cur_job, None);
                }
            }
            let _ = fs::remove_dir_all(&staging_dir);
            active_map.lock().await.remove(&cur_job.id);
        });

        Ok(job)
    }

    pub async fn cancel(&self, job_id: &str) -> bool {
        if let Some(entry) = self.active.lock().await.get(job_id) {
            let _ = entry.cancel_tx.send(true);
            true
        } else {
            false
        }
    }

    pub async fn cancel_all(&self) -> usize {
        let guard = self.active.lock().await;
        let count = guard.len();
        for entry in guard.values() {
            let _ = entry.cancel_tx.send(true);
        }
        count
    }

    pub async fn has_active_jobs(&self) -> bool {
        !self.active.lock().await.is_empty()
    }
}

fn finish_cancelled(
    app: &Option<AppHandle>,
    db: &Arc<NleDatabase>,
    job: &mut NleRenderJob,
    staging: Option<&Path>,
) {
    if let Some(dir) = staging {
        let _ = fs::remove_dir_all(dir);
    }
    job.status = "cancelled".into();
    job.error = Some("Cancelled by user".into());
    job.finished_at = Some(Utc::now().to_rfc3339());
    let _ = db.upsert_render_job(job);
    emit_progress(app, job, None);
}

fn emit_progress(app: &Option<AppHandle>, job: &NleRenderJob, speed_x: Option<f64>) {
    if let Some(ref handle) = app {
        let evt = NleRenderProgressEvent {
            job_id: job.id.clone(),
            project_id: job.project_id.clone(),
            status: job.status.clone(),
            progress: job.progress,
            speed_x,
            eta_secs: job.eta_secs,
            output_path: (job.status == "completed").then(|| job.output_path.clone()),
            error: job.error.clone(),
            file_size_bytes: job.file_size_bytes,
        };
        let _ = handle.emit("nle:render-progress", evt);
    }
}

/// Builds a single FFmpeg argument list compiling the entire timeline (multi-track video overlays,
/// transforms, crops, flips, color grades, effects, masks, chroma/luma keys, audio mix, and `libass`
/// Vietnamese text & subtitle burn-in).
#[allow(clippy::too_many_arguments)]
pub fn build_ffmpeg_command_args(
    timeline: &NleTimeline,
    assets: &HashMap<String, NleMediaAsset>,
    req: &NleRenderRequest,
    video_enc: &str,
    audio_enc: Option<&str>,
    staging_dir: &Path,
    staged_output: &Path,
) -> AppResult<(Vec<String>, i64)> {
    let total_us = req
        .range_end_us
        .unwrap_or(timeline.duration_us)
        .saturating_sub(req.range_start_us.unwrap_or(0))
        .max(US_PER_SEC);
    let total_secs = total_us as f64 / US_PER_SEC as f64;
    let w = req.width;
    let h = req.height;
    let fps_str = if req.fps.den == 1 {
        req.fps.num.to_string()
    } else {
        format!("{}/{}", req.fps.num, req.fps.den)
    };

    let mut args: Vec<String> = vec!["-v".into(), "error".into(), "-y".into(), "-progress".into(), "pipe:1".into()];

    // Collect solo flags
    let any_video_solo = timeline.tracks.iter().any(|t| t.solo && matches!(t.kind, TrackKind::Video | TrackKind::Overlay));
    let any_audio_solo = timeline.tracks.iter().any(|t| t.solo && matches!(t.kind, TrackKind::Audio | TrackKind::Video));

    // Base canvas (transparent for alpha exports, solid background otherwise)
    let bg_hex = if req.transparent_alpha {
        "black@0.0".to_string()
    } else {
        format!("0x{}", timeline.background_color.trim_start_matches('#'))
    };
    let mut input_idx = 0usize;
    let mut filter_parts: Vec<String> = Vec::new();
    let is_audio_only = matches!(req.format.as_str(), "mp3" | "wav" | "aac" | "opus" | "flac");

    if !is_audio_only {
        args.extend([
            "-f".into(), "lavfi".into(),
            "-i".into(), format!("color=c={bg_hex}:s={w}x{h}:d={total_secs:.3}:r={fps_str}"),
        ]);
        input_idx += 1;
        if req.transparent_alpha {
            filter_parts.push("[0:v]format=yuva444p[base0]".into());
        } else {
            filter_parts.push("[0:v]format=yuv420p[base0]".into());
        }
    }

    let mut cur_v_label = "base0".to_string();
    let mut v_step = 0usize;
    let mut audio_labels: Vec<String> = Vec::new();
    let mut duck_flags: Vec<bool> = Vec::new();
    let mut a_step = 0usize;

    // Order visual tracks from bottom (highest order) to top (lowest order)
    let mut ordered_tracks: Vec<_> = timeline.tracks.iter().collect();
    ordered_tracks.sort_by_key(|t| std::cmp::Reverse(t.order));

    for track in ordered_tracks {
        let track_visible = track.visible && (!any_video_solo || track.solo);
        let track_audible = !track.muted && (!any_audio_solo || track.solo);

        for clip in &track.clips {
            if !clip.enabled {
                continue;
            }
            if matches!(clip.kind, ClipKind::Text | ClipKind::Subtitle | ClipKind::Graphic | ClipKind::Adjustment | ClipKind::Effect | ClipKind::Compound) {
                continue;
            }
            let Some(ref aid) = clip.asset_id else { continue };
            let Some(asset) = assets.get(aid) else { continue };
            if !Path::new(&asset.source_path).is_file() {
                continue;
            }

            let is_image = asset.kind == "image";
            let is_video = matches!(asset.kind.as_str(), "video" | "gif");
            let speed_ramp = !clip.speed_ramp.is_empty() && !is_image;
            let has_audible_audio = audio_enc.is_some() && track_audible && !clip.audio.muted && asset.has_audio_stream();
            if speed_ramp && has_audible_audio {
                return Err(AppError::Validation(format!(
                    "Speed curve audio retiming is unavailable for '{}'. Mute the clip or export video only.",
                    clip.name
                )));
            }
            if speed_ramp && (clip.reverse || clip.freeze_frame_us.is_some() || clip.speed_ramp.len() > 128) {
                return Err(AppError::Validation("Speed curve export requires forward playback, no freeze frame, and at most 128 points".into()));
            }
            let clip_dur_secs = (clip.duration_us.max(100_000) as f64) / US_PER_SEC as f64;
            let src_in_secs = (clip.source_in_us.max(0) as f64) / US_PER_SEC as f64;
            let start_secs = (clip.start_us.max(0) as f64) / US_PER_SEC as f64;
            let end_secs = (clip.end_us().max(0) as f64) / US_PER_SEC as f64;

            let my_idx = input_idx;
            input_idx += 1;
            if is_image {
                args.extend(["-loop".into(), "1".into(), "-t".into(), format!("{clip_dur_secs:.3}"), "-i".into(), asset.source_path.clone()]);
            } else {
                if src_in_secs > 0.001 {
                    args.extend(["-ss".into(), format!("{src_in_secs:.3}")]);
                }
                let src_dur = if speed_ramp {
                    crate::video_editor::keyframes::timeline_us_to_source_us(
                        clip.duration_us, clip.duration_us, &clip.speed_ramp, clip.speed,
                    ) as f64 / US_PER_SEC as f64
                } else {
                    clip_dur_secs * clip.speed.clamp(0.1, 10.0)
                };
                args.extend(["-t".into(), format!("{src_dur:.3}"), "-i".into(), asset.source_path.clone()]);
            }

            // Visual pipeline
            if !is_audio_only && track_visible && (is_video || is_image) {
                v_step += 1;
                let mut chain = if speed_ramp {
                    retime::filters(clip, clip.duration_us as f64 / US_PER_SEC as f64, &fps_str)
                } else {
                    Vec::new()
                };
                chain.extend(build_clip_visual_filters(clip, w, h, &fps_str, is_image || speed_ramp));
                let out_lbl = format!("vc{v_step}");
                let next_base = format!("base{v_step}");

                if clip.reverse && !is_image {
                    chain.push("reverse".into());
                }
                if (clip.speed - 1.0).abs() > 0.01 && !is_image && !speed_ramp {
                    chain.push(format!("setpts=PTS/{:.4}", clip.speed.clamp(0.1, 10.0)));
                }
                if let Some(ref tr_in) = clip.transition_in {
                    let td = (tr_in.duration_us as f64 / US_PER_SEC as f64).clamp(0.05, clip_dur_secs * 0.5);
                    chain.push(format!("format=yuva420p,fade=t=in:st=0:d={td:.3}:alpha=1"));
                }
                if let Some(ref tr_out) = clip.transition_out {
                    let td = (tr_out.duration_us as f64 / US_PER_SEC as f64).clamp(0.05, clip_dur_secs * 0.5);
                    let st = (clip_dur_secs - td).max(0.0);
                    chain.push(format!("format=yuva420p,fade=t=out:st={st:.3}:d={td:.3}:alpha=1"));
                }
                chain.push(format!("setpts=PTS-STARTPTS+{start_secs:.3}/TB"));

                filter_parts.push(format!("[{my_idx}:v]{}[{out_lbl}]", chain.join(",")));

                let rel = format!("(t-{start_secs:.6})");
                let x = animation::property_expression(clip, &["x", "positionX"], &rel)
                    .unwrap_or_else(|| clip.transform.x.to_string());
                let y = animation::property_expression(clip, &["y", "positionY"], &rel)
                    .unwrap_or_else(|| clip.transform.y.to_string());
                let ox = format!("(W-w)/2+({x})*W");
                let oy = format!("(H-h)/2+({y})*H");
                filter_parts.push(format!(
                    "[{cur_v_label}][{out_lbl}]overlay=x='{ox}':y='{oy}':eof_action=pass:enable='between(t,{start_secs:.3},{end_secs:.3})'[{next_base}]"
                ));
                cur_v_label = next_base;
            }

            // Audio pipeline
            if has_audible_audio {
                a_step += 1;
                let mut a_filters = build_audio_filters(
                    &crate::video_editor::types::AudioSettings {
                        volume: (clip.audio.volume * track.volume).clamp(0.0, 4.0),
                        pan: (clip.audio.pan + track.pan).clamp(-1.0, 1.0),
                        ..clip.audio.clone()
                    },
                    clip.duration_us,
                    clip.speed,
                );
                if clip.reverse {
                    a_filters.insert(0, "areverse".into());
                }
                let delay_ms = (clip.start_us.max(0) / 1000) as i64;
                if delay_ms > 0 {
                    a_filters.push(format!("adelay={delay_ms}|{delay_ms}"));
                }
                a_filters.push("aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo".into());
                let albl = format!("ac{a_step}");
                filter_parts.push(format!("[{my_idx}:a]{}[{albl}]", a_filters.join(",")));
                audio_labels.push(format!("[{albl}]"));
                duck_flags.push(clip.audio.ducking_enabled);
            }
        }
    }

    // Burn-in Vietnamese text & subtitles via libass
    if !is_audio_only {
        if let Some(ass_content) = compile_timeline_ass(timeline, req.burn_subtitles) {
            let ass_path = staging_dir.join("overlays.ass");
            fs::write(&ass_path, ass_content.as_bytes())?;
            let escaped = escape_ffmpeg_filter_path(&ass_path);
            let sub_lbl = "vsub".to_string();
            filter_parts.push(format!("[{cur_v_label}]ass=filename='{escaped}'[{sub_lbl}]"));
            cur_v_label = sub_lbl;
        }
    }

    // Range slicing (`range_start_us` / `range_end_us`) is applied after the timeline graph
    // and subtitle burn-in so preview/review observations show the real rendered pixels.
    let range_start_us = req.range_start_us.unwrap_or(0).max(0);
    let range_end_us = req.range_end_us.unwrap_or(timeline.duration_us.max(range_start_us + total_us));
    let has_range = range_start_us > 0 || range_end_us < timeline.duration_us;
    let range_start_secs = range_start_us as f64 / US_PER_SEC as f64;
    let range_end_secs = (range_end_us.max(range_start_us) as f64) / US_PER_SEC as f64;

    if has_range && !is_audio_only {
        let trimmed = "vrange".to_string();
        filter_parts.push(format!(
            "[{cur_v_label}]trim=start={range_start_secs:.6}:end={range_end_secs:.6},setpts=PTS-STARTPTS[{trimmed}]"
        ));
        cur_v_label = trimmed;
    }

    // Audio mixdown (with optional sidechain ducking for music clips under narration)
    let mut final_audio_label = if audio_enc.is_some() && !audio_labels.is_empty() {
        if audio_labels.len() == 1 {
            Some(audio_labels[0].clone())
        } else if duck_flags.iter().any(|&d| d) && duck_flags.iter().any(|&d| !d) {
            let mut voice_lbls = Vec::new();
            let mut music_lbls = Vec::new();
            for (lbl, is_music) in audio_labels.iter().zip(duck_flags.iter()) {
                if *is_music {
                    music_lbls.push(lbl.clone());
                } else {
                    voice_lbls.push(lbl.clone());
                }
            }
            let voice_bus = if voice_lbls.len() == 1 {
                voice_lbls[0].clone()
            } else {
                filter_parts.push(format!(
                    "{}amix=inputs={}:duration=longest:dropout_transition=0:normalize=0[avoice_bus]",
                    voice_lbls.join(""),
                    voice_lbls.len()
                ));
                "[avoice_bus]".into()
            };
            let music_bus = if music_lbls.len() == 1 {
                music_lbls[0].clone()
            } else {
                filter_parts.push(format!(
                    "{}amix=inputs={}:duration=longest:dropout_transition=0:normalize=0[amusic_bus]",
                    music_lbls.join(""),
                    music_lbls.len()
                ));
                "[amusic_bus]".into()
            };
            filter_parts.push(format!("{voice_bus}asplit=2[avoice_sc][avoice_out]"));
            filter_parts.push(format!(
                "{music_bus}[avoice_sc]sidechaincompress=threshold=0.04:ratio=6:attack=40:release=320[amusic_ducked]"
            ));
            filter_parts.push(format!(
                "[avoice_out][amusic_ducked]amix=inputs=2:duration=longest:dropout_transition=0:normalize=0,atrim=0:{total_secs:.3}[amixed]"
            ));
            Some("[amixed]".into())
        } else {
            let n = audio_labels.len();
            filter_parts.push(format!(
                "{}amix=inputs={n}:duration=longest:dropout_transition=0:normalize=0,atrim=0:{total_secs:.3}[amixed]",
                audio_labels.join("")
            ));
            Some("[amixed]".into())
        }
    } else if audio_enc.is_some() && is_audio_only {
        return Err(AppError::Internal("No audible audio clips on timeline for audio-only export".into()));
    } else {
        None
    };
    if has_range {
        if let Some(al) = final_audio_label.take() {
            filter_parts.push(format!(
                "{al}atrim=start={range_start_secs:.6}:end={range_end_secs:.6},asetpts=PTS-STARTPTS[arange]"
            ));
            final_audio_label = Some("[arange]".into());
        }
    }

    if !filter_parts.is_empty() {
        let graph = filter_parts.join(";");
        if graph.len() >= 64 * 1024 {
            let graph_path = staging_dir.join("timeline.ffgraph");
            fs::write(&graph_path, graph)?;
            args.extend(["-filter_complex_script".into(), graph_path.to_string_lossy().into_owned()]);
        } else {
            args.extend(["-filter_complex".into(), graph]);
        }
    }

    if !is_audio_only {
        args.extend(["-map".into(), format!("[{cur_v_label}]")]);
    }
    if let Some(ref al) = final_audio_label {
        args.extend(["-map".into(), al.clone()]);
    }

    // Video encoder settings
    if !is_audio_only {
        args.extend(["-c:v".into(), video_enc.into(), "-r".into(), fps_str]);
        match video_enc {
            "libx264" | "libx265" => {
                let preset = match req.preset.as_str() {
                    "fast" => "veryfast",
                    "high" => "slow",
                    "lossless" => "medium",
                    _ => "medium",
                };
                let crf = req.crf.unwrap_or(match req.preset.as_str() {
                    "fast" => 24,
                    "high" => 17,
                    "lossless" => 0,
                    _ => 20,
                });
                args.extend(["-preset".into(), preset.into(), "-crf".into(), crf.to_string(), "-pix_fmt".into(), "yuv420p".into()]);
            }
            "h264_nvenc" | "hevc_nvenc" | "av1_nvenc" => {
                args.extend(["-preset".into(), "p4".into(), "-cq".into(), req.crf.unwrap_or(21).to_string()]);
            }
            "h264_amf" | "hevc_amf" => {
                args.extend(["-quality".into(), "balanced".into(), "-rc".into(), "cqp".into(), "-qp_i".into(), req.crf.unwrap_or(21).to_string(), "-qp_p".into(), req.crf.unwrap_or(21).to_string()]);
            }
            "h264_qsv" | "hevc_qsv" => {
                args.extend(["-preset".into(), "medium".into(), "-global_quality".into(), req.crf.unwrap_or(22).to_string()]);
            }
            "h264_videotoolbox" | "hevc_videotoolbox" => {
                args.extend(["-q:v".into(), "65".into(), "-pix_fmt".into(), "yuv420p".into()]);
            }
            "libvpx-vp9" => {
                args.extend(["-crf".into(), req.crf.unwrap_or(28).to_string(), "-b:v".into(), "0".into()]);
                if req.transparent_alpha {
                    args.extend(["-pix_fmt".into(), "yuva420p".into()]);
                }
            }
            "prores_ks" => {
                let prof = if req.transparent_alpha { "4444" } else { "3" };
                let pf = if req.transparent_alpha { "yuva444p10le" } else { "yuv422p10le" };
                args.extend(["-profile:v".into(), prof.into(), "-pix_fmt".into(), pf.into()]);
            }
            "libsvtav1" => {
                args.extend(["-crf".into(), req.crf.unwrap_or(28).to_string(), "-preset".into(), "8".into()]);
            }
            _ => {}
        }
        if let Some(br) = req.video_bitrate_kbps {
            args.extend(["-b:v".into(), format!("{br}k")]);
        }
        args.extend(["-t".into(), format!("{total_secs:.3}")]);
    }

    // Audio-only exports also honor the timeline/range duration
    if is_audio_only {
        args.extend(["-t".into(), format!("{total_secs:.3}")]);
    }

    // Audio encoder settings
    if let (Some(ac), Some(_)) = (audio_enc, final_audio_label) {
        args.extend(["-c:a".into(), ac.into()]);
        if ac != "pcm_s16le" && ac != "flac" {
            let abr = req.audio_bitrate_kbps.unwrap_or(192);
            args.extend(["-b:a".into(), format!("{abr}k")]);
        }
    }

    if req.format == "mp4" || req.format == "mov" {
        args.extend(["-movflags".into(), "+faststart".into()]);
    }

    args.push(staged_output.to_string_lossy().into_owned());
    Ok((args, total_us))
}

fn build_clip_visual_filters(clip: &NleClip, canvas_w: u32, canvas_h: u32, fps_str: &str, is_image: bool) -> Vec<String> {
    let mut f = Vec::new();
    if clip.crop.top > 0.001 || clip.crop.bottom > 0.001 || clip.crop.left > 0.001 || clip.crop.right > 0.001 {
        let l = clip.crop.left.clamp(0.0, 0.45);
        let r = clip.crop.right.clamp(0.0, 0.45);
        let t = clip.crop.top.clamp(0.0, 0.45);
        let b = clip.crop.bottom.clamp(0.0, 0.45);
        let cw = (1.0 - l - r).max(0.1);
        let ch = (1.0 - t - b).max(0.1);
        f.push(format!("crop=iw*{cw:.4}:ih*{ch:.4}:iw*{l:.4}:ih*{t:.4}"));
    }
    let sx = clip.transform.scale_x.clamp(0.05, 8.0);
    let sy = clip.transform.scale_y.clamp(0.05, 8.0);
    let tw = ((canvas_w as f64 * sx).round() as u32).max(16) / 2 * 2;
    let th = ((canvas_h as f64 * sy).round() as u32).max(16) / 2 * 2;
    let animated_scale = animation::property_expression(clip, &["scale"], "t");
    if animated_scale.is_some() {
        f.push(format!("scale={canvas_w}:{canvas_h}:force_original_aspect_ratio=decrease:force_divisible_by=2,setsar=1"));
    } else {
        f.push(format!("scale={tw}:{th}:force_original_aspect_ratio=decrease,setsar=1"));
    }
    f.extend(build_color_filters(&clip.color));
    f.extend(build_effect_filters(&clip.effects));
    if let Some(ck) = build_chroma_key_filter(&clip.chroma_key) {
        f.push(ck);
    }
    if let Some(lk) = build_luma_key_filter(&clip.luma_key) {
        f.push(lk);
    }
    f.extend(build_mask_filters(&clip.masks));
    if clip.flip_h {
        f.push("hflip".into());
    }
    if clip.flip_v {
        f.push("vflip".into());
    }
    if let Some(rotation) = animation::property_expression(clip, &["rotation", "rotationDeg"], "t") {
        f.push(format!(
            "format=yuva420p,rotate='({rotation})*PI/180':ow='2*ceil(hypot(iw,ih)/2)':oh='2*ceil(hypot(iw,ih)/2)':fillcolor=none"
        ));
    } else if clip.transform.rotation_deg.abs() > 0.1 {
        let rad = clip.transform.rotation_deg.to_radians();
        f.push(format!("rotate={rad:.5}:fillcolor=none"));
    }
    if let Some(opacity) = animation::property_expression(clip, &["opacity"], "T") {
        f.push(format!("format=yuva420p,geq=lum='lum(X,Y)':cb='cb(X,Y)':cr='cr(X,Y)':a='alpha(X,Y)*clip({opacity},0,1)'"));
    } else if clip.opacity < 0.995 {
        f.push(format!("format=yuva420p,colorchannelmixer=aa={:.3}", clip.opacity.clamp(0.0, 1.0)));
    }
    if let Some(scale) = animated_scale {
        let scaled = |base| format!("max(2,2*trunc({base}*clip({scale},0.05,8)/2))");
        f.push(format!("scale=w='{}':h='{}':eval=frame,setsar=1", scaled("iw"), scaled("ih")));
    }
    if !is_image {
        f.push(format!("fps={fps_str}"));
    }
    f
}

#[allow(clippy::too_many_arguments)]
async fn execute_single_ffmpeg_render(
    timeline: &NleTimeline,
    assets: &HashMap<String, NleMediaAsset>,
    req: &NleRenderRequest,
    video_enc: &str,
    audio_enc: Option<&str>,
    staging_dir: &Path,
    final_output: &Path,
    app: &Option<AppHandle>,
    job: &mut NleRenderJob,
    db: &Arc<NleDatabase>,
    cancel_rx: &mut watch::Receiver<bool>,
) -> AppResult<u64> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("ffmpeg not installed".into()))?;
    let ext = match req.format.as_str() {
        "png_seq" => "png",
        "jpg_seq" => "jpg",
        other => other,
    };
    let is_seq = matches!(req.format.as_str(), "png_seq" | "jpg_seq");
    let staged_out = if is_seq {
        staging_dir.join(format!("frame_%05d.{ext}"))
    } else {
        staging_dir.join(format!("output.{ext}"))
    };

    let (args, total_us) = build_ffmpeg_command_args(timeline, assets, req, video_enc, audio_enc, staging_dir, &staged_out)?;
    let mut child = Command::new(&ffmpeg)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;

    let stdout = child.stdout.take().expect("piped progress stdout");
    let mut lines = BufReader::new(stdout).lines();

    loop {
        tokio::select! {
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    return Err(AppError::Process("Export cancelled".into()));
                }
            }
            line_res = lines.next_line() => {
                match line_res {
                    Ok(Some(line)) => {
                        if let Some(val) = line.strip_prefix("out_time_us=") {
                            if let Ok(us) = val.trim().parse::<i64>() {
                                let p = (us as f64 / total_us.max(1) as f64).clamp(0.0, 0.99);
                                if (p - job.progress).abs() >= 0.02 {
                                    job.progress = p;
                                    emit_progress(app, job, None);
                                }
                            }
                        }
                    }
                    Ok(None) => break,
                    Err(_) => break,
                }
            }
        }
    }

    let status = child.wait_with_output().await?;
    if *cancel_rx.borrow() {
        return Err(AppError::Process("Export cancelled".into()));
    }
    if !status.status.success() {
        let stderr = String::from_utf8_lossy(&status.stderr);
        return Err(AppError::Process(format!(
            "FFmpeg export failed: {}",
            stderr.chars().take(600).collect::<String>()
        )));
    }

    if is_seq {
        fs::create_dir_all(final_output)?;
        let mut count = 0u64;
        for entry in fs::read_dir(staging_dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("frame_") {
                fs::rename(entry.path(), final_output.join(name))?;
                count += 1;
            }
        }
        return Ok(count);
    }

    // Validate output with ffprobe before atomic publish
    let file_size = verify_exported_file(&staged_out, !matches!(req.format.as_str(), "mp3" | "wav" | "aac" | "opus" | "flac"))?;
    if let Some(parent) = final_output.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::rename(&staged_out, final_output).is_err() {
        fs::copy(&staged_out, final_output)?;
        let _ = fs::remove_file(&staged_out);
    }
    let _ = db.upsert_render_job(job);
    Ok(file_size)
}

pub fn verify_exported_file(path: &Path, expect_video: bool) -> AppResult<u64> {
    if !path.is_file() {
        return Err(AppError::Process("Export produced no output file".into()));
    }
    let size = fs::metadata(path)?.len();
    if size < 128 {
        return Err(AppError::Process("Export output file is unexpectedly empty".into()));
    }
    let ffprobe = resolve_executable("ffprobe")
        .ok_or_else(|| AppError::Unavailable("ffprobe required to validate output".into()))?;
    let out = std::process::Command::new(ffprobe)
        .args(["-v", "error", "-show_entries", "stream=codec_type", "-of", "json"])
        .arg(path)
        .stdin(Stdio::null())
        .output()?;
    if !out.status.success() {
        return Err(AppError::Process("FFprobe failed to validate exported output".into()));
    }
    let val: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    let streams = val
        .get("streams")
        .and_then(|s| s.as_array())
        .ok_or_else(|| AppError::Process("No media streams found in exported output".into()))?;
    let has_v = streams.iter().any(|s| s.get("codec_type").and_then(|v| v.as_str()) == Some("video"));
    let has_a = streams.iter().any(|s| s.get("codec_type").and_then(|v| v.as_str()) == Some("audio"));
    if expect_video && !has_v {
        return Err(AppError::Process("Exported file is missing a video stream".into()));
    }
    if !expect_video && !has_a {
        return Err(AppError::Process("Exported file is missing an audio stream".into()));
    }
    Ok(size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video_editor::types::{ClipColorGrade, ClipEffect, ClipTransition, RationalFps, TextStyle};
    use std::collections::BTreeMap;

    #[tokio::test]
    async fn real_ffmpeg_export_with_vietnamese_text_audio_and_cancel() {
        if resolve_executable("ffmpeg").is_none() || resolve_executable("ffprobe").is_none() {
            return;
        }
        let tmp = std::env::temp_dir().join(format!("fb_nle_e2e_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let paths = NlePaths::from_roots(tmp.join("data"), tmp.join("cache")).unwrap();
        let db = Arc::new(NleDatabase::open(paths.clone()).unwrap());

        // Generate 2 real synthetic videos + 1 audio track
        let v1 = tmp.join("clip1.mp4");
        let v2 = tmp.join("clip2.mp4");
        let a1 = tmp.join("bgm.wav");
        for (out, color, freq) in [(&v1, "0x4c3f78", "440"), (&v2, "0x7a473b", "554")] {
            let st = std::process::Command::new("ffmpeg")
                .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("color=c={color}:s=640x360:d=1.5:r=30"), "-f", "lavfi", "-i", &format!("sine=frequency={freq}:duration=1.5"), "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"])
                .arg(out)
                .status()
                .unwrap();
            assert!(st.success());
        }
        let st_a = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=220:duration=3.0", "-c:a", "pcm_s16le"])
            .arg(&a1)
            .status()
            .unwrap();
        assert!(st_a.success());

        let mut tl = NleTimeline::default_for_resolution(640, 360, RationalFps { num: 30, den: 1 }, "16:9");
        let proj = db.create_project("E2E Test", tl.clone()).unwrap();
        let asset1 = crate::video_editor::media::probe_and_build_asset(&proj.id, &v1, false, "", &paths).unwrap();
        let asset2 = crate::video_editor::media::probe_and_build_asset(&proj.id, &v2, false, "", &paths).unwrap();
        let asset_a = crate::video_editor::media::probe_and_build_asset(&proj.id, &a1, false, "", &paths).unwrap();
        db.upsert_asset(&asset1).unwrap();
        db.upsert_asset(&asset2).unwrap();
        db.upsert_asset(&asset_a).unwrap();

        let mut c1 = NleClip::new_basic("c1".into(), "Clip 1".into(), ClipKind::Video, Some(asset1.id.clone()), 0, 1_500_000);
        c1.color = ClipColorGrade { contrast: 0.1, saturation: 1.15, ..ClipColorGrade::default() };
        c1.effects.push(ClipEffect { id: "e1".into(), effect_id: "vignette".into(), enabled: true, intensity: 0.4, params: BTreeMap::new() });
        let mut c2 = NleClip::new_basic("c2".into(), "Clip 2".into(), ClipKind::Video, Some(asset2.id.clone()), 1_500_000, 1_500_000);
        c2.transition_in = Some(ClipTransition { transition_id: "fade".into(), duration_us: 300_000, params: BTreeMap::new() });
        let mut txt = NleClip::new_basic("t1".into(), "Tiêu đề".into(), ClipKind::Text, None, 200_000, 2_000_000);
        txt.text = Some(TextStyle { content: "Xin chào Việt Nam".into(), font_size: 40.0, animation_preset: "fade".into(), ..TextStyle::default() });
        let ca = NleClip::new_basic("ca".into(), "BGM".into(), ClipKind::Audio, Some(asset_a.id.clone()), 0, 3_000_000);

        tl.tracks[0].clips.push(txt);
        tl.tracks[2].clips.push(c1);
        tl.tracks[2].clips.push(c2);
        tl.tracks[3].clips.push(ca);
        tl.recompute_duration();
        let out_mp4 = tmp.join("exported.mp4");
        let request = NleRenderRequest {
            project_id: proj.id.clone(),
            output_path: out_mp4.to_string_lossy().into_owned(),
            format: "mp4".into(),
            width: 640,
            height: 360,
            fps: RationalFps { num: 30, den: 1 },
            video_codec: "h264".into(),
            audio_codec: Some("aac".into()),
            preset: "fast".into(),
            video_bitrate_kbps: None,
            audio_bitrate_kbps: Some(128),
            crf: Some(24),
            use_hardware: false,
            burn_subtitles: true,
            transparent_alpha: false,
            range_start_us: None,
            range_end_us: None,
        };

        // Older linked WAVs can have a valid audio kind without codec metadata.
        let mut legacy_audio = asset_a.clone();
        legacy_audio.audio_codec = None;
        let (args, _) = build_ffmpeg_command_args(
            &tl,
            &HashMap::from([(legacy_audio.id.clone(), legacy_audio)]),
            &request,
            "libx264",
            Some("aac"),
            &tmp,
            &out_mp4,
        ).unwrap();
        assert!(args.iter().any(|arg| arg.contains("[1:a]")), "Legacy WAV was omitted from the export audio graph");

        db.save_project_timeline(&proj.id, None, tl, false).unwrap();
        let queue = NleRenderQueue::default();
        let job = queue
            .start_export(None, Arc::clone(&db), paths.clone(), request)
            .await
            .unwrap();

        let mut completed = false;
        for _ in 0..60 {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            let jobs = db.list_render_jobs(Some(&proj.id)).unwrap();
            if let Some(j) = jobs.iter().find(|x| x.id == job.id) {
                if j.status == "completed" {
                    completed = true;
                    break;
                }
                assert_ne!(j.status, "failed", "Export failed: {:?}", j.error);
            }
        }
        assert!(completed, "Export did not complete in time");
        let sz = verify_exported_file(&out_mp4, true).unwrap();
        assert!(sz > 5000);

        // Cancel a second export immediately and confirm no corrupt output is published
        let cancelled_mp4 = tmp.join("should_not_exist.mp4");
        let job2 = queue
            .start_export(
                None,
                Arc::clone(&db),
                paths.clone(),
                NleRenderRequest {
                    project_id: proj.id.clone(),
                    output_path: cancelled_mp4.to_string_lossy().into_owned(),
                    format: "mp4".into(),
                    width: 640,
                    height: 360,
                    fps: RationalFps { num: 30, den: 1 },
                    video_codec: "h264".into(),
                    audio_codec: Some("aac".into()),
                    preset: "fast".into(),
                    video_bitrate_kbps: None,
                    audio_bitrate_kbps: None,
                    crf: Some(24),
                    use_hardware: false,
                    burn_subtitles: true,
                    transparent_alpha: false,
                    range_start_us: None,
                    range_end_us: None,
                },
            )
            .await
            .unwrap();
        let _ = queue.cancel(&job2.id).await;
        tokio::time::sleep(std::time::Duration::from_millis(600)).await;
        assert!(!cancelled_mp4.exists(), "Cancelled render must never publish output");

        let _ = fs::remove_dir_all(&tmp);
    }
}
