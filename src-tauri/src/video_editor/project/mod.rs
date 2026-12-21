use crate::video_editor::types::{
    ClipKind, NleClip, NleTemplate, NleTimeline, RationalFps, TextStyle, TrackKind,
};
use chrono::Utc;

pub fn resolution_for_aspect(aspect: &str) -> (u32, u32) {
    match aspect {
        "9:16" => (1080, 1920),
        "1:1" => (1080, 1080),
        "4:5" => (1080, 1350),
        "4:3" => (1440, 1080),
        _ => (1920, 1080),
    }
}

/// 10 original FrameBridge template categories (zero copied commercial assets).
pub fn built_in_templates() -> Vec<NleTemplate> {
    let specs = [
        ("tpl-shorts", "FrameBridge YouTube Shorts", "YouTube Shorts", "Vertical 9:16 punchy intro + subtitle safe-zone template", "9:16", "Tiêu đề Shorts"),
        ("tpl-tiktok", "FrameBridge TikTok Hook", "TikTok", "High-retention 9:16 opener with hook title card", "9:16", "3 Mẹo Cực Nhanh"),
        ("tpl-reels", "FrameBridge Instagram Reels", "Instagram Reels", "Clean editorial 9:16 reel with centered typography", "9:16", "Reel Mới"),
        ("tpl-edu", "FrameBridge Educational Lesson", "Educational videos", "16:9 structured explainer with chapter titles and lower third", "16:9", "Bài học 01"),
        ("tpl-diorama", "FrameBridge Diorama Story", "Diorama animation", "9:16 miniature storytelling frame with warm subtitle box", "9:16", "Câu chuyện thu nhỏ"),
        ("tpl-story", "FrameBridge Narrative Short", "Storytelling", "16:9 cinematic letterboxing guide with narrator track", "16:9", "Chương 1"),
        ("tpl-product", "FrameBridge Product Showcase", "Product showcases", "1:1 crisp product highlight with animated caption card", "1:1", "Điểm nổi bật"),
        ("tpl-ads", "FrameBridge Social Ad", "Advertisements", "4:5 campaign slot with bold CTA title overlay", "4:5", "Khám phá ngay"),
        ("tpl-motion", "FrameBridge Motion Graphic", "Motion graphics", "16:9 layered overlay & kinetic title composition", "16:9", "Motion Studio"),
        ("tpl-vlog", "FrameBridge Daily Vlog", "Vlogs", "16:9 balanced A/B-roll timeline with music bed & captions", "16:9", "Nhật ký hôm nay"),
    ];

    let now = Utc::now().to_rfc3339();
    specs
        .into_iter()
        .map(|(id, name, category, description, aspect, title)| {
            let (w, h) = resolution_for_aspect(aspect);
            let mut tl = NleTimeline::default_for_resolution(w, h, RationalFps::default(), aspect);
            if let Some(txt_track) = tl.tracks.iter_mut().find(|t| t.kind == TrackKind::Text) {
                let mut clip = NleClip::new_basic(
                    format!("{id}-title"),
                    title.into(),
                    ClipKind::Text,
                    None,
                    0,
                    3_000_000,
                );
                clip.text = Some(TextStyle {
                    content: title.into(),
                    font_size: if h > w { 64.0 } else { 58.0 },
                    animation_preset: "pop".into(),
                    ..TextStyle::default()
                });
                txt_track.clips.push(clip);
            }
            tl.recompute_duration();
            NleTemplate {
                id: id.into(),
                name: name.into(),
                category: category.into(),
                description: description.into(),
                aspect: aspect.into(),
                built_in: true,
                timeline: tl,
                created_at: now.clone(),
            }
        })
        .collect()
}
