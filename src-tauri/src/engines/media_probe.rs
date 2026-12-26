use crate::error::{AppError, AppResult};
use crate::paths::resolve_executable;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::fs;
use std::io::{self, BufReader, Read};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaMetadata {
    pub path: String,
    pub duration_secs: f64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub aspect_ratio: Option<String>,
    pub fps: Option<f64>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub sample_rate: Option<u32>,
    pub audio_channels: Option<u32>,
    pub bitrate: Option<u64>,
    pub file_size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaveformData {
    pub path: String,
    pub duration_secs: f64,
    pub peaks: Vec<f32>,
}

pub fn probe_media(path: &Path) -> AppResult<MediaMetadata> {
    if !path.is_file() {
        return Err(AppError::NotFound(format!(
            "Media file not found: {}",
            path.display()
        )));
    }
    let file_size = fs::metadata(path)?.len();
    let ffprobe = resolve_executable("ffprobe")
        .ok_or_else(|| AppError::Unavailable("ffprobe is not installed".into()))?;

    let output = Command::new(ffprobe)
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .output()?;

    if !output.status.success() {
        return Err(AppError::Process(format!(
            "ffprobe failed on {}: {}",
            path.display(),
            String::from_utf8_lossy(&output.stderr)
        )));
    }

    let val: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let duration_secs = val
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    let bitrate = val
        .get("format")
        .and_then(|f| f.get("bit_rate"))
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<u64>().ok());

    let mut width = None;
    let mut height = None;
    let mut fps = None;
    let mut video_codec = None;
    let mut audio_codec = None;
    let mut sample_rate = None;
    let mut audio_channels = None;

    if let Some(streams) = val.get("streams").and_then(|s| s.as_array()) {
        for s in streams {
            let codec_type = s.get("codec_type").and_then(|v| v.as_str()).unwrap_or("");
            if codec_type == "video" && video_codec.is_none() {
                width = s.get("width").and_then(|v| v.as_u64()).map(|n| n as u32);
                height = s.get("height").and_then(|v| v.as_u64()).map(|n| n as u32);
                video_codec = s
                    .get("codec_name")
                    .and_then(|v| v.as_str())
                    .map(|x| x.to_string());
                if let Some(rate_str) = s
                    .get("avg_frame_rate")
                    .or_else(|| s.get("r_frame_rate"))
                    .and_then(|v| v.as_str())
                {
                    fps = parse_ratio(rate_str);
                }
            } else if codec_type == "audio" && audio_codec.is_none() {
                audio_codec = s
                    .get("codec_name")
                    .and_then(|v| v.as_str())
                    .map(|x| x.to_string());
                sample_rate = s
                    .get("sample_rate")
                    .and_then(|v| v.as_str())
                    .and_then(|x| x.parse::<u32>().ok());
                audio_channels = s.get("channels").and_then(|v| v.as_u64()).map(|n| n as u32);
            }
        }
    }

    let aspect_ratio = match (width, height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => Some(format_aspect_ratio(w, h)),
        _ => None,
    };

    Ok(MediaMetadata {
        path: path.to_string_lossy().into_owned(),
        duration_secs,
        width,
        height,
        aspect_ratio,
        fps,
        video_codec,
        audio_codec,
        sample_rate,
        audio_channels,
        bitrate,
        file_size,
    })
}

const WAVEFORM_SAMPLE_RATE: usize = 4000;
const WAVEFORM_CACHE_ENTRIES: usize = 48;

#[derive(PartialEq, Eq)]
struct WaveformKey {
    path: PathBuf,
    device: u64,
    inode: u64,
    size: u64,
    modified: (i64, i64),
    buckets: usize,
}

static WAVEFORMS: Mutex<VecDeque<(WaveformKey, WaveformData)>> = Mutex::new(VecDeque::new());

pub fn extract_waveform_peaks(path: &Path, bucket_count: usize) -> AppResult<WaveformData> {
    let meta = probe_media(path)?;
    extract_waveform_for_media(path, &meta, bucket_count)
}

pub(crate) fn extract_waveform_for_media(
    path: &Path,
    meta: &MediaMetadata,
    bucket_count: usize,
) -> AppResult<WaveformData> {
    let mut waveform = WaveformData {
        path: meta.path.clone(),
        duration_secs: meta.duration_secs,
        peaks: Vec::new(),
    };
    if meta.audio_codec.is_none() {
        return Ok(waveform);
    }

    let stat = fs::metadata(path)?;
    let key = WaveformKey {
        path: path.to_owned(),
        device: stat.dev(),
        inode: stat.ino(),
        size: stat.len(),
        modified: (stat.mtime(), stat.mtime_nsec()),
        buckets: bucket_count.clamp(32, 1600),
    };
    if let Ok(mut cache) = WAVEFORMS.lock() {
        if let Some(index) = cache.iter().position(|(entry, _)| *entry == key) {
            if let Some(hit) = cache.remove(index) {
                let result = hit.1.clone();
                cache.push_front(hit);
                return Ok(result);
            }
        }
    }

    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("ffmpeg is not installed".into()))?;
    let mut child = Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-map", "0:a:0", "-ac", "1", "-ar"])
        .arg(WAVEFORM_SAMPLE_RATE.to_string())
        .args(["-f", "f32le", "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let estimated_samples = (meta.duration_secs * WAVEFORM_SAMPLE_RATE as f64).round() as usize;
    let stdout = child.stdout.take().expect("ffmpeg stdout is piped");
    let peaks = pcm_peaks(BufReader::new(stdout), estimated_samples, key.buckets);
    if peaks.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    let peaks = peaks?;
    if status.success() {
        waveform.peaks = peaks;
        if let Ok(mut cache) = WAVEFORMS.lock() {
            cache.retain(|(entry, _)| *entry != key);
            cache.push_front((key, waveform.clone()));
            cache.truncate(WAVEFORM_CACHE_ENTRIES);
        }
    }
    Ok(waveform)
}

fn pcm_peaks(
    mut source: impl Read,
    estimated_samples: usize,
    buckets: usize,
) -> io::Result<Vec<f32>> {
    let target = if estimated_samples > 0 {
        buckets.min(estimated_samples)
    } else {
        // Pairwise compaction uses an even number of buckets.
        buckets - buckets % 2
    };
    let mut peaks = vec![0.0_f32; target];
    let mut sample = [0; 4];
    let mut index = 0_usize;
    // The probed duration supplies the horizontal time scale. With unknown
    // duration, expand the time scale by folding adjacent buckets as needed.
    let mut span = if estimated_samples == 0 {
        target
    } else {
        estimated_samples
    };
    loop {
        match source.read_exact(&mut sample) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => break,
            Err(error) => return Err(error),
        }
        if estimated_samples == 0 && index == span {
            for bucket in 0..target / 2 {
                peaks[bucket] = peaks[bucket * 2].max(peaks[bucket * 2 + 1]);
            }
            peaks[target / 2..].fill(0.0);
            span = span.saturating_mul(2);
        }
        let bucket = ((index as u128 * target as u128 / span as u128) as usize).min(target - 1);
        let absolute = f32::from_le_bytes(sample).abs();
        if absolute.is_finite() {
            peaks[bucket] = peaks[bucket].max(absolute.min(1.0));
        }
        index += 1;
    }
    if index == 0 {
        peaks.clear();
    } else if estimated_samples == 0 {
        peaks.truncate((index as u128 * target as u128).div_ceil(span as u128) as usize);
    }
    Ok(peaks)
}

pub fn ensure_video_thumbnail(video_path: &Path, previews_dir: &Path) -> AppResult<String> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("ffmpeg is not installed".into()))?;
    let mut hasher = Sha256::new();
    hasher.update(video_path.to_string_lossy().as_bytes());
    let key = hex::encode(hasher.finalize());
    let thumb_path = previews_dir.join(format!("thumb_{}.jpg", &key[..16]));
    let src_mtime = fs::metadata(video_path).and_then(|m| m.modified()).ok();
    let thumb_mtime = fs::metadata(&thumb_path).and_then(|m| m.modified()).ok();
    if thumb_path.is_file() && match (src_mtime, thumb_mtime) { (Some(s), Some(t)) => t >= s, _ => true } {
        return Ok(thumb_path.to_string_lossy().into_owned());
    }

    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-ss", "0.5", "-i"])
        .arg(video_path)
        .args(["-vframes", "1", "-vf", "scale=320:-1"])
        .arg(&thumb_path)
        .stdin(Stdio::null())
        .status()?;

    if !status.success() || !thumb_path.is_file() {
        // Fallback at t=0 for ultra-short videos
        let _ = Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-i"])
            .arg(video_path)
            .args(["-vframes", "1", "-vf", "scale=320:-1"])
            .arg(&thumb_path)
            .stdin(Stdio::null())
            .status();
    }

    prune_preview_files(previews_dir, "thumb_", ".jpg", 160, 48 * 1024 * 1024);
    Ok(thumb_path.to_string_lossy().into_owned())
}

pub(crate) fn prune_preview_files(
    dir: &Path,
    prefix: &str,
    suffix: &str,
    max_files: usize,
    max_bytes: u64,
) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut files: Vec<(PathBuf, std::time::SystemTime, u64)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.starts_with(prefix) || !name.ends_with(suffix) {
                return None;
            }
            let meta = e.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            Some((
                e.path(),
                meta.modified().unwrap_or(std::time::UNIX_EPOCH),
                meta.len(),
            ))
        })
        .collect();
    files.sort_by(|a, b| b.1.cmp(&a.1));
    let mut total = 0u64;
    for (idx, (path, _, len)) in files.into_iter().enumerate() {
        total = total.saturating_add(len);
        if idx >= max_files || total > max_bytes {
            let _ = fs::remove_file(path);
        }
    }
}

fn parse_ratio(s: &str) -> Option<f64> {
    if let Some((num, den)) = s.split_once('/') {
        let n = num.trim().parse::<f64>().ok()?;
        let d = den.trim().parse::<f64>().ok()?;
        if d > 0.0 {
            return Some((n / d * 1000.0).round() / 1000.0);
        }
        return None;
    }
    s.trim().parse::<f64>().ok()
}

fn format_aspect_ratio(w: u32, h: u32) -> String {
    let g = gcd(w, h);
    let rw = w / g;
    let rh = h / g;
    // Normalize common 16:9 / 9:16 / 1:1 / 4:3 / 4:5
    let ratio = w as f64 / h as f64;
    if (ratio - 16.0 / 9.0).abs() < 0.02 {
        "16:9".into()
    } else if (ratio - 9.0 / 16.0).abs() < 0.02 {
        "9:16".into()
    } else if (ratio - 1.0).abs() < 0.02 {
        "1:1".into()
    } else if (ratio - 4.0 / 3.0).abs() < 0.02 {
        "4:3".into()
    } else {
        format!("{rw}:{rh}")
    }
}

fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let t = b;
        b = a % b;
        a = t;
    }
    a.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waveform_preserves_a_peak_at_the_end_of_the_pcm_stream() {
        let mut bytes = vec![0; 101 * 4];
        bytes[400..404].copy_from_slice(&0.75_f32.to_le_bytes());
        let peaks = pcm_peaks(bytes.as_slice(), 101, 32).unwrap();
        assert_eq!(peaks.len(), 32);
        assert_eq!(peaks.last(), Some(&0.75));
    }

    #[test]
    fn probes_real_ffmpeg_generated_video_and_waveform() {
        if resolve_executable("ffmpeg").is_none() || resolve_executable("ffprobe").is_none() {
            return;
        }
        let tmp = std::env::temp_dir().join(format!("fb_probe_{}.mp4", uuid::Uuid::new_v4()));
        let status = Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=0x1e293b:s=640x360:d=1.5:r=30",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1.5",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
            ])
            .arg(&tmp)
            .status()
            .unwrap();
        assert!(status.success());

        let meta = probe_media(&tmp).unwrap();
        assert_eq!(meta.width, Some(640));
        assert_eq!(meta.height, Some(360));
        assert_eq!(meta.aspect_ratio.as_deref(), Some("16:9"));
        assert!((meta.duration_secs - 1.5).abs() < 0.2);

        let wf = extract_waveform_peaks(&tmp, 64).unwrap();
        assert!(!wf.peaks.is_empty());
        assert!(wf.peaks.iter().any(|&v| v > 0.05));

        let _ = fs::remove_file(&tmp);
    }
}
