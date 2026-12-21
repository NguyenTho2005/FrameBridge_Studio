use crate::video_editor::types::{NleClip, TimeUs};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransitionSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub ffmpeg_xfade: &'static str,
    pub default_duration_us: TimeUs,
    pub category: &'static str,
}

pub const TRANSITION_CATALOG: &[TransitionSpec] = &[
    TransitionSpec { id: "fade", name: "Fade", ffmpeg_xfade: "fade", default_duration_us: 500_000, category: "basic" },
    TransitionSpec { id: "crossDissolve", name: "Cross Dissolve", ffmpeg_xfade: "dissolve", default_duration_us: 600_000, category: "basic" },
    TransitionSpec { id: "slide", name: "Slide", ffmpeg_xfade: "slideleft", default_duration_us: 500_000, category: "motion" },
    TransitionSpec { id: "zoom", name: "Zoom", ffmpeg_xfade: "zoomin", default_duration_us: 500_000, category: "motion" },
    TransitionSpec { id: "push", name: "Push", ffmpeg_xfade: "smoothleft", default_duration_us: 500_000, category: "motion" },
    TransitionSpec { id: "wipe", name: "Wipe", ffmpeg_xfade: "wipeleft", default_duration_us: 500_000, category: "basic" },
    TransitionSpec { id: "spin", name: "Spin", ffmpeg_xfade: "radial", default_duration_us: 500_000, category: "motion" },
    TransitionSpec { id: "blur", name: "Blur", ffmpeg_xfade: "hblur", default_duration_us: 500_000, category: "stylized" },
    TransitionSpec { id: "flash", name: "Flash", ffmpeg_xfade: "fadewhite", default_duration_us: 350_000, category: "light" },
    TransitionSpec { id: "glitch", name: "Glitch", ffmpeg_xfade: "pixelize", default_duration_us: 400_000, category: "stylized" },
    TransitionSpec { id: "shake", name: "Shake", ffmpeg_xfade: "horzopen", default_duration_us: 400_000, category: "motion" },
    TransitionSpec { id: "maskReveal", name: "Mask Reveal", ffmpeg_xfade: "circleopen", default_duration_us: 600_000, category: "stylized" },
    TransitionSpec { id: "filmBurn", name: "Film Burn", ffmpeg_xfade: "fadegrays", default_duration_us: 650_000, category: "light" },
    TransitionSpec { id: "lightLeak", name: "Light Leak", ffmpeg_xfade: "hlslice", default_duration_us: 650_000, category: "light" },
    TransitionSpec { id: "flip3d", name: "3D Flip", ffmpeg_xfade: "vertopen", default_duration_us: 550_000, category: "motion" },
];

pub fn find_transition(id: &str) -> Option<&'static TransitionSpec> {
    TRANSITION_CATALOG.iter().find(|t| t.id == id)
}

/// Validates that both clips are long enough for the requested overlapping transition duration.
pub fn validate_transition_handles(left: &NleClip, right: &NleClip, duration_us: TimeUs) -> Result<TimeUs, String> {
    if duration_us <= 0 {
        return Err("Transition duration must be positive".into());
    }
    let max_allowed = left.duration_us.min(right.duration_us) / 2;
    if max_allowed < 50_000 {
        return Err("Clips are too short for an overlapping transition".into());
    }
    if duration_us > max_allowed {
        return Err(format!(
            "Transition duration ({} ms) exceeds available clip handle ({} ms)",
            duration_us / 1000,
            max_allowed / 1000
        ));
    }
    Ok(duration_us)
}

pub fn ffmpeg_xfade_name(transition_id: &str) -> &'static str {
    find_transition(transition_id)
        .map(|s| s.ffmpeg_xfade)
        .unwrap_or("fade")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video_editor::types::ClipKind;

    #[test]
    fn catalog_contains_15_transitions_and_validates_handles() {
        assert_eq!(TRANSITION_CATALOG.len(), 15);
        let a = NleClip::new_basic("a".into(), "A".into(), ClipKind::Video, None, 0, 2_000_000);
        let b = NleClip::new_basic("b".into(), "B".into(), ClipKind::Video, None, 2_000_000, 1_000_000);
        assert!(validate_transition_handles(&a, &b, 500_000).is_ok());
        assert!(validate_transition_handles(&a, &b, 800_000).is_err());
        assert_eq!(ffmpeg_xfade_name("crossDissolve"), "dissolve");
    }
}
