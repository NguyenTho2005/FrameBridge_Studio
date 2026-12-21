pub mod transport;

use crate::error::{AppError, AppResult};
use crate::paths::resolve_executable;
use crate::video_editor::security::NlePaths;
use crate::video_editor::types::{NleMediaAsset, TimeUs, US_PER_SEC};
use chrono::Utc;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn classify_media_kind(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "mp4" | "mov" | "webm" | "mkv" | "m4v" | "avi" => "video",
        "mp3" | "wav" | "aac" | "m4a" | "ogg" | "opus" | "flac" => "audio",
        "gif" => "gif",
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "svg" => "image",
        "srt" | "vtt" | "ass" | "ssa" => "subtitle",
        _ => "other",
    }
}

pub fn collect_media_paths_recursive(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_file() {
        if classify_media_kind(path) != "other" {
            out.push(path.to_path_buf());
        }
        return;
    }
    let Ok(entries) = fs::read_dir(path) else { return };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_media_paths_recursive(&p, out);
        } else if classify_media_kind(&p) != "other" {
            out.push(p);
        }
    }
}

pub fn probe_and_build_asset(
    project_id: &str,
    src_path: &Path,
    copy_managed: bool,
    folder: &str,
    nle_paths: &NlePaths,
) -> AppResult<NleMediaAsset> {
    if !src_path.is_file() {
        return Err(AppError::NotFound(format!("File not found: {}", src_path.display())));
    }
    let kind = classify_media_kind(src_path).to_string();
    let final_path = if copy_managed {
        let proj_media = nle_paths.project_dir(project_id)?.join("media");
        fs::create_dir_all(&proj_media)?;
        let fname = src_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("asset");
        let mut dst = proj_media.join(fname);
        if dst.exists() {
            let stem = src_path.file_stem().and_then(|s| s.to_str()).unwrap_or("asset");
            let ext = src_path.extension().and_then(|e| e.to_str()).unwrap_or("");
            let tag = &uuid::Uuid::new_v4().to_string()[..6];
            dst = proj_media.join(if ext.is_empty() {
                format!("{stem}_{tag}")
            } else {
                format!("{stem}_{tag}.{ext}")
            });
        }
        fs::copy(src_path, &dst)?;
        dst
    } else {
        fs::canonicalize(src_path)?
    };

    let file_size = fs::metadata(&final_path)?.len();
    let mut duration_us: TimeUs = if kind == "image" { 5 * US_PER_SEC } else { 0 };
    let mut width = None;
    let mut height = None;
    let mut fps_num = None;
    let mut fps_den = None;
    let mut video_codec = None;
    let mut audio_codec = None;
    let mut sample_rate = None;
    let mut channels = None;

    if matches!(kind.as_str(), "video" | "audio" | "gif" | "image") {
        if let Some(ffprobe) = resolve_executable("ffprobe") {
            if let Ok(out) = Command::new(ffprobe)
                .args(["-v", "quiet", "-print_format", "json", "-show_format", "-show_streams"])
                .arg(&final_path)
                .stdin(Stdio::null())
                .output()
            {
                if out.status.success() {
                    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                        if let Some(d_str) = v.get("format").and_then(|f| f.get("duration")).and_then(|x| x.as_str()) {
                            if let Ok(secs) = d_str.parse::<f64>() {
                                if secs > 0.0 {
                                    duration_us = (secs * US_PER_SEC as f64).round() as TimeUs;
                                }
                            }
                        }
                        if let Some(streams) = v.get("streams").and_then(|s| s.as_array()) {
                            for s in streams {
                                let ct = s.get("codec_type").and_then(|x| x.as_str()).unwrap_or("");
                                if ct == "video" && video_codec.is_none() {
                                    width = s.get("width").and_then(|x| x.as_u64()).map(|n| n as u32);
                                    height = s.get("height").and_then(|x| x.as_u64()).map(|n| n as u32);
                                    video_codec = s.get("codec_name").and_then(|x| x.as_str()).map(String::from);
                                    if let Some(r_str) = s.get("avg_frame_rate").or_else(|| s.get("r_frame_rate")).and_then(|x| x.as_str()) {
                                        if let Some((n, d)) = r_str.split_once('/') {
                                            if let (Ok(nv), Ok(dv)) = (n.parse::<u32>(), d.parse::<u32>()) {
                                                if nv > 0 && dv > 0 {
                                                    fps_num = Some(nv);
                                                    fps_den = Some(dv);
                                                }
                                            }
                                        }
                                    }
                                } else if ct == "audio" && audio_codec.is_none() {
                                    audio_codec = s.get("codec_name").and_then(|x| x.as_str()).map(String::from);
                                    sample_rate = s.get("sample_rate").and_then(|x| x.as_str()).and_then(|x| x.parse::<u32>().ok());
                                    channels = s.get("channels").and_then(|x| x.as_u64()).map(|n| n as u32);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let thumbnail_path = if matches!(kind.as_str(), "video" | "gif") {
        generate_thumbnail(&final_path, &nle_paths.thumbnails_dir, (duration_us / 4).min(500_000)).ok()
    } else if kind == "image" {
        Some(final_path.to_string_lossy().into_owned())
    } else {
        None
    };

    let waveform_path = if audio_codec.is_some() {
        generate_waveform_cache(&final_path, &nle_paths.waveforms_dir, 240).ok()
    } else {
        None
    };

    Ok(NleMediaAsset {
        id: uuid::Uuid::new_v4().to_string(),
        project_id: project_id.into(),
        name: final_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("asset")
            .to_string(),
        source_path: final_path.to_string_lossy().into_owned(),
        managed_copy: copy_managed,
        kind,
        duration_us,
        width,
        height,
        fps_num,
        fps_den,
        video_codec,
        audio_codec,
        sample_rate,
        channels,
        file_size,
        proxy_path: None,
        thumbnail_path,
        waveform_path,
        folder: folder.into(),
        tags: Vec::new(),
        missing: false,
        created_at: Utc::now().to_rfc3339(),
    })
}

fn cache_key(path: &Path, extra: &str) -> String {
    let mut h = Sha256::new();
    h.update(path.to_string_lossy().as_bytes());
    h.update(extra.as_bytes());
    if let Ok(m) = fs::metadata(path) {
        h.update(m.len().to_le_bytes());
    }
    hex::encode(&h.finalize()[..8])
}

pub fn generate_thumbnail(src: &Path, thumbs_dir: &Path, at_us: TimeUs) -> AppResult<String> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("ffmpeg not installed".into()))?;
    fs::create_dir_all(thumbs_dir)?;
    let key = cache_key(src, &format!("thumb_{at_us}"));
    let out = thumbs_dir.join(format!("{key}.jpg"));
    if out.is_file() {
        return Ok(out.to_string_lossy().into_owned());
    }
    let ss = format!("{:.3}", at_us.max(0) as f64 / US_PER_SEC as f64);
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-ss", &ss, "-i"])
        .arg(src)
        .args(["-frames:v", "1", "-vf", "scale=320:-2", "-q:v", "5"])
        .arg(&out)
        .stdin(Stdio::null())
        .status()?;
    if !status.success() || !out.is_file() {
        let _ = Command::new(&ffmpeg)
            .args(["-v", "error", "-y", "-i"])
            .arg(src)
            .args(["-frames:v", "1", "-vf", "scale=320:-2", "-q:v", "5"])
            .arg(&out)
            .stdin(Stdio::null())
            .status();
    }
    if out.is_file() {
        Ok(out.to_string_lossy().into_owned())
    } else {
        Err(AppError::Process("Failed to extract thumbnail".into()))
    }
}

pub fn generate_waveform_cache(src: &Path, wf_dir: &Path, buckets: usize) -> AppResult<String> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("ffmpeg not installed".into()))?;
    fs::create_dir_all(wf_dir)?;
    let key = cache_key(src, &format!("wf_{buckets}"));
    let out = wf_dir.join(format!("{key}.json"));
    if out.is_file() {
        return Ok(out.to_string_lossy().into_owned());
    }
    let mut child = Command::new(&ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(src)
        .args(["-map", "0:a:0", "-ac", "1", "-ar", "4000", "-f", "f32le", "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut reader = BufReader::new(child.stdout.take().expect("piped stdout"));
    let mut samples = Vec::new();
    let mut buf = [0u8; 4096];
    let max_samples = 4000 * 600; // cap ~10 minutes of 4kHz peaks (~2.4 MB) to stay bounded
    while samples.len() < max_samples {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                for chunk in buf[..n].chunks_exact(4) {
                    let v = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]).abs();
                    if v.is_finite() {
                        samples.push(v.min(1.0));
                    }
                }
            }
            Err(_) => break,
        }
    }
    let _ = child.wait();
    let target = buckets.clamp(32, 1024);
    let peaks: Vec<f32> = if samples.is_empty() {
        vec![]
    } else {
        (0..target)
            .map(|i| {
                let a = i * samples.len() / target;
                let b = ((i + 1) * samples.len() / target).max(a + 1).min(samples.len());
                samples[a..b].iter().copied().fold(0.0_f32, f32::max)
            })
            .collect()
    };
    fs::write(&out, serde_json::to_vec(&peaks)?)?;
    Ok(out.to_string_lossy().into_owned())
}

pub fn read_waveform_peaks(waveform_path: &Path) -> Vec<f32> {
    fs::read_to_string(waveform_path)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<f32>>(&s).ok())
        .unwrap_or_default()
}

pub fn extract_audio_to_file(src: &Path, dst: &Path) -> AppResult<String> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("ffmpeg not installed".into()))?;
    let ext = dst.extension().and_then(|e| e.to_str()).unwrap_or("wav").to_ascii_lowercase();
    let codec_args: &[&str] = match ext.as_str() {
        "mp3" => &["-c:a", "libmp3lame", "-q:a", "2"],
        "aac" | "m4a" => &["-c:a", "aac", "-b:a", "192k"],
        "flac" => &["-c:a", "flac"],
        "opus" => &["-c:a", "libopus", "-b:a", "128k"],
        _ => &["-c:a", "pcm_s16le"],
    };
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-i"])
        .arg(src)
        .arg("-vn")
        .args(codec_args)
        .arg(dst)
        .stdin(Stdio::null())
        .status()?;
    if !status.success() {
        return Err(AppError::Process("Audio extraction failed".into()));
    }
    Ok(dst.to_string_lossy().into_owned())
}

pub fn extract_frame_to_file(src: &Path, time_us: TimeUs, dst: &Path) -> AppResult<String> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("ffmpeg not installed".into()))?;
    let ss = format!("{:.3}", time_us.max(0) as f64 / US_PER_SEC as f64);
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-ss", &ss, "-i"])
        .arg(src)
        .args(["-frames:v", "1"])
        .arg(dst)
        .stdin(Stdio::null())
        .status()?;
    if !status.success() {
        return Err(AppError::Process("Frame extraction failed".into()));
    }
    Ok(dst.to_string_lossy().into_owned())
}

pub fn transcode_media(src: &Path, dst: &Path, max_height: Option<u32>) -> AppResult<String> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("ffmpeg not installed".into()))?;
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-v", "error", "-y", "-i"]).arg(src);
    if let Some(h) = max_height {
        cmd.args(["-vf", &format!("scale=-2:'min({h},ih)'")]);
    }
    cmd.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"])
        .arg(dst)
        .stdin(Stdio::null());
    let status = cmd.status()?;
    if !status.success() {
        return Err(AppError::Process("Transcoding failed".into()));
    }
    Ok(dst.to_string_lossy().into_owned())
}
