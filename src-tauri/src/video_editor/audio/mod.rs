use crate::error::{AppError, AppResult};
use crate::paths::resolve_executable;
use crate::video_editor::types::{AudioSettings, TimeUs, US_PER_SEC};
use serde::{Deserialize, Serialize};
use std::io::{BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SilenceSegment {
    pub start_us: TimeUs,
    pub end_us: TimeUs,
    pub duration_us: TimeUs,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoudnessReport {
    pub integrated_lufs: f64,
    pub loudness_range: f64,
    pub true_peak_db: f64,
}

pub fn build_audio_filters(a: &AudioSettings, clip_dur_us: TimeUs, speed: f64) -> Vec<String> {
    if a.muted {
        return vec!["volume=0".into()];
    }
    let mut filters = Vec::new();
    let spd = speed.clamp(0.25, 4.0);
    if (spd - 1.0).abs() > 0.01 {
        if a.preserve_pitch {
            // Chain atempo stages because each stage supports [0.5, 2.0]
            let mut remaining = spd;
            while remaining > 2.0 {
                filters.push("atempo=2.0".into());
                remaining /= 2.0;
            }
            while remaining < 0.5 {
                filters.push("atempo=0.5".into());
                remaining /= 0.5;
            }
            filters.push(format!("atempo={remaining:.4}"));
        } else {
            filters.push(format!("aresample=48000,asetrate=48000*{spd:.4},aresample=48000"));
        }
    }
    if a.pitch_semitones.abs() > 0.05 {
        let factor = 2.0_f64.powf(a.pitch_semitones / 12.0);
        filters.push(format!("aresample=48000,asetrate=48000*{factor:.4},aresample=48000,atempo={:.4}", (1.0 / factor).clamp(0.5, 2.0)));
    }
    if (a.volume - 1.0).abs() > 0.005 {
        filters.push(format!("volume={:.3}", a.volume.clamp(0.0, 4.0)));
    }
    if a.pan.abs() > 0.01 {
        let left = (1.0 - a.pan.max(0.0)).clamp(0.0, 1.0);
        let right = (1.0 + a.pan.min(0.0)).clamp(0.0, 1.0);
        filters.push(format!("aformat=channel_layouts=stereo,pan=stereo|c0={left:.3}*c0|c1={right:.3}*c1"));
    }
    if a.eq_low_db.abs() > 0.2 {
        filters.push(format!("equalizer=f=120:t=q:w=1.0:g={:.1}", a.eq_low_db.clamp(-18.0, 18.0)));
    }
    if a.eq_mid_db.abs() > 0.2 {
        filters.push(format!("equalizer=f=1200:t=q:w=1.2:g={:.1}", a.eq_mid_db.clamp(-18.0, 18.0)));
    }
    if a.eq_high_db.abs() > 0.2 {
        filters.push(format!("equalizer=f=6500:t=q:w=1.0:g={:.1}", a.eq_high_db.clamp(-18.0, 18.0)));
    }
    if a.voice_enhance {
        filters.push("highpass=f=85,lowpass=f=12000,equalizer=f=3200:t=q:w=1.4:g=2.5".into());
    }
    if a.noise_reduction > 0.02 {
        let nf = (-20.0 - a.noise_reduction * 28.0).clamp(-50.0, -15.0);
        filters.push(format!("afftdn=nf={nf:.1}"));
    }
    if a.compressor_enabled {
        filters.push("acompressor=threshold=-18dB:ratio=3:attack=20:release=180".into());
    }
    if let Some(target_lufs) = a.normalize_lufs {
        filters.push(format!("loudnorm=I={:.1}:TP=-1.5:LRA=11", target_lufs.clamp(-30.0, -5.0)));
    }
    if a.fade_in_us > 10_000 {
        filters.push(format!("afade=t=in:st=0:d={:.3}", a.fade_in_us as f64 / US_PER_SEC as f64));
    }
    if a.fade_out_us > 10_000 && clip_dur_us >= a.fade_out_us {
        let start = (clip_dur_us - a.fade_out_us) as f64 / US_PER_SEC as f64;
        let dur = a.fade_out_us as f64 / US_PER_SEC as f64;
        filters.push(format!("afade=t=out:st={start:.3}:d={dur:.3}"));
    }
    filters
}

pub fn detect_silence(path: &Path, noise_db: f64, min_duration_secs: f64) -> AppResult<Vec<SilenceSegment>> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("ffmpeg not installed".into()))?;
    let out = Command::new(ffmpeg)
        .args(["-v", "info", "-i"])
        .arg(path)
        .args([
            "-af",
            &format!("silencedetect=noise={noise_db:.1}dB:d={min_duration_secs:.2}"),
            "-f",
            "null",
            "-",
        ])
        .stdin(Stdio::null())
        .output()?;
    let log = String::from_utf8_lossy(&out.stderr);
    let mut segments = Vec::new();
    let mut cur_start: Option<f64> = None;
    for line in log.lines() {
        if let Some(idx) = line.find("silence_start:") {
            let val = line[idx + 14..].split_whitespace().next().unwrap_or("");
            cur_start = val.parse::<f64>().ok();
        } else if let Some(idx) = line.find("silence_end:") {
            let val = line[idx + 12..].split_whitespace().next().unwrap_or("");
            if let (Some(s), Ok(e)) = (cur_start.take(), val.parse::<f64>()) {
                if e > s {
                    let s_us = (s * US_PER_SEC as f64).round() as TimeUs;
                    let e_us = (e * US_PER_SEC as f64).round() as TimeUs;
                    segments.push(SilenceSegment {
                        start_us: s_us,
                        end_us: e_us,
                        duration_us: e_us - s_us,
                    });
                }
            }
        }
    }
    Ok(segments)
}

pub fn measure_loudness(path: &Path) -> AppResult<LoudnessReport> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("ffmpeg not installed".into()))?;
    let out = Command::new(ffmpeg)
        .args(["-v", "info", "-i"])
        .arg(path)
        .args(["-af", "ebur128=peak=true", "-f", "null", "-"])
        .stdin(Stdio::null())
        .output()?;
    let log = String::from_utf8_lossy(&out.stderr);
    let mut integrated = -23.0;
    let mut range = 0.0;
    let mut peak = 0.0;
    for line in log.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("I:") {
            if let Some(v) = rest.split_whitespace().next().and_then(|s| s.parse::<f64>().ok()) {
                integrated = v;
            }
        } else if let Some(rest) = t.strip_prefix("LRA:") {
            if let Some(v) = rest.split_whitespace().next().and_then(|s| s.parse::<f64>().ok()) {
                range = v;
            }
        } else if let Some(rest) = t.strip_prefix("Peak:") {
            if let Some(v) = rest.split_whitespace().next().and_then(|s| s.parse::<f64>().ok()) {
                peak = v;
            }
        }
    }
    Ok(LoudnessReport {
        integrated_lufs: integrated,
        loudness_range: range,
        true_peak_db: peak,
    })
}

/// Lightweight local onset/beat detector based on PCM energy flux (no external AI required).
pub fn detect_beats(path: &Path, sensitivity: f64) -> AppResult<Vec<TimeUs>> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("ffmpeg not installed".into()))?;
    let mut child = Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-map", "0:a:0", "-ac", "1", "-ar", "8000", "-f", "f32le", "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut reader = BufReader::new(child.stdout.take().expect("stdout piped"));
    let window = 400usize; // 50 ms at 8 kHz
    let mut samples = Vec::new();
    let mut buf = [0u8; 4096];
    let max_samples = 8000 * 300; // cap 5 minutes
    while samples.len() < max_samples {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                for ch in buf[..n].chunks_exact(4) {
                    let s = f32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]);
                    if s.is_finite() {
                        samples.push(s);
                    }
                }
            }
            Err(_) => break,
        }
    }
    let _ = child.wait();
    if samples.len() < window * 4 {
        return Ok(Vec::new());
    }
    let energies: Vec<f64> = samples
        .chunks(window)
        .map(|c| {
            let sum: f64 = c.iter().map(|v| (*v as f64) * (*v as f64)).sum();
            (sum / c.len().max(1) as f64).sqrt()
        })
        .collect();
    let mean = energies.iter().sum::<f64>() / energies.len().max(1) as f64;
    let thresh = mean * (1.8 - sensitivity.clamp(0.0, 1.0) * 0.7).max(1.05);
    let mut beats = Vec::new();
    let mut last_beat_idx = 0usize;
    for i in 1..energies.len().saturating_sub(1) {
        if energies[i] > thresh
            && energies[i] > energies[i - 1]
            && energies[i] >= energies[i + 1]
            && (i - last_beat_idx >= 5 || beats.is_empty())
        {
            let t_us = (i as i64) * 50_000; // 50ms per window
            beats.push(t_us);
            last_beat_idx = i;
        }
    }
    Ok(beats)
}

pub fn probe_capture_devices() -> (Vec<String>, Vec<String>, bool) {
    #[cfg(target_os = "linux")]
    {
        let mut audio_inputs = Vec::new();
        if let Some(pactl) = resolve_executable("pactl") {
            if let Ok(out) = Command::new(pactl).args(["list", "short", "sources"]).output() {
                if out.status.success() {
                    for line in String::from_utf8_lossy(&out.stdout).lines() {
                        if let Some(name) = line.split('\t').nth(1) {
                            audio_inputs.push(name.to_string());
                        }
                    }
                }
            }
        }
        let mut video_devs = Vec::new();
        if let Ok(entries) = std::fs::read_dir("/dev") {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with("video") {
                    video_devs.push(format!("/dev/{name}"));
                }
            }
        }
        video_devs.sort();
        let screen_ok = resolve_executable("ffmpeg").is_some()
            && std::env::var("DISPLAY").map(|d| !d.is_empty()).unwrap_or(false);
        return (audio_inputs, video_devs, screen_ok);
    }
    #[cfg(not(target_os = "linux"))]
    {
        let screen_ok = resolve_executable("ffmpeg").is_some()
            && (cfg!(windows) || cfg!(target_os = "macos"));
        (Vec::new(), Vec::new(), screen_ok)
    }
}
