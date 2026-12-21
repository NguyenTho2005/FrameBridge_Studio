//! Subtitle-to-Voice engine with timing modes A (preserve), B (voice-driven), C (hybrid),
//! real per-cue synthesis, FFmpeg pitch-preserving tempo fit, silence gap insertion,
//! honest karaoke word alignment, and combined track validation.
use super::audio_validate::validate_audio_file;
use super::types::{
    AudioQualityReport, TimingMode, TtsProviderConfig, TtsSynthesisRequest, TtsWordTiming,
};
use super::TtsManager;
use crate::error::{AppError, AppResult};
use crate::paths::{resolve_executable, SecretStore};
use crate::video_editor::subtitles::{export_ass, export_srt, extract_spoken_text};
use crate::video_editor::types::{AssDocumentMeta, SubtitleCue, SubtitleWord, TimeUs};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleToVoiceRequest {
    #[serde(alias = "provider_id")]
    pub provider_id: String,
    #[serde(alias = "voice_id")]
    pub voice_id: Option<String>,
    pub language: Option<String>,
    pub speed: Option<f64>,
    pub pitch: Option<f64>,
    pub volume: Option<f64>,
    #[serde(alias = "timing_mode")]
    pub timing_mode: String, // "preserve_subtitle" | "voice_driven" | "hybrid"
    #[serde(default = "default_gap_ms", alias = "min_gap_ms")]
    pub min_gap_ms: i64,
    #[serde(default, alias = "selected_cue_ids")]
    pub selected_cue_ids: Vec<String>,
    #[serde(default, alias = "include_duplicate_layers")]
    pub include_duplicate_layers: bool,
    #[serde(alias = "output_dir")]
    pub output_dir: String,
    #[serde(alias = "output_format")]
    pub output_format: Option<String>, // "wav" | "mp3"
    pub cues: Vec<SubtitleCue>,
    #[serde(alias = "ass_meta")]
    pub ass_meta: Option<AssDocumentMeta>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    #[serde(default, alias = "bypass_cache")]
    pub bypass_cache: bool,
}

fn default_gap_ms() -> i64 {
    200
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceSegmentResult {
    pub cue_id: String,
    pub index: usize,
    pub spoken_text: String,
    pub audio_path: String,
    pub original_start_us: TimeUs,
    pub original_end_us: TimeUs,
    pub aligned_start_us: TimeUs,
    pub aligned_end_us: TimeUs,
    pub raw_duration_ms: i64,
    pub final_duration_ms: i64,
    pub applied_speed_ratio: f64,
    pub cached: bool,
    pub timing_source: String,
    pub words: Vec<TtsWordTiming>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleToVoiceResult {
    pub job_id: String,
    pub provider_id: String,
    pub voice_id: String,
    pub timing_mode: String,
    pub alignment_mode: String, // "tts_native" | "vtt_cue" | "segment_only"
    pub combined_audio_path: String,
    pub synchronized_srt_path: String,
    pub synchronized_ass_path: String,
    pub total_duration_ms: i64,
    pub segments: Vec<VoiceSegmentResult>,
    pub updated_cues: Vec<SubtitleCue>,
    pub skipped_event_ids: Vec<String>,
    pub warnings: Vec<String>,
    pub audio_quality: AudioQualityReport,
}

pub async fn generate_voice_from_subtitles(
    tts: &TtsManager,
    cfg: &TtsProviderConfig,
    secrets: &SecretStore,
    req: &SubtitleToVoiceRequest,
) -> AppResult<SubtitleToVoiceResult> {
    let out_dir = PathBuf::from(&req.output_dir);
    fs::create_dir_all(&out_dir)?;
    let seg_dir = out_dir.join("segments");
    fs::create_dir_all(&seg_dir)?;

    let mode = TimingMode::parse(&req.timing_mode);
    let min_gap_us = req.min_gap_ms.max(0) * 1000;
    let base_speed = req.speed.unwrap_or(1.0).clamp(0.5, 2.0);
    let format = req
        .output_format
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("wav")
        .to_ascii_lowercase();

    let mut skipped_event_ids = Vec::new();
    let mut active_cues: Vec<SubtitleCue> = Vec::new();
    for cue in &req.cues {
        if cue.is_drawing {
            skipped_event_ids.push(cue.id.clone());
            continue;
        }
        if cue.is_duplicate_layer && !req.include_duplicate_layers {
            skipped_event_ids.push(cue.id.clone());
            continue;
        }
        if !req.selected_cue_ids.is_empty() && !req.selected_cue_ids.contains(&cue.id) {
            skipped_event_ids.push(cue.id.clone());
            continue;
        }
        let spoken = cue
            .spoken_text
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(String::from)
            .unwrap_or_else(|| extract_spoken_text(&cue.text));
        if spoken.trim().is_empty() {
            skipped_event_ids.push(cue.id.clone());
            continue;
        }
        let mut c = cue.clone();
        c.spoken_text = Some(spoken);
        active_cues.push(c);
    }

    if active_cues.is_empty() {
        return Err(AppError::Validation(
            "No speakable subtitle cues selected (all were empty, drawing, or duplicate layers).".into(),
        ));
    }

    let job_id = uuid::Uuid::new_v4().to_string();
    let cancel_rx = tts.register_job(job_id.clone(), active_cues.len()).await;

    let mut warnings = Vec::new();
    let mut segments = Vec::new();
    let mut updated_cues = req.cues.clone();
    let mut voice_used = req
        .voice_id
        .clone()
        .or_else(|| cfg.default_voice.clone())
        .unwrap_or_default();
    let mut real_word_count = 0usize;
    let mut seen_vtt_timing = false;
    let mut seen_native_timing = false;
    let mut cursor_us: TimeUs = active_cues[0].start_us.max(0);

    for (idx, cue) in active_cues.iter().enumerate() {
        if *cancel_rx.borrow() {
            tts.finish_cancel_handle(&job_id).await;
            return Err(AppError::Process("Subtitle-to-voice job cancelled.".into()));
        }
        let spoken = cue.spoken_text.as_deref().unwrap_or(&cue.text);
        let seg_wav = seg_dir.join(format!("seg_{:03}_{}.wav", idx + 1, &cue.id[..cue.id.len().min(8)]));
        let synth_req = TtsSynthesisRequest {
            provider_id: cfg.id.clone(),
            text: spoken.to_string(),
            voice_id: req.voice_id.clone(),
            language: req.language.clone(),
            speed: Some(base_speed),
            pitch: req.pitch,
            volume: req.volume,
            output_format: Some("wav".into()),
            output_path: Some(seg_wav.to_string_lossy().into_owned()),
            bypass_cache: req.bypass_cache,
        };
        let res = match tts
            .synthesize(cfg, secrets, &synth_req, Some(job_id.clone()), Some(cancel_rx.clone()))
            .await
        {
            Ok(r) => r,
            Err(e) => {
                let status = if *cancel_rx.borrow() { "cancelled" } else { "failed" };
                let _ = tts
                    .update_job(&job_id, status, idx as f64 / active_cues.len() as f64, idx, active_cues.len(), e.to_string(), Some(e.to_string()), None)
                    .await;
                tts.finish_cancel_handle(&job_id).await;
                return Err(e);
            }
        };
        voice_used = res.voice_id.clone();

        let raw_dur_us = res.duration_ms.max(10) * 1000;
        let orig_window_us = (cue.end_us - cue.start_us).max(100_000);
        let mut applied_ratio = 1.0_f64;
        let mut final_seg_path = PathBuf::from(&res.audio_path);
        let mut final_dur_us = raw_dur_us;
        let mut seg_warning = None;

        if cue.has_karaoke_tags && (raw_dur_us - orig_window_us).abs() > 400_000 {
            seg_warning = Some(format!(
                "Cue {} original ASS karaoke timing ({}ms) differs from generated voice ({}ms).",
                idx + 1,
                orig_window_us / 1000,
                raw_dur_us / 1000
            ));
        }

        let (aligned_start_us, aligned_end_us) = match mode {
            TimingMode::PreserveSubtitle => {
                if raw_dur_us > orig_window_us {
                    let needed = (raw_dur_us as f64 / orig_window_us as f64).min(1.30);
                    if needed > 1.02 {
                        let fit_path = seg_dir.join(format!("seg_{:03}_fit.wav", idx + 1));
                        if apply_atempo(&final_seg_path, &fit_path, needed).is_ok() {
                            let aq = validate_audio_file(&fit_path);
                            if aq.ok {
                                final_seg_path = fit_path;
                                final_dur_us = (aq.duration_secs * 1_000_000.0).round() as TimeUs;
                                applied_ratio = needed;
                            }
                        }
                    }
                    if final_dur_us > orig_window_us + 120_000 {
                        let w = format!(
                            "Cue {} exceeds its subtitle window ({}ms speech vs {}ms cue) even after bounded {:.2}x tempo fit.",
                            idx + 1,
                            final_dur_us / 1000,
                            orig_window_us / 1000,
                            applied_ratio
                        );
                        warnings.push(w.clone());
                        seg_warning = Some(w);
                    }
                }
                (cue.start_us, cue.end_us)
            }
            TimingMode::VoiceDriven => {
                let start = if idx == 0 {
                    cue.start_us.max(0)
                } else {
                    cursor_us.max(cue.start_us)
                };
                let end = start + final_dur_us;
                cursor_us = end + min_gap_us;
                (start, end)
            }
            TimingMode::Hybrid => {
                let max_shift_us = 350_000;
                let anchor_start = if idx == 0 {
                    cue.start_us.max(0)
                } else {
                    cursor_us.min(cue.start_us + max_shift_us).max(cursor_us)
                };
                let target_window = (cue.end_us - anchor_start).max(orig_window_us / 2);
                if raw_dur_us > target_window {
                    let needed = (raw_dur_us as f64 / target_window as f64).min(1.22);
                    if needed > 1.02 {
                        let fit_path = seg_dir.join(format!("seg_{:03}_hyb.wav", idx + 1));
                        if apply_atempo(&final_seg_path, &fit_path, needed).is_ok() {
                            let aq = validate_audio_file(&fit_path);
                            if aq.ok {
                                final_seg_path = fit_path;
                                final_dur_us = (aq.duration_secs * 1_000_000.0).round() as TimeUs;
                                applied_ratio = needed;
                            }
                        }
                    }
                }
                let end = anchor_start + final_dur_us;
                cursor_us = end + min_gap_us;
                (anchor_start, end)
            }
        };

        // Rescale real word timestamps only when provider actually supplied them.
        let mut adjusted_words = Vec::new();
        if !res.words.is_empty() {
            if res.timing_source == "tts_native" {
                seen_native_timing = true;
            } else if res.timing_source == "vtt_cue" {
                seen_vtt_timing = true;
            }
            let scale = if applied_ratio > 0.01 { 1.0 / applied_ratio } else { 1.0 };
            for w in &res.words {
                let s_ms = (w.start_ms as f64 * scale).round() as i64;
                let e_ms = (w.end_ms as f64 * scale).round() as i64;
                adjusted_words.push(TtsWordTiming {
                    word: w.word.clone(),
                    start_ms: s_ms.max(0),
                    end_ms: e_ms.max(s_ms + 10),
                    timing_source: w.timing_source.clone(),
                });
            }
            real_word_count += adjusted_words.len();
        }

        // Update corresponding cue in updated_cues without mutating non-spoken duplicate/drawing layers
        if let Some(target_cue) = updated_cues.iter_mut().find(|c| c.id == cue.id) {
            target_cue.start_us = aligned_start_us;
            target_cue.end_us = aligned_end_us;
            if !adjusted_words.is_empty() {
                target_cue.words = adjusted_words
                    .iter()
                    .map(|w| SubtitleWord {
                        text: w.word.clone(),
                        start_us: w.start_ms * 1000,
                        end_us: w.end_ms * 1000,
                    })
                    .collect();
                target_cue.timing_source = Some(res.timing_source.clone());
            } else {
                target_cue.timing_source = Some("segment_only".into());
            }
        }

        segments.push(VoiceSegmentResult {
            cue_id: cue.id.clone(),
            index: idx + 1,
            spoken_text: spoken.to_string(),
            audio_path: final_seg_path.to_string_lossy().into_owned(),
            original_start_us: cue.start_us,
            original_end_us: cue.end_us,
            aligned_start_us,
            aligned_end_us,
            raw_duration_ms: raw_dur_us / 1000,
            final_duration_ms: final_dur_us / 1000,
            applied_speed_ratio: applied_ratio,
            cached: res.cached,
            timing_source: res.timing_source,
            words: adjusted_words,
            warning: seg_warning,
        });

        let _ = tts
            .update_job(
                &job_id,
                "running",
                (idx + 1) as f64 / active_cues.len() as f64,
                idx + 1,
                active_cues.len(),
                format!("Synthesized {}/{} segments", idx + 1, active_cues.len()),
                None,
                None,
            )
            .await;
    }

    let combined_wav = out_dir.join("voiceover.wav");
    let combined_final = if format == "mp3" {
        out_dir.join("voiceover.mp3")
    } else {
        combined_wav.clone()
    };

    mix_segments_to_track(&segments, &combined_wav)?;
    if format == "mp3" {
        super::adapters::ensure_audio_format(&combined_wav, &combined_final, "mp3")?;
    }

    let quality = validate_audio_file(&combined_final);
    if !quality.ok {
        let msg = format!("Combined voiceover failed validation: {}", quality.issues.join("; "));
        let _ = tts
            .update_job(&job_id, "failed", 0.0, segments.len(), active_cues.len(), msg.clone(), Some(msg.clone()), None)
            .await;
        tts.finish_cancel_handle(&job_id).await;
        return Err(AppError::Process(msg));
    }

    let alignment_mode = if seen_native_timing && real_word_count > 0 {
        "tts_native"
    } else if seen_vtt_timing && real_word_count > 0 {
        "vtt_cue"
    } else {
        warnings.push("Provider did not supply word timestamps; using sentence/segment-level synchronization only.".into());
        "segment_only"
    }
    .to_string();

    let sync_srt_path = out_dir.join("synchronized.srt");
    let sync_ass_path = out_dir.join("synchronized.ass");
    fs::write(&sync_srt_path, export_srt(&updated_cues))?;
    fs::write(
        &sync_ass_path,
        export_ass(
            &updated_cues,
            req.ass_meta.as_ref(),
            req.width.unwrap_or(1920),
            req.height.unwrap_or(1080),
            alignment_mode == "tts_native",
        ),
    )?;

    let total_duration_ms = (quality.duration_secs * 1000.0).round() as i64;
    let final_str = combined_final.to_string_lossy().into_owned();
    let _ = tts
        .update_job(
            &job_id,
            "completed",
            1.0,
            segments.len(),
            active_cues.len(),
            format!("Voiceover ready ({total_duration_ms}ms, {alignment_mode})"),
            None,
            Some(final_str.clone()),
        )
        .await;
    tts.finish_cancel_handle(&job_id).await;

    Ok(SubtitleToVoiceResult {
        job_id,
        provider_id: cfg.id.clone(),
        voice_id: voice_used,
        timing_mode: mode.as_str().into(),
        alignment_mode,
        combined_audio_path: final_str,
        synchronized_srt_path: sync_srt_path.to_string_lossy().into_owned(),
        synchronized_ass_path: sync_ass_path.to_string_lossy().into_owned(),
        total_duration_ms,
        segments,
        updated_cues,
        skipped_event_ids,
        warnings,
        audio_quality: quality,
    })
}

fn apply_atempo(src: &Path, dst: &Path, ratio: f64) -> AppResult<()> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("ffmpeg required for tempo fitting".into()))?;
    let clamped = ratio.clamp(0.5, 2.0);
    let out = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-i"])
        .arg(src)
        .args(["-af", &format!("atempo={clamped:.4}"), "-ar", "24000", "-ac", "1", "-c:a", "pcm_s16le"])
        .arg(dst)
        .stdin(Stdio::null())
        .output()?;
    if !out.status.success() {
        return Err(AppError::Process(format!(
            "atempo failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(())
}

/// Mixes timed voice segments onto one clean 24kHz mono WAV track using FFmpeg `adelay` + `amix`.
pub fn mix_segments_to_track(segments: &[VoiceSegmentResult], out_wav: &Path) -> AppResult<()> {
    if segments.is_empty() {
        return Err(AppError::Validation("No voice segments to mix.".into()));
    }
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("ffmpeg required to assemble voiceover track".into()))?;
    let mut args: Vec<String> = vec!["-v".into(), "error".into(), "-y".into()];
    let mut filter_parts = Vec::new();
    let mut labels = Vec::new();
    for (i, seg) in segments.iter().enumerate() {
        args.push("-i".into());
        args.push(seg.audio_path.clone());
        let delay_ms = (seg.aligned_start_us.max(0) / 1000) as i64;
        let lbl = format!("s{i}");
        if delay_ms > 0 {
            filter_parts.push(format!("[{i}:a]aresample=24000,aformat=channel_layouts=mono,adelay={delay_ms}|{delay_ms}[{lbl}]"));
        } else {
            filter_parts.push(format!("[{i}:a]aresample=24000,aformat=channel_layouts=mono[{lbl}]"));
        }
        labels.push(format!("[{lbl}]"));
    }
    if segments.len() == 1 {
        filter_parts.push(format!("{}anull[outa]", labels[0]));
    } else {
        filter_parts.push(format!(
            "{}amix=inputs={}:duration=longest:dropout_transition=0:normalize=0[outa]",
            labels.join(""),
            segments.len()
        ));
    }
    args.extend([
        "-filter_complex".into(),
        filter_parts.join(";"),
        "-map".into(),
        "[outa]".into(),
        "-ar".into(),
        "24000".into(),
        "-ac".into(),
        "1".into(),
        "-c:a".into(),
        "pcm_s16le".into(),
        out_wav.to_string_lossy().into_owned(),
    ]);
    let out = Command::new(ffmpeg).args(&args).stdin(Stdio::null()).output()?;
    if !out.status.success() {
        return Err(AppError::Process(format!(
            "Failed to mix narration segments: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video_editor::subtitles::make_cue;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn subtitle_to_voice_handles_modes_and_skips_drawing_and_duplicates() {
        if resolve_executable("ffmpeg").is_none() || resolve_executable("ffprobe").is_none() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("fb_s2v_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let fixture_wav = dir.join("speech.wav");
        Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=520:duration=0.6", "-ar", "24000", "-ac", "1"])
            .arg(&fixture_wav).status().unwrap();
        let bytes = fs::read(&fixture_wav).unwrap();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let srv = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else { break };
                let mut buf = vec![0u8; 4096];
                let _ = sock.read(&mut buf).await;
                let hdr = format!("HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len());
                let _ = sock.write_all(hdr.as_bytes()).await;
                let _ = sock.write_all(&bytes).await;
            }
        });

        let secrets = SecretStore::new(dir.join("secrets.json"));
        let tts = TtsManager::new(&dir);
        let cfg = TtsProviderConfig {
            id: "mock-proto".into(),
            name: "Protocol Fixture".into(),
            provider_type: "zerotts".into(),
            schema_version: "1.0".into(),
            endpoint_url: Some(format!("http://127.0.0.1:{port}")),
            executable_path: None,
            working_dir: None,
            args_template: vec![],
            voice_list_args: vec![],
            model_path: None,
            start_command: vec![],
            stop_command: vec![],
            start_stop_approved: false,
            external_transfer_approved: false,
            voice_clone_consent: false,
            timeout_secs: 10,
            default_voice: Some("quangminh".into()),
            default_language: "vi-VN".into(),
            output_format: "wav".into(),
            extra_headers: Default::default(),
            auth_header: None,
            secret_ref: None,
            has_secret: false,
            is_default: true,
            enabled: true,
            created_at: String::new(),
            updated_at: String::new(),
        };

        let mut c1 = make_cue(0, 400_000, "Xin chào Việt Nam".into());
        let mut c2_dup = make_cue(0, 400_000, "Xin chào Việt Nam".into());
        c2_dup.is_duplicate_layer = true;
        let mut c3_draw = make_cue(0, 400_000, "m 0 0 l 50 50".into());
        c3_draw.is_drawing = true;
        let c4 = make_cue(500_000, 1_500_000, "Chào mừng bạn!".into());
        c1.id = "c1".into();
        c2_dup.id = "c2".into();
        c3_draw.id = "c3".into();
        let mut c4 = c4;
        c4.id = "c4".into();

        // Mode B: voice_driven prevents overlap and extends timeline naturally
        let res_b = generate_voice_from_subtitles(
            &tts, &cfg, &secrets,
            &SubtitleToVoiceRequest {
                provider_id: cfg.id.clone(),
                voice_id: Some("quangminh".into()),
                language: Some("vi-VN".into()),
                speed: Some(1.0),
                pitch: Some(0.0),
                volume: Some(1.0),
                timing_mode: "voice_driven".into(),
                min_gap_ms: 200,
                selected_cue_ids: vec![],
                include_duplicate_layers: false,
                output_dir: dir.join("out_b").to_string_lossy().into_owned(),
                output_format: Some("wav".into()),
                cues: vec![c1.clone(), c2_dup.clone(), c3_draw.clone(), c4.clone()],
                ass_meta: None,
                width: Some(1080),
                height: Some(1920),
                bypass_cache: false,
            },
        ).await.unwrap();
        assert_eq!(res_b.segments.len(), 2);
        assert_eq!(res_b.skipped_event_ids.len(), 2);
        assert!(res_b.segments[1].aligned_start_us >= res_b.segments[0].aligned_end_us + 180_000);
        assert!(res_b.audio_quality.ok && !res_b.audio_quality.is_silent);
        assert_eq!(res_b.alignment_mode, "segment_only");

        // Mode A: preserve_subtitle keeps original cue timing and reports overflow
        let res_a = generate_voice_from_subtitles(
            &tts, &cfg, &secrets,
            &SubtitleToVoiceRequest {
                provider_id: cfg.id.clone(),
                voice_id: Some("quangminh".into()),
                language: Some("vi-VN".into()),
                speed: Some(1.0),
                pitch: Some(0.0),
                volume: Some(1.0),
                timing_mode: "preserve_subtitle".into(),
                min_gap_ms: 200,
                selected_cue_ids: vec![],
                include_duplicate_layers: false,
                output_dir: dir.join("out_a").to_string_lossy().into_owned(),
                output_format: Some("wav".into()),
                cues: vec![c1, c4],
                ass_meta: None,
                width: Some(1080),
                height: Some(1920),
                bypass_cache: false,
            },
        ).await.unwrap();
        assert_eq!(res_a.segments[0].aligned_start_us, 0);
        assert_eq!(res_a.segments[0].aligned_end_us, 400_000);
        assert!(res_a.segments[0].cached); // cache reused from Mode B!

        srv.abort();
        let _ = fs::remove_dir_all(&dir);
    }
}
