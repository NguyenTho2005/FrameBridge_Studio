use crate::error::{AppError, AppResult};
use crate::paths::resolve_executable;
use crate::video_editor::security::NlePaths;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

fn proxy_key(src: &Path, suffix: &str) -> String {
    let mut h = Sha256::new();
    h.update(src.to_string_lossy().as_bytes());
    h.update(suffix.as_bytes());
    if let Ok(m) = fs::metadata(src) {
        h.update(m.len().to_le_bytes());
    }
    hex::encode(&h.finalize()[..10])
}

/// Generates a fast-seek low-resolution H.264 editing proxy (`keyint=15`) in the XDG cache dir.
pub fn generate_proxy(src: &Path, target_height: u32, paths: &NlePaths) -> AppResult<String> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("ffmpeg not installed".into()))?;
    fs::create_dir_all(&paths.proxies_dir)?;
    let h = target_height.clamp(360, 1080);
    let key = proxy_key(src, &format!("proxy_{h}"));
    let out = paths.proxies_dir.join(format!("proxy_{key}.mp4"));
    if out.is_file() {
        return Ok(out.to_string_lossy().into_owned());
    }
    let tmp = paths.proxies_dir.join(format!("proxy_{key}.tmp.mp4"));
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-i"])
        .arg(src)
        .args([
            "-vf",
            &format!("scale=-2:'min({h},ih)'"),
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-crf",
            "26",
            "-g",
            "15",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "96k",
            "-movflags",
            "+faststart",
        ])
        .arg(&tmp)
        .stdin(Stdio::null())
        .status()?;
    if !status.success() || !tmp.is_file() {
        let _ = fs::remove_file(&tmp);
        return Err(AppError::Process("Proxy generation failed".into()));
    }
    fs::rename(&tmp, &out)?;
    Ok(out.to_string_lossy().into_owned())
}

/// Generates a cached reversed copy of a video clip for smooth reverse playback and export.
pub fn generate_reverse_proxy(src: &Path, has_audio: bool, paths: &NlePaths) -> AppResult<String> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("ffmpeg not installed".into()))?;
    fs::create_dir_all(&paths.proxies_dir)?;
    let key = proxy_key(src, "rev");
    let out = paths.proxies_dir.join(format!("rev_{key}.mp4"));
    if out.is_file() {
        return Ok(out.to_string_lossy().into_owned());
    }
    let tmp = paths.proxies_dir.join(format!("rev_{key}.tmp.mp4"));
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-v", "error", "-y", "-i"]).arg(src).args(["-vf", "reverse"]);
    if has_audio {
        cmd.args(["-af", "areverse", "-c:a", "aac", "-b:a", "128k"]);
    } else {
        cmd.arg("-an");
    }
    cmd.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "23", "-pix_fmt", "yuv420p"])
        .arg(&tmp)
        .stdin(Stdio::null());
    let status = cmd.status()?;
    if !status.success() || !tmp.is_file() {
        let _ = fs::remove_file(&tmp);
        return Err(AppError::Process("Reverse clip render failed".into()));
    }
    fs::rename(&tmp, &out)?;
    Ok(out.to_string_lossy().into_owned())
}
