//! Non-destructive FFmpeg Audio Editor, multi-track mixer with real sidechain music ducking,
//! and objective audio analysis (reusing `video_editor::audio` and `tts::audio_validate`).
use super::types::{AudioAnalysisReport, SilenceSpan};
use crate::engines::media_probe::{extract_waveform_peaks, probe_media};
use crate::error::{AppError, AppResult};
use crate::paths::resolve_executable;
use crate::tts::audio_validate::validate_audio_file;
use crate::video_editor::audio::{detect_silence, measure_loudness};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioEditRequest {
    pub source_path: String,
    pub output_path: String,
    pub trim_start_secs: Option<f64>,
    pub trim_end_secs: Option<f64>,
    pub fade_in_secs: Option<f64>,
    pub fade_out_secs: Option<f64>,
    pub gain_db: Option<f64>,
    pub speed: Option<f64>,
    pub pan: Option<f64>,
    pub normalize_lufs: Option<f64>,
    pub trim_silence: Option<bool>,
    pub noise_reduction: Option<f64>, // 0.0..=1.0
    pub compressor: Option<bool>,
    pub limiter: Option<bool>,
    pub eq_low_db: Option<f64>,
    pub eq_mid_db: Option<f64>,
    pub eq_high_db: Option<f64>,
    pub format: Option<String>, // "wav" | "mp3" | "flac" | "aac" | "m4a"
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioMixTrack {
    pub path: String,
    #[serde(default)]
    pub start_secs: f64,
    #[serde(default = "one")]
    pub volume: f64,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub is_narration: bool,
}
fn one() -> f64 {
    1.0
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioEditResult {
    pub output_path: String,
    pub duration_secs: f64,
    pub size_bytes: u64,
    pub format: String,
    pub applied_filters: Vec<String>,
}

pub fn analyze_audio_file(path: &Path, peak_count: usize) -> AppResult<AudioAnalysisReport> {
    if !path.is_file() {
        return Err(AppError::NotFound(format!("Audio file not found: {}", path.display())));
    }
    let quality = validate_audio_file(path);
    let loudness = measure_loudness(path).ok();
    let silences = detect_silence(path, -42.0, 0.35)
        .unwrap_or_default()
        .into_iter()
        .map(|s| SilenceSpan {
            start_secs: s.start_us as f64 / 1_000_000.0,
            end_secs: s.end_us as f64 / 1_000_000.0,
            duration_secs: s.duration_us as f64 / 1_000_000.0,
        })
        .collect();
    let waveform_peaks = extract_waveform_peaks(path, peak_count.clamp(16, 1024))
        .map(|w| w.peaks)
        .unwrap_or_default();

    let mut issues = quality.issues;
    if let Some(ref l) = loudness {
        if l.true_peak_db > -0.1 {
            issues.push(format!("True peak {:.1} dB exceeds safe headroom.", l.true_peak_db));
        }
    }

    Ok(AudioAnalysisReport {
        path: path.to_string_lossy().into_owned(),
        duration_secs: quality.duration_secs,
        codec: quality.codec,
        sample_rate: quality.sample_rate,
        channels: quality.channels,
        size_bytes: quality.size_bytes,
        mean_volume_db: quality.mean_volume_db,
        max_volume_db: quality.max_volume_db,
        integrated_lufs: loudness.as_ref().map(|l| l.integrated_lufs),
        loudness_range: loudness.as_ref().map(|l| l.loudness_range),
        true_peak_db: loudness.as_ref().map(|l| l.true_peak_db),
        is_silent: quality.is_silent,
        is_clipped: quality.is_clipped,
        silence_segments: silences,
        waveform_peaks,
        issues,
    })
}

pub fn process_audio_edit(req: &AudioEditRequest) -> AppResult<AudioEditResult> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("ffmpeg is not installed".into()))?;
    let src = Path::new(&req.source_path);
    if !src.is_file() {
        return Err(AppError::NotFound(format!("Source audio not found: {}", src.display())));
    }
    let dst = PathBuf::from(&req.output_path);
    if fs::canonicalize(src).ok() == fs::canonicalize(&dst).ok() {
        return Err(AppError::Validation(
            "Non-destructive edit refused: outputPath must differ from sourcePath.".into(),
        ));
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }

    let meta = probe_media(src).ok();
    let src_dur = meta.as_ref().map(|m| m.duration_secs).unwrap_or(0.0);
    let mut filters = Vec::new();

    if req.trim_start_secs.is_some() || req.trim_end_secs.is_some() {
        let s = req.trim_start_secs.unwrap_or(0.0).max(0.0);
        let e = req.trim_end_secs.unwrap_or(src_dur).max(s + 0.05);
        filters.push(format!("atrim=start={s:.3}:end={e:.3},asetpts=PTS-STARTPTS"));
    }
    if req.trim_silence.unwrap_or(false) {
        filters.push("silenceremove=start_periods=1:start_threshold=-42dB:stop_periods=-1:stop_duration=0.35:stop_threshold=-42dB".into());
    }
    if let Some(spd) = req.speed {
        let mut rem = spd.clamp(0.25, 4.0);
        if (rem - 1.0).abs() > 0.01 {
            while rem > 2.0 {
                filters.push("atempo=2.0".into());
                rem /= 2.0;
            }
            while rem < 0.5 {
                filters.push("atempo=0.5".into());
                rem /= 0.5;
            }
            filters.push(format!("atempo={rem:.4}"));
        }
    }
    if let Some(db) = req.gain_db {
        if db.abs() > 0.05 {
            filters.push(format!("volume={:.2}dB", db.clamp(-36.0, 24.0)));
        }
    }
    if let Some(pan) = req.pan {
        if pan.abs() > 0.01 {
            let left = (1.0 - pan.max(0.0)).clamp(0.0, 1.0);
            let right = (1.0 + pan.min(0.0)).clamp(0.0, 1.0);
            filters.push(format!("aformat=channel_layouts=stereo,pan=stereo|c0={left:.3}*c0|c1={right:.3}*c1"));
        }
    }
    if let Some(nr) = req.noise_reduction {
        if nr > 0.02 {
            let nf = (-20.0 - nr.clamp(0.0, 1.0) * 28.0).clamp(-50.0, -15.0);
            filters.push(format!("afftdn=nf={nf:.1}"));
        }
    }
    if let Some(g) = req.eq_low_db {
        if g.abs() > 0.2 {
            filters.push(format!("equalizer=f=120:t=q:w=1.0:g={:.1}", g.clamp(-18.0, 18.0)));
        }
    }
    if let Some(g) = req.eq_mid_db {
        if g.abs() > 0.2 {
            filters.push(format!("equalizer=f=1200:t=q:w=1.2:g={:.1}", g.clamp(-18.0, 18.0)));
        }
    }
    if let Some(g) = req.eq_high_db {
        if g.abs() > 0.2 {
            filters.push(format!("equalizer=f=6500:t=q:w=1.0:g={:.1}", g.clamp(-18.0, 18.0)));
        }
    }
    if req.compressor.unwrap_or(false) {
        filters.push("acompressor=threshold=-18dB:ratio=3:attack=20:release=180".into());
    }
    if let Some(lufs) = req.normalize_lufs {
        filters.push(format!("loudnorm=I={:.1}:TP=-1.5:LRA=11", lufs.clamp(-30.0, -5.0)));
    }
    if req.limiter.unwrap_or(false) {
        filters.push("alimiter=limit=0.95".into());
    }
    if let Some(fi) = req.fade_in_secs {
        if fi > 0.01 {
            filters.push(format!("afade=t=in:st=0:d={fi:.3}"));
        }
    }
    if let Some(fo) = req.fade_out_secs {
        if fo > 0.01 {
            let trimmed_dur = match (req.trim_start_secs, req.trim_end_secs) {
                (Some(s), Some(e)) => (e - s).max(fo),
                (Some(s), None) => (src_dur - s).max(fo),
                (None, Some(e)) => e.max(fo),
                _ => src_dur,
            };
            let eff_dur = trimmed_dur / req.speed.unwrap_or(1.0).clamp(0.25, 4.0);
            if eff_dur > fo {
                filters.push(format!("afade=t=out:st={:.3}:d={fo:.3}", eff_dur - fo));
            }
        }
    }

    let fmt = req
        .format
        .as_deref()
        .or_else(|| dst.extension().and_then(|e| e.to_str()))
        .unwrap_or("wav")
        .to_ascii_lowercase();

    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-y", "-v", "error", "-i"]).arg(src);
    if !filters.is_empty() {
        cmd.args(["-af", &filters.join(",")]);
    }
    match fmt.as_str() {
        "mp3" => { cmd.args(["-c:a", "libmp3lame", "-q:a", "2"]); }
        "flac" => { cmd.args(["-c:a", "flac"]); }
        "aac" | "m4a" => { cmd.args(["-c:a", "aac", "-b:a", "192k"]); }
        "ogg" => { cmd.args(["-c:a", "libvorbis", "-q:a", "5"]); }
        _ => { cmd.args(["-c:a", "pcm_s16le", "-ar", "48000"]); }
    }
    cmd.arg(&dst).stdin(Stdio::null());
    let out = cmd.output()?;
    if !out.status.success() {
        return Err(AppError::Process(format!(
            "FFmpeg audio edit failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    let size_bytes = fs::metadata(&dst)?.len();
    let out_dur = probe_media(&dst).map(|m| m.duration_secs).unwrap_or(0.0);
    Ok(AudioEditResult {
        output_path: dst.to_string_lossy().into_owned(),
        duration_secs: out_dur,
        size_bytes,
        format: fmt,
        applied_filters: filters,
    })
}

/// Mix multiple audio tracks with optional real sidechain music ducking.
pub fn mix_audio_tracks(
    tracks: &[AudioMixTrack],
    output_path: &Path,
    duck_music: bool,
    duck_amount_ratio: f64,
) -> AppResult<AudioEditResult> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("ffmpeg is not installed".into()))?;
    let active: Vec<&AudioMixTrack> = tracks
        .iter()
        .filter(|t| !t.muted && Path::new(&t.path).is_file())
        .collect();
    if active.is_empty() {
        return Err(AppError::Validation("No valid unmuted audio tracks to mix.".into()));
    }
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-y", "-v", "error"]);
    for t in &active {
        cmd.args(["-i", &t.path]);
    }

    let mut graph = Vec::new();
    let mut narr_labels = Vec::new();
    let mut bg_labels = Vec::new();
    for (i, t) in active.iter().enumerate() {
        let delay_ms = (t.start_secs.max(0.0) * 1000.0).round() as i64;
        let lbl = format!("a{i}");
        let delay_part = if delay_ms > 0 {
            format!(",adelay={delay_ms}|{delay_ms}")
        } else {
            String::new()
        };
        graph.push(format!(
            "[{i}:a]aformat=sample_rates=48000:channel_layouts=stereo,volume={:.3}{delay_part}[{lbl}]",
            t.volume.clamp(0.0, 4.0)
        ));
        if t.is_narration {
            narr_labels.push(format!("[{lbl}]"));
        } else {
            bg_labels.push(format!("[{lbl}]"));
        }
    }

    let mut applied = vec!["amix".to_string()];
    let out_label = if duck_music && !narr_labels.is_empty() && !bg_labels.is_empty() {
        let narr_sum = if narr_labels.len() > 1 {
            graph.push(format!("{}amix=inputs={}:normalize=0[narr_raw]", narr_labels.join(""), narr_labels.len()));
            "[narr_raw]".to_string()
        } else {
            narr_labels[0].clone()
        };
        graph.push(format!("{narr_sum}asplit=2[narr_sc][narr_mix]"));
        let bg_sum = if bg_labels.len() > 1 {
            graph.push(format!("{}amix=inputs={}:normalize=0[bg_raw]", bg_labels.join(""), bg_labels.len()));
            "[bg_raw]".to_string()
        } else {
            bg_labels[0].clone()
        };
        let ratio = duck_amount_ratio.clamp(2.0, 20.0);
        graph.push(format!(
            "{bg_sum}[narr_sc]sidechaincompress=threshold=0.03:ratio={ratio:.1}:attack=40:release=350[bg_ducked]"
        ));
        graph.push("[narr_mix][bg_ducked]amix=inputs=2:duration=longest:normalize=0[out]".into());
        applied.push("sidechaincompress".into());
        "[out]"
    } else {
        let all_lbls: String = (0..active.len()).map(|i| format!("[a{i}]")).collect();
        graph.push(format!(
            "{all_lbls}amix=inputs={}:duration=longest:normalize=0[out]",
            active.len()
        ));
        "[out]"
    };

    cmd.args(["-filter_complex", &graph.join(";"), "-map", out_label, "-c:a", "pcm_s16le"])
        .arg(output_path)
        .stdin(Stdio::null());
    let out = cmd.output()?;
    if !out.status.success() {
        return Err(AppError::Process(format!(
            "FFmpeg audio mix failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    let size_bytes = fs::metadata(output_path)?.len();
    let dur = probe_media(output_path).map(|m| m.duration_secs).unwrap_or(0.0);
    Ok(AudioEditResult {
        output_path: output_path.to_string_lossy().into_owned(),
        duration_secs: dur,
        size_bytes,
        format: "wav".into(),
        applied_filters: applied,
    })
}

/// Extract audio track from video into a 16 kHz mono WAV for STT or a 48 kHz stereo WAV for dubbing.
pub fn extract_audio_from_media(
    source_path: &Path,
    output_path: &Path,
    sample_rate: u32,
    channels: u32,
) -> AppResult<PathBuf> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("ffmpeg is not installed".into()))?;
    if !source_path.is_file() {
        return Err(AppError::NotFound(format!("Media file not found: {}", source_path.display())));
    }
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let out = Command::new(ffmpeg)
        .args(["-y", "-v", "error", "-i"])
        .arg(source_path)
        .args([
            "-vn",
            "-ac",
            &channels.clamp(1, 2).to_string(),
            "-ar",
            &sample_rate.clamp(8000, 48000).to_string(),
            "-c:a",
            "pcm_s16le",
        ])
        .arg(output_path)
        .stdin(Stdio::null())
        .output()?;
    if !out.status.success() {
        return Err(AppError::Process(format!(
            "Audio extraction failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(output_path.to_path_buf())
}
