use crate::video_editor::keyframes::{speed_segments, SpeedSegment};
use crate::video_editor::types::NleClip;

struct SourceSegment {
    start: f64,
    end: f64,
    curve: SpeedSegment,
}

fn invert(segments: &[SourceSegment]) -> String {
    if segments.len() > 1 {
        let mid = segments.len() / 2;
        return format!(
            "if(lt(ld(9),{}),{},{})",
            segments[mid].start,
            invert(&segments[..mid]),
            invert(&segments[mid..])
        );
    }
    let segment = &segments[0];
    let SourceSegment { start, end, curve } = segment;
    let base = curve.start;
    let rate = curve.speed;
    let slope = curve.slope;
    let distance = format!("clip(ld(9)-{start},0,{})", end - start);
    // Stable inverse of the integral of a linearly changing positive speed.
    format!("{base}+2*{distance}/({rate}+sqrt(max(0,{rate}^2+2*({slope})*{distance})))")
}

pub(super) fn filters(clip: &NleClip, duration: f64, fps: &str) -> Vec<String> {
    let mut accumulated = 0.0;
    let segments: Vec<_> = speed_segments(&clip.speed_ramp)
        .into_iter()
        .map(|curve| {
            let start = accumulated;
            let span = curve.end - curve.start;
            accumulated += span * (curve.speed + 0.5 * curve.slope * span);
            SourceSegment {
                start,
                end: accumulated,
                curve,
            }
        })
        .collect();
    let inverse = invert(&segments);
    vec![
        "settb=AVTB".into(),
        format!("setpts='st(9,(PTS-STARTPTS)*TB/{duration});({inverse})*{duration}/TB'"),
        format!("fps={fps}"),
        format!("tpad=stop_mode=clone:stop_duration={duration}"),
        format!("trim=duration={duration}"),
    ]
}
