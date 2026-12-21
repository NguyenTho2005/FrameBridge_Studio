//! Real audio & narrated-video validation via FFprobe + FFmpeg volumedetect.
//! Ensures empty, corrupt, silent, or clipped narration is never reported as success.
use super::types::AudioQualityReport;
use crate::error::{AppError, AppResult};
use crate::paths::resolve_executable;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NarratedVideoReport {
    pub path: String,
    pub has_video: bool,
    pub has_audio: bool,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_secs: f64,
    pub audio_start_secs: f64,
    pub audio_duration_secs: f64,
    pub audio_quality: Option<AudioQualityReport>,
    pub ok: bool,
    pub issues: Vec<String>,
}

pub fn validate_audio_file(path: &Path) -> AudioQualityReport {
    let mut issues = Vec::new();
    let path_str = path.to_string_lossy().into_owned();
    let exists = path.is_file();
    let size_bytes = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if !exists {
        issues.push("Audio file does not exist.".into());
        return empty_report(path_str, false, 0, issues);
    }
    if size_bytes < 128 {
        issues.push(format!("Audio file is unexpectedly small ({size_bytes} bytes)."));
        return empty_report(path_str, true, size_bytes, issues);
    }

    let Some(ffprobe) = resolve_executable("ffprobe") else {
        issues.push("ffprobe not available for audio validation.".into());
        return empty_report(path_str, true, size_bytes, issues);
    };

    let probe = Command::new(ffprobe)
        .args([
            "-v", "error",
            "-select_streams", "a:0",
            "-show_entries", "stream=codec_name,sample_rate,channels,duration,start_time:format=duration",
            "-of", "json",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .output();

    let Ok(output) = probe else {
        issues.push("Failed to execute ffprobe.".into());
        return empty_report(path_str, true, size_bytes, issues);
    };
    if !output.status.success() {
        issues.push(format!(
            "ffprobe failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
        return empty_report(path_str, true, size_bytes, issues);
    }

    let Ok(json) = serde_json::from_slice::<serde_json::Value>(&output.stdout) else {
        issues.push("Invalid ffprobe JSON output.".into());
        return empty_report(path_str, true, size_bytes, issues);
    };
    let Some(stream) = json.get("streams").and_then(|s| s.as_array()).and_then(|a| a.first()) else {
        issues.push("No audio stream found in file.".into());
        return empty_report(path_str, true, size_bytes, issues);
    };

    let codec = stream.get("codec_name").and_then(|v| v.as_str()).map(String::from);
    let sample_rate = stream
        .get("sample_rate")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<u32>().ok());
    let channels = stream
        .get("channels")
        .and_then(|v| v.as_u64())
        .map(|v| v as u32);
    let duration_secs = stream
        .get("duration")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .or_else(|| {
            json.get("format")
                .and_then(|f| f.get("duration"))
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<f64>().ok())
        })
        .unwrap_or(0.0);
    let start_time_secs = stream
        .get("start_time")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);

    if duration_secs < 0.05 {
        issues.push(format!("Audio duration too short ({duration_secs:.3}s)."));
    }

    let (mean_volume_db, max_volume_db, decode_err) = measure_volume_db(path);
    if let Some(err) = decode_err {
        issues.push(err);
    }

    let is_silent = match (max_volume_db, mean_volume_db) {
        (Some(max_db), Some(mean_db)) => max_db <= -50.0 || mean_db <= -65.0,
        (Some(max_db), None) => max_db <= -50.0,
        _ => true,
    };
    let is_clipped = max_volume_db.is_some_and(|m| m >= -0.05);

    if is_silent {
        issues.push("Decoded audio appears silent (no audible speech detected).".into());
    }
    if is_clipped {
        issues.push("Audio peak reaches 0 dBFS (possible clipping).".into());
    }

    let valid_format = codec.is_some() && duration_secs >= 0.05;
    let ok = exists && valid_format && !is_silent;
    AudioQualityReport {
        path: path_str,
        exists,
        size_bytes,
        valid_format,
        codec,
        sample_rate,
        channels,
        duration_secs,
        mean_volume_db,
        max_volume_db,
        is_silent,
        is_clipped,
        start_time_secs,
        ok,
        issues,
    }
}

pub fn validate_narrated_video(path: &Path, intentional_silent: bool) -> AppResult<NarratedVideoReport> {
    let mut issues = Vec::new();
    let path_str = path.to_string_lossy().into_owned();
    if !path.is_file() {
        return Err(AppError::NotFound(format!("Video file not found: {path_str}")));
    }
    let ffprobe = resolve_executable("ffprobe")
        .ok_or_else(|| AppError::Unavailable("ffprobe is required to verify rendered video".into()))?;
    let out = Command::new(ffprobe)
        .args([
            "-v", "error",
            "-show_entries", "stream=codec_type,codec_name,width,height,duration,start_time:format=duration",
            "-of", "json",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .output()?;
    if !out.status.success() {
        return Err(AppError::Process("ffprobe failed to inspect rendered video".into()));
    }
    let json: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    let streams = json.get("streams").and_then(|s| s.as_array()).cloned().unwrap_or_default();
    let v_stream = streams.iter().find(|s| s.get("codec_type").and_then(|v| v.as_str()) == Some("video"));
    let a_stream = streams.iter().find(|s| s.get("codec_type").and_then(|v| v.as_str()) == Some("audio"));

    let has_video = v_stream.is_some();
    let has_audio = a_stream.is_some();
    let video_codec = v_stream.and_then(|s| s.get("codec_name")).and_then(|v| v.as_str()).map(String::from);
    let audio_codec = a_stream.and_then(|s| s.get("codec_name")).and_then(|v| v.as_str()).map(String::from);
    let width = v_stream.and_then(|s| s.get("width")).and_then(|v| v.as_u64()).map(|v| v as u32);
    let height = v_stream.and_then(|s| s.get("height")).and_then(|v| v.as_u64()).map(|v| v as u32);
    let duration_secs = json
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    let audio_start_secs = a_stream
        .and_then(|s| s.get("start_time"))
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    let audio_duration_secs = a_stream
        .and_then(|s| s.get("duration"))
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);

    if !has_video {
        issues.push("Rendered output has no video stream.".into());
    }
    let audio_quality = if has_audio {
        Some(validate_audio_file(path))
    } else {
        None
    };

    if !intentional_silent {
        if !has_audio {
            issues.push("Narrated export is missing an audio stream.".into());
        } else if let Some(ref aq) = audio_quality {
            if aq.is_silent {
                issues.push("Narrated export contains silent audio only.".into());
            }
            if aq.is_clipped {
                issues.push("Narrated export audio is clipping near 0 dBFS.".into());
            }
        }
    }

    let ok = has_video && (intentional_silent || (has_audio && audio_quality.as_ref().is_some_and(|a| !a.is_silent)));
    Ok(NarratedVideoReport {
        path: path_str,
        has_video,
        has_audio,
        video_codec,
        audio_codec,
        width,
        height,
        duration_secs,
        audio_start_secs,
        audio_duration_secs,
        audio_quality,
        ok,
        issues,
    })
}

fn measure_volume_db(path: &Path) -> (Option<f64>, Option<f64>, Option<String>) {
    let Some(ffmpeg) = resolve_executable("ffmpeg") else {
        return (None, None, Some("ffmpeg not available for audio signal check.".into()));
    };
    let out = Command::new(ffmpeg)
        .args(["-v", "info", "-i"])
        .arg(path)
        .args(["-vn", "-af", "volumedetect", "-f", "null", "-"])
        .stdin(Stdio::null())
        .output();
    let Ok(output) = out else {
        return (None, None, Some("Failed to execute ffmpeg volumedetect.".into()));
    };
    let stderr = String::from_utf8_lossy(&output.stderr);
    let mut mean = None;
    let mut max = None;
    for line in stderr.lines() {
        if let Some(rest) = line.split("mean_volume:").nth(1) {
            mean = parse_db(rest);
        }
        if let Some(rest) = line.split("max_volume:").nth(1) {
            max = parse_db(rest);
        }
    }
    if !output.status.success() && mean.is_none() && max.is_none() {
        return (None, None, Some("ffmpeg failed to decode audio stream.".into()));
    }
    (mean, max, None)
}

fn parse_db(s: &str) -> Option<f64> {
    let tok = s.split_whitespace().next()?;
    if tok == "-inf" {
        return Some(-120.0);
    }
    tok.parse::<f64>().ok()
}

fn empty_report(path: String, exists: bool, size_bytes: u64, issues: Vec<String>) -> AudioQualityReport {
    AudioQualityReport {
        path,
        exists,
        size_bytes,
        valid_format: false,
        codec: None,
        sample_rate: None,
        channels: None,
        duration_secs: 0.0,
        mean_volume_db: None,
        max_volume_db: None,
        is_silent: true,
        is_clipped: false,
        start_time_secs: 0.0,
        ok: false,
        issues,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_audible_vs_silent_wav_and_missing_file() {
        let missing = Path::new("/tmp/does_not_exist_fb_tts_12345.wav");
        let rep = validate_audio_file(missing);
        assert!(!rep.ok && !rep.exists);

        if resolve_executable("ffmpeg").is_none() || resolve_executable("ffprobe").is_none() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("fb_aval_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let silent = dir.join("silent.wav");
        let audible = dir.join("audible.wav");
        let video = dir.join("video_audible.mp4");

        Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "anullsrc=r=24000:cl=mono", "-t", "1.0"])
            .arg(&silent).status().unwrap();
        Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=24000:duration=1.0", "-af", "volume=-6dB"])
            .arg(&audible).status().unwrap();
        Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=black:s=160x90:d=1.0", "-i"])
            .arg(&audible)
            .args(["-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-shortest"])
            .arg(&video).status().unwrap();

        let s_rep = validate_audio_file(&silent);
        assert!(s_rep.valid_format && s_rep.is_silent && !s_rep.ok);

        let a_rep = validate_audio_file(&audible);
        assert!(a_rep.ok && !a_rep.is_silent && a_rep.duration_secs > 0.9);

        let v_rep = validate_narrated_video(&video, false).unwrap();
        assert!(v_rep.ok && v_rep.has_video && v_rep.has_audio);

        let _ = fs::remove_dir_all(&dir);
    }
}
