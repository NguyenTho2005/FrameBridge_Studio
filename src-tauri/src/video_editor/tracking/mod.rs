use crate::paths::resolve_executable;
use crate::video_editor::types::{
    EasingKind, Keyframe, KeyframeTrack, LoopMode, MotionTrackPath, NleClip,
};
use std::process::{Command, Stdio};

/// Checks honestly whether OpenCV (`cv2`) is available locally for optional object/face tracking.
pub fn probe_tracking_provider() -> (bool, String) {
    let Some(python) = resolve_executable("python3") else {
        return (false, "python3 not installed".into());
    };
    let ok = Command::new(python)
        .args(["-c", "import cv2; print(cv2.__version__)"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    match ok {
        Some(ver) => (true, format!("OpenCV {ver} available")),
        None => (false, "OpenCV (python3-opencv) not installed; manual keyframes remain available".into()),
    }
}

/// Applies a verified or manually adjusted `MotionTrackPath` onto a clip as position X/Y keyframes.
pub fn apply_motion_path_keyframes(clip: &mut NleClip, path: &MotionTrackPath) {
    if path.points.is_empty() {
        return;
    }
    let mut xs = Vec::with_capacity(path.points.len());
    let mut ys = Vec::with_capacity(path.points.len());
    for pt in &path.points {
        let rel = (pt.time_us - clip.start_us).clamp(0, clip.duration_us.max(1));
        xs.push(Keyframe {
            id: uuid::Uuid::new_v4().to_string(),
            time_us: rel,
            value: pt.x.clamp(-1.0, 1.0),
            easing: EasingKind::Linear,
            bezier: None,
        });
        ys.push(Keyframe {
            id: uuid::Uuid::new_v4().to_string(),
            time_us: rel,
            value: pt.y.clamp(-1.0, 1.0),
            easing: EasingKind::Linear,
            bezier: None,
        });
    }
    clip.keyframes.retain(|t| t.property != "x" && t.property != "y");
    clip.keyframes.push(KeyframeTrack {
        property: "x".into(),
        loop_mode: LoopMode::None,
        keyframes: xs,
    });
    clip.keyframes.push(KeyframeTrack {
        property: "y".into(),
        loop_mode: LoopMode::None,
        keyframes: ys,
    });
}
