use crate::db::Database;
use crate::engines::find_latest_rendered_video;
use crate::engines::hyperframes::find_html_entry;
use crate::engines::media_probe::{extract_waveform_for_media, probe_media};
use crate::engines::raea::{composition_number, composition_tag};
use crate::error::{AppError, AppResult};
use crate::paths::validate_existing_dir;
use crate::snapshots::create_project_snapshot;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineClip {
    pub id: String,
    pub track_id: String,
    pub label: String,
    pub start_secs: f64,
    pub duration_secs: f64,
    pub kind: String, // "video" | "scene" | "text" | "audio"
    pub source_file: Option<String>,
    pub source_line: Option<usize>,
    pub editable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineTrack {
    pub id: String,
    pub label: String,
    pub kind: String, // "video" | "scene" | "text" | "audio"
    pub clips: Vec<TimelineClip>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneMarker {
    pub id: String,
    pub label: String,
    pub time_secs: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineData {
    pub source_kind: String, // "composition" | "media_only"
    pub editable: bool,
    pub edit_note: Option<String>,
    pub duration_secs: f64,
    pub fps: f64,
    pub width: u32,
    pub height: u32,
    pub tracks: Vec<TimelineTrack>,
    pub markers: Vec<SceneMarker>,
    pub audio_peaks: Vec<f32>,
    pub active_video_path: Option<String>,
}

pub fn build_project_timeline(project_dir: &Path, engine_id: &str) -> AppResult<TimelineData> {
    let canon = validate_existing_dir(project_dir)?;
    let latest_video = find_latest_rendered_video(&canon);
    let mut audio_peaks = Vec::new();
    let mut media_duration = 0.0f64;
    let mut width = 1920u32;
    let mut height = 1080u32;
    let mut fps = 30.0f64;
    let mut has_audio_stream = false;

    if let Some(ref vid) = latest_video {
        if let Ok(meta) = probe_media(vid) {
            media_duration = meta.duration_secs;
            width = meta.width.unwrap_or(width);
            height = meta.height.unwrap_or(height);
            fps = meta.fps.unwrap_or(fps);
            has_audio_stream = meta.audio_codec.is_some();
            if has_audio_stream {
                if let Ok(wf) = extract_waveform_for_media(vid, &meta, 500) {
                    audio_peaks = wf.peaks;
                }
            }
        }
    }

    if engine_id == "hyperframes" {
        if let Some(html_path) = find_html_entry(&canon) {
            if let Ok(raw) = fs::read_to_string(&html_path) {
                let mut tl = parse_hyperframes_timeline(
                    &html_path,
                    &raw,
                    latest_video.as_deref(),
                    media_duration,
                    width,
                    height,
                    fps,
                    has_audio_stream,
                    &audio_peaks,
                );
                if !tl.tracks.is_empty() {
                    return Ok(tl);
                }
                tl.tracks = build_media_only_tracks(
                    latest_video.as_deref(),
                    media_duration,
                    has_audio_stream,
                );
                return Ok(tl);
            }
        }
    } else if engine_id == "raea" {
        let manifest_path = canon.join("out/render.json");
        if let Some(tl) = parse_raea_timeline(
            &canon,
            &manifest_path,
            latest_video.as_deref(),
            media_duration,
            width,
            height,
            fps,
            has_audio_stream,
            &audio_peaks,
        ) {
            return Ok(tl);
        }
    }

    // Honest media-only fallback
    let tracks = build_media_only_tracks(latest_video.as_deref(), media_duration, has_audio_stream);
    Ok(TimelineData {
        source_kind: "media_only".into(),
        editable: false,
        edit_note: Some(
            "Timeline built directly from rendered media metadata (no editable composition layers detected)."
                .into(),
        ),
        duration_secs: media_duration,
        fps,
        width,
        height,
        tracks,
        markers: vec![],
        audio_peaks,
        active_video_path: latest_video.map(|p| p.to_string_lossy().into_owned()),
    })
}

#[allow(clippy::too_many_arguments)]
fn parse_hyperframes_timeline(
    html_path: &Path,
    html: &str,
    latest_video: Option<&Path>,
    media_duration: f64,
    mut width: u32,
    mut height: u32,
    mut fps: f64,
    has_audio_stream: bool,
    audio_peaks: &[f32],
) -> TimelineData {
    if let Some(w) = attr_num(html, "data-width") {
        width = w as u32;
    }
    if let Some(h) = attr_num(html, "data-height") {
        height = h as u32;
    }
    if let Some(f) = attr_num(html, "data-fps") {
        fps = f.max(1.0);
    }
    let comp_dur = attr_num(html, "data-duration").unwrap_or(0.0);

    let mut tracks_map: BTreeMap<String, Vec<TimelineClip>> = BTreeMap::new();
    let mut markers = Vec::new();
    let mut max_end = comp_dur.max(media_duration);

    static HTML_TAGS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?is)<!--.*?-->|<(?:script|style)\b[^>]*>.*?</(?:script|style)\s*>|<(?P<tag>[a-z][\w:-]*)\b(?:[^"'<>]|"[^"]*"|'[^']*')*>"#).unwrap()
    });
    let mut line_number = 1;
    let mut previous_tag_start = 0;
    let mut found_root = false;
    for captures in HTML_TAGS.captures_iter(html) {
        let Some(tag_name) = captures.name("tag") else {
            continue;
        };
        let matched = captures.get(0).unwrap();
        line_number += html.as_bytes()[previous_tag_start..matched.start()]
            .iter()
            .filter(|&&byte| byte == b'\n')
            .count();
        previous_tag_start = matched.start();
        let tag = matched.as_str();
        let composition_id = attr_str(tag, "data-composition-id");
        let track_index = attr_str(tag, "data-track-index");
        let track_label = attr_str(tag, "data-track");
        let nested_composition = attr_str(tag, "data-composition-src");
        if !found_root && composition_id.is_some() && nested_composition.is_none() {
            found_root = true;
            if track_index.is_none() && track_label.is_none() {
                continue;
            }
        }
        let (Some(start), Some(dur)) =
            (attr_num(tag, "data-start"), attr_num(tag, "data-duration"))
        else {
            continue;
        };
        let declared_kind = attr_str(tag, "data-track-kind")
            .unwrap_or_default()
            .to_lowercase();
        let name_hint = track_label.as_deref().unwrap_or_default().to_lowercase();
        let kind = if tag_name.as_str().eq_ignore_ascii_case("audio")
            || declared_kind == "audio"
            || name_hint.contains("audio")
        {
            "audio"
        } else if tag_name.as_str().eq_ignore_ascii_case("video") || declared_kind == "video" {
            "video"
        } else if declared_kind == "text"
            || ["type", "text", "title"]
                .iter()
                .any(|word| name_hint.contains(word))
        {
            "text"
        } else {
            "scene"
        };
        let track_name = track_label.unwrap_or_else(|| match (kind, track_index.as_deref()) {
            ("audio", Some(index)) => format!("Audio {index}"),
            ("video", Some(index)) => format!("Video {index}"),
            ("text", Some(index)) => format!("Text {index}"),
            (_, Some(index)) => format!("Track {index}"),
            _ => "Scenes".into(),
        });
        let label = attr_str(tag, "data-label")
            .or(composition_id)
            .or_else(|| attr_str(tag, "id"))
            .unwrap_or_else(|| format!("Clip L{line_number}"));

        max_end = max_end.max(start + dur);
        let track_id = format!("hf-{}", track_name.to_lowercase().replace(' ', "-"));
        let clip = TimelineClip {
            id: format!("hf-clip-{}", matched.start()),
            track_id: track_id.clone(),
            label: label.clone(),
            start_secs: start,
            duration_secs: dur,
            kind: kind.to_string(),
            source_file: Some(html_path.to_string_lossy().into_owned()),
            source_line: Some(line_number),
            editable: !tag.contains('\n'),
        };
        if kind == "scene" {
            markers.push(SceneMarker {
                id: format!("mk-{}", matched.start()),
                label,
                time_secs: start,
            });
        }
        tracks_map.entry(track_name).or_default().push(clip);
    }

    let mut tracks = Vec::new();
    if let Some(vid) = latest_video {
        tracks.push(TimelineTrack {
            id: "rendered-video".into(),
            label: "Rendered Output".into(),
            kind: "video".into(),
            clips: vec![TimelineClip {
                id: "rendered-main".into(),
                track_id: "rendered-video".into(),
                label: vid
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("output.mp4")
                    .to_string(),
                start_secs: 0.0,
                duration_secs: media_duration,
                kind: "video".into(),
                source_file: Some(vid.to_string_lossy().into_owned()),
                source_line: None,
                editable: false,
            }],
        });
    }

    for (name, clips) in tracks_map {
        let kind = clips
            .first()
            .map(|c| c.kind.clone())
            .unwrap_or_else(|| "scene".into());
        let id = clips
            .first()
            .map(|c| c.track_id.clone())
            .unwrap_or_else(|| name.to_lowercase());
        tracks.push(TimelineTrack {
            id,
            label: name,
            kind,
            clips,
        });
    }

    if has_audio_stream {
        tracks.push(TimelineTrack {
            id: "audio-master".into(),
            label: "Audio Waveform".into(),
            kind: "audio".into(),
            clips: vec![TimelineClip {
                id: "audio-main".into(),
                track_id: "audio-master".into(),
                label: "Master Audio".into(),
                start_secs: 0.0,
                duration_secs: media_duration,
                kind: "audio".into(),
                source_file: latest_video.map(|p| p.to_string_lossy().into_owned()),
                source_line: None,
                editable: false,
            }],
        });
    }

    let editable = tracks
        .iter()
        .flat_map(|track| &track.clips)
        .any(|clip| clip.editable);
    TimelineData {
        source_kind: "composition".into(),
        editable,
        edit_note: editable.then(||
            "Timing edits update validated `data-start` / `data-duration` attributes in index.html after saving a snapshot."
                .into(),
        ),
        duration_secs: max_end.max(0.1),
        fps,
        width,
        height,
        tracks,
        markers,
        audio_peaks: audio_peaks.to_vec(),
        active_video_path: latest_video.map(|p| p.to_string_lossy().into_owned()),
    }
}

#[allow(clippy::too_many_arguments)]
fn parse_raea_timeline(
    project_dir: &Path,
    manifest_path: &Path,
    latest_video: Option<&Path>,
    media_duration: f64,
    mut width: u32,
    mut height: u32,
    mut fps: f64,
    has_audio_stream: bool,
    audio_peaks: &[f32],
) -> Option<TimelineData> {
    let tsx_path = [
        "compositions/main.tsx",
        "compositions/index.tsx",
        "src/index.tsx",
        "main.tsx",
    ]
    .iter()
    .map(|rel| project_dir.join(rel))
    .find(|p| p.is_file())?;

    let raw = fs::read_to_string(&tsx_path).ok()?;
    let composition = composition_tag(&raw).unwrap_or_default();
    if let Some(f) = composition_number(&raw, composition, "fps") {
        fps = f.max(1.0);
    }
    if let Some(w) = composition_number(&raw, composition, "width") {
        width = w as u32;
    }
    if let Some(h) = composition_number(&raw, composition, "height") {
        height = h as u32;
    }
    let manifest = latest_video
        .and_then(|_| fs::read_to_string(manifest_path).ok())
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok());
    if let Some(manifest) = &manifest {
        width = manifest["width"]
            .as_u64()
            .and_then(|value| value.try_into().ok())
            .unwrap_or(width);
        height = manifest["height"]
            .as_u64()
            .and_then(|value| value.try_into().ok())
            .unwrap_or(height);
        fps = manifest["fps"]
            .as_f64()
            .filter(|value| *value > 0.0)
            .unwrap_or(fps);
    }
    let comp_frames = manifest
        .as_ref()
        .and_then(|value| value["length"].as_f64())
        .or_else(|| composition_number(&raw, composition, "durationInFrames"))
        .unwrap_or_else(|| media_duration * fps);
    let mut max_dur = (comp_frames / fps).max(media_duration);

    let seq_re = Regex::new(r#"<Sequence\b[^>]*>"#).ok()?;
    let mut seq_clips = Vec::new();
    let mut markers = Vec::new();

    for (idx, m) in seq_re.find_iter(&raw).enumerate() {
        let tag = m.as_str();
        let from_f = match composition_number(&raw, tag, "from") {
            Some(value) => value,
            None if !tag.contains("from=") && !tag.contains("from =") => 0.0,
            None => continue,
        };
        let dur_f = match composition_number(&raw, tag, "durationInFrames") {
            Some(value) => value,
            None if !tag.contains("durationInFrames") && comp_frames > from_f => {
                comp_frames - from_f
            }
            None => continue,
        };
        let start_secs = from_f / fps;
        let duration_secs = dur_f / fps;
        max_dur = max_dur.max(start_secs + duration_secs);

        let label = attr_str(tag, "name")
            .or_else(|| attr_str(tag, "id"))
            .unwrap_or_else(|| format!("Sequence {}", idx + 1));

        let byte_offset = m.start();
        let line_num = raw[..byte_offset].lines().count() + 1;

        markers.push(SceneMarker {
            id: format!("raea-mk-{}", idx + 1),
            label: label.clone(),
            time_secs: start_secs,
        });
        seq_clips.push(TimelineClip {
            id: format!("raea-seq-{}", idx + 1),
            track_id: "raea-sequences".into(),
            label,
            start_secs,
            duration_secs,
            kind: "scene".into(),
            source_file: Some(tsx_path.to_string_lossy().into_owned()),
            source_line: Some(line_num),
            editable: true,
        });
    }

    let mut tracks = Vec::new();
    if let Some(vid) = latest_video {
        tracks.push(TimelineTrack {
            id: "rendered-video".into(),
            label: "Rendered Output".into(),
            kind: "video".into(),
            clips: vec![TimelineClip {
                id: "rendered-main".into(),
                track_id: "rendered-video".into(),
                label: vid
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("output.mp4")
                    .to_string(),
                start_secs: 0.0,
                duration_secs: media_duration,
                kind: "video".into(),
                source_file: Some(vid.to_string_lossy().into_owned()),
                source_line: None,
                editable: false,
            }],
        });
    }

    if !seq_clips.is_empty() {
        tracks.push(TimelineTrack {
            id: "raea-sequences".into(),
            label: "Sequences".into(),
            kind: "scene".into(),
            clips: seq_clips,
        });
    }

    if has_audio_stream {
        tracks.push(TimelineTrack {
            id: "audio-master".into(),
            label: "Audio Waveform".into(),
            kind: "audio".into(),
            clips: vec![TimelineClip {
                id: "audio-main".into(),
                track_id: "audio-master".into(),
                label: "Master Audio".into(),
                start_secs: 0.0,
                duration_secs: media_duration,
                kind: "audio".into(),
                source_file: latest_video.map(|p| p.to_string_lossy().into_owned()),
                source_line: None,
                editable: false,
            }],
        });
    }

    if tracks.is_empty() {
        return None;
    }

    Some(TimelineData {
        source_kind: "composition".into(),
        editable: true,
        edit_note: Some(
            "RAEA `<Sequence>` timing edits update frame offsets in the `.tsx` source after saving a snapshot."
                .into(),
        ),
        duration_secs: max_dur.max(0.1),
        fps,
        width,
        height,
        tracks,
        markers,
        audio_peaks: audio_peaks.to_vec(),
        active_video_path: latest_video.map(|p| p.to_string_lossy().into_owned()),
    })
}

fn build_media_only_tracks(
    latest_video: Option<&Path>,
    media_duration: f64,
    has_audio_stream: bool,
) -> Vec<TimelineTrack> {
    let Some(vid) = latest_video else {
        return vec![];
    };
    let mut tracks = vec![TimelineTrack {
        id: "video-main".into(),
        label: "Video".into(),
        kind: "video".into(),
        clips: vec![TimelineClip {
            id: "video-clip-1".into(),
            track_id: "video-main".into(),
            label: vid
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("video.mp4")
                .to_string(),
            start_secs: 0.0,
            duration_secs: media_duration.max(0.1),
            kind: "video".into(),
            source_file: Some(vid.to_string_lossy().into_owned()),
            source_line: None,
            editable: false,
        }],
    }];
    if has_audio_stream {
        tracks.push(TimelineTrack {
            id: "audio-main".into(),
            label: "Audio".into(),
            kind: "audio".into(),
            clips: vec![TimelineClip {
                id: "audio-clip-1".into(),
                track_id: "audio-main".into(),
                label: "Audio Track".into(),
                start_secs: 0.0,
                duration_secs: media_duration.max(0.1),
                kind: "audio".into(),
                source_file: Some(vid.to_string_lossy().into_owned()),
                source_line: None,
                editable: false,
            }],
        });
    }
    tracks
}

/// Applies a validated timing update to a composition source file after creating a snapshot.
pub fn update_clip_timing_in_source(
    db: &Database,
    snapshots_dir: &Path,
    project_id: &str,
    project_root: &Path,
    source_file: &Path,
    source_line: usize,
    new_start_secs: f64,
    new_duration_secs: f64,
    fps: f64,
) -> AppResult<()> {
    if new_start_secs < 0.0 || new_duration_secs <= 0.05 {
        return Err(AppError::Validation(
            "Clip start must be >= 0 and duration > 0.05s".into(),
        ));
    }
    let canon_src = crate::paths::ensure_within_root(project_root, source_file)?;
    create_project_snapshot(
        db,
        snapshots_dir,
        project_id,
        project_root,
        "pre-timeline-edit",
    )?;

    let raw = fs::read_to_string(&canon_src)?;
    let mut lines: Vec<String> = raw.lines().map(|l| l.to_string()).collect();
    if source_line == 0 || source_line > lines.len() {
        return Err(AppError::Validation("Source line out of range".into()));
    }

    let idx = source_line - 1;
    let ext = canon_src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if ext == "html" || ext == "htm" {
        let mut line = lines[idx].clone();
        let start_re = Regex::new(r#"data-start\s*=\s*["'][^"']+["']"#).unwrap();
        let dur_re = Regex::new(r#"data-duration\s*=\s*["'][^"']+["']"#).unwrap();
        if !start_re.is_match(&line) || !dur_re.is_match(&line) {
            return Err(AppError::Validation(
                "Target HTML line does not contain data-start and data-duration attributes".into(),
            ));
        }
        line = start_re
            .replace(&line, format!("data-start=\"{new_start_secs:.2}\""))
            .into_owned();
        line = dur_re
            .replace(&line, format!("data-duration=\"{new_duration_secs:.2}\""))
            .into_owned();
        lines[idx] = line;
    } else if ext == "tsx" || ext == "jsx" {
        let mut line = lines[idx].clone();
        let from_frames = (new_start_secs * fps.max(1.0)).round() as u64;
        let dur_frames = (new_duration_secs * fps.max(1.0)).round().max(1.0) as u64;
        let from_re = Regex::new(r#"from\s*=\s*\{[0-9.]+\}"#).unwrap();
        let dur_re = Regex::new(r#"durationInFrames\s*=\s*\{[0-9.]+\}"#).unwrap();
        if !from_re.is_match(&line) || !dur_re.is_match(&line) {
            return Err(AppError::Validation(
                "Target TSX line does not contain `from={...}` and `durationInFrames={...}`".into(),
            ));
        }
        line = from_re
            .replace(&line, format!("from={{{from_frames}}}"))
            .into_owned();
        line = dur_re
            .replace(&line, format!("durationInFrames={{{dur_frames}}}"))
            .into_owned();
        lines[idx] = line;
    } else {
        return Err(AppError::Validation(
            "Direct timeline source editing is only supported on HTML or TSX compositions".into(),
        ));
    }

    let mut updated = lines.join("\n");
    if raw.ends_with('\n') {
        updated.push('\n');
    }
    fs::write(&canon_src, updated)?;
    Ok(())
}

fn attr_str(text: &str, attr: &str) -> Option<String> {
    let p = format!(r#"{attr}\s*=\s*["']([^"']+)["']"#);
    Regex::new(&p)
        .ok()?
        .captures(text)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
}

fn attr_num(text: &str, attr: &str) -> Option<f64> {
    attr_str(text, attr)?.parse::<f64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_multiline_hyperframes_scene_and_audio_tags() {
        let html = r#"
          <div data-composition-id="main"
               data-start="0" data-duration="10" data-width="1920">
            <!-- <div data-start="3" data-duration="8"> -->
            <div
              data-composition-id="opening"
              data-composition-src="compositions/opening.html"
              data-start="0"
              data-duration="4"
              data-track-index="1">
            </div>
            <audio
              id="soundtrack"
              data-start="0"
              data-duration="10"
              data-track-index="2">
            </audio>
          </div>"#;
        let timeline = parse_hyperframes_timeline(
            Path::new("index.html"),
            html,
            None,
            0.0,
            1920,
            1080,
            30.0,
            false,
            &[],
        );
        assert_eq!(timeline.duration_secs, 10.0);
        assert_eq!(timeline.markers.len(), 1);
        assert_eq!(timeline.markers[0].label, "opening");
        assert_eq!(timeline.tracks.len(), 2);
        assert!(timeline.tracks.iter().any(|track| track.kind == "audio"));
    }
}
