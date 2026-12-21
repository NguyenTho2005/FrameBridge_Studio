use crate::video_editor::types::{NleClip, NleTimeline, TimeUs};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackEngineInfo {
    pub pipeline: String,
    pub preview_quality: String,
    pub supports_canvas_compositing: bool,
    pub supports_web_audio_mixer: bool,
    pub hardware_decoding_note: String,
}

impl PlaybackEngineInfo {
    pub fn describe(preview_quality: &str) -> Self {
        Self {
            pipeline: "HTML5 Video Pool + Canvas 2D Compositor + Web Audio API".into(),
            preview_quality: preview_quality.to_string(),
            supports_canvas_compositing: true,
            supports_web_audio_mixer: true,
            hardware_decoding_note: "Delegated to WebKitGTK / GStreamer with automatic software fallback".into(),
        }
    }
}

/// Returns all enabled, visible clips overlapping `time_us`, ordered from bottom layer to top.
pub fn active_clips_at(timeline: &NleTimeline, time_us: TimeUs) -> Vec<&NleClip> {
    let mut tracks: Vec<_> = timeline.tracks.iter().filter(|t| t.visible).collect();
    tracks.sort_by_key(|t| std::cmp::Reverse(t.order));
    let mut clips = Vec::new();
    for tr in tracks {
        for c in &tr.clips {
            if c.enabled && time_us >= c.start_us && time_us < c.end_us() {
                clips.push(c);
            }
        }
    }
    clips
}
