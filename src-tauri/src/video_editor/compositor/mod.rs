use crate::video_editor::keyframes::evaluate_track;
use crate::video_editor::types::{ClipTransform, NleClip, TimeUs};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvaluatedClipState {
    pub clip_id: String,
    pub transform: ClipTransform,
    pub opacity: f64,
    pub volume: f64,
}

/// Shared evaluation contract used by preview tests and export planning.
pub fn evaluate_clip_state(clip: &NleClip, rel_time_us: TimeUs) -> EvaluatedClipState {
    let mut transform = clip.transform.clone();
    let mut opacity = clip.opacity;
    let mut volume = clip.audio.volume;

    for track in &clip.keyframes {
        match track.property.as_str() {
            "x" | "positionX" => transform.x = evaluate_track(track, rel_time_us, transform.x),
            "y" | "positionY" => transform.y = evaluate_track(track, rel_time_us, transform.y),
            "scale" => {
                let s = evaluate_track(track, rel_time_us, transform.scale_x);
                transform.scale_x = s;
                transform.scale_y = s;
            }
            "scaleX" => transform.scale_x = evaluate_track(track, rel_time_us, transform.scale_x),
            "scaleY" => transform.scale_y = evaluate_track(track, rel_time_us, transform.scale_y),
            "rotation" | "rotationDeg" => {
                transform.rotation_deg = evaluate_track(track, rel_time_us, transform.rotation_deg);
            }
            "opacity" => opacity = evaluate_track(track, rel_time_us, opacity).clamp(0.0, 1.0),
            "volume" => volume = evaluate_track(track, rel_time_us, volume).clamp(0.0, 4.0),
            _ => {}
        }
    }

    EvaluatedClipState {
        clip_id: clip.id.clone(),
        transform,
        opacity,
        volume,
    }
}
