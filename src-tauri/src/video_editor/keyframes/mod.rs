use crate::video_editor::types::{EasingKind, Keyframe, KeyframeTrack, LoopMode, SpeedPoint, TimeUs};

pub fn apply_easing(t: f64, easing: EasingKind, bezier: Option<[f64; 4]>) -> f64 {
    let x = t.clamp(0.0, 1.0);
    match easing {
        EasingKind::Linear => x,
        EasingKind::Hold => {
            if x >= 1.0 {
                1.0
            } else {
                0.0
            }
        }
        EasingKind::EaseIn => x * x * x,
        EasingKind::EaseOut => {
            let inv = 1.0 - x;
            1.0 - inv * inv * inv
        }
        EasingKind::EaseInOut => {
            if x < 0.5 {
                4.0 * x * x * x
            } else {
                1.0 - (-2.0 * x + 2.0).powi(3) / 2.0
            }
        }
        EasingKind::Bezier => {
            let [x1, y1, x2, y2] = bezier.unwrap_or([0.25, 0.1, 0.25, 1.0]);
            solve_cubic_bezier(x, x1.clamp(0.0, 1.0), y1, x2.clamp(0.0, 1.0), y2)
        }
    }
}

fn bezier_sample(u: f64, p1: f64, p2: f64) -> f64 {
    let inv = 1.0 - u;
    3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
}

fn bezier_derivative(u: f64, p1: f64, p2: f64) -> f64 {
    let inv = 1.0 - u;
    3.0 * inv * inv * p1 + 6.0 * inv * u * (p2 - p1) + 3.0 * u * u * (1.0 - p2)
}

pub fn solve_cubic_bezier(target_x: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    if target_x <= 0.0 {
        return 0.0;
    }
    if target_x >= 1.0 {
        return 1.0;
    }
    // Newton-Raphson with bisection fallback for guaranteed convergence
    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    let mut u = target_x;
    for _ in 0..8 {
        let err = bezier_sample(u, x1, x2) - target_x;
        if err.abs() < 1e-6 {
            return bezier_sample(u, y1, y2);
        }
        if err < 0.0 {
            lo = u;
        } else {
            hi = u;
        }
        let d = bezier_derivative(u, x1, x2);
        if d.abs() < 1e-6 {
            u = 0.5 * (lo + hi);
        } else {
            let next = u - err / d;
            u = if next > lo && next < hi {
                next
            } else {
                0.5 * (lo + hi)
            };
        }
    }
    for _ in 0..12 {
        let mid = 0.5 * (lo + hi);
        let val = bezier_sample(mid, x1, x2);
        if (val - target_x).abs() < 1e-6 {
            return bezier_sample(mid, y1, y2);
        }
        if val < target_x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    bezier_sample(0.5 * (lo + hi), y1, y2)
}

pub fn evaluate_track(track: &KeyframeTrack, rel_time_us: TimeUs, default_value: f64) -> f64 {
    if track.keyframes.is_empty() {
        return default_value;
    }
    let mut sorted: Vec<&Keyframe> = track.keyframes.iter().collect();
    sorted.sort_by_key(|k| k.time_us);

    if sorted.len() == 1 {
        return sorted[0].value;
    }
    let first_t = sorted[0].time_us;
    let last_t = sorted[sorted.len() - 1].time_us;
    let span = (last_t - first_t).max(1);

    let t = match track.loop_mode {
        LoopMode::None => rel_time_us,
        LoopMode::Loop => {
            if rel_time_us < first_t {
                rel_time_us
            } else {
                first_t + (rel_time_us - first_t).rem_euclid(span)
            }
        }
        LoopMode::PingPong => {
            if rel_time_us < first_t {
                rel_time_us
            } else {
                let cycle = span * 2;
                let phase = (rel_time_us - first_t).rem_euclid(cycle);
                if phase <= span {
                    first_t + phase
                } else {
                    last_t - (phase - span)
                }
            }
        }
    };

    if t <= first_t {
        return sorted[0].value;
    }
    if t >= last_t {
        return sorted[sorted.len() - 1].value;
    }

    for pair in sorted.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if t >= a.time_us && t <= b.time_us {
            let dt = (b.time_us - a.time_us).max(1) as f64;
            let norm = (t - a.time_us) as f64 / dt;
            let eased = apply_easing(norm, a.easing, a.bezier);
            return a.value + (b.value - a.value) * eased;
        }
    }
    default_value
}

/// Evaluates speed at normalized timeline progress `p` in `[0, 1]`.
pub fn evaluate_speed_at(points: &[SpeedPoint], constant_speed: f64, p: f64) -> f64 {
    if points.is_empty() {
        return constant_speed.clamp(0.1, 10.0);
    }
    let mut sorted = points.to_vec();
    sorted.sort_by(|a, b| a.position.total_cmp(&b.position));
    let x = p.clamp(0.0, 1.0);
    if x <= sorted[0].position {
        return sorted[0].speed.clamp(0.1, 10.0);
    }
    if x >= sorted[sorted.len() - 1].position {
        return sorted[sorted.len() - 1].speed.clamp(0.1, 10.0);
    }
    for pair in sorted.windows(2) {
        if x >= pair[0].position && x <= pair[1].position {
            let span = (pair[1].position - pair[0].position).max(1e-6);
            let t = (x - pair[0].position) / span;
            return (pair[0].speed + (pair[1].speed - pair[0].speed) * t).clamp(0.1, 10.0);
        }
    }
    constant_speed.clamp(0.1, 10.0)
}

/// Integrates a piecewise-linear speed ramp to map clip-relative timeline time to source offset.
pub fn timeline_us_to_source_us(
    rel_time_us: TimeUs,
    clip_duration_us: TimeUs,
    points: &[SpeedPoint],
    constant_speed: f64,
) -> TimeUs {
    if clip_duration_us <= 0 || rel_time_us <= 0 {
        return 0;
    }
    if points.is_empty() {
        return (rel_time_us as f64 * constant_speed.clamp(0.1, 10.0)).round() as TimeUs;
    }
    let target = (rel_time_us as f64 / clip_duration_us as f64).min(1.0);
    let area = speed_segments(points).iter().map(|segment| {
        let span = (target.min(segment.end) - segment.start).max(0.0);
        span * (segment.speed + 0.5 * segment.slope * span)
    }).sum::<f64>();
    (area * clip_duration_us as f64).round() as TimeUs
}

pub(crate) struct SpeedSegment {
    pub start: f64,
    pub end: f64,
    pub speed: f64,
    pub slope: f64,
}

pub(crate) fn speed_segments(points: &[SpeedPoint]) -> Vec<SpeedSegment> {
    let mut sorted = points.to_vec();
    sorted.sort_by(|a, b| a.position.total_cmp(&b.position));
    let mut start = 0.0;
    let mut speed = sorted[0].speed.clamp(0.1, 10.0);
    let mut segments = Vec::with_capacity(sorted.len() + 1);
    for point in sorted {
        let end = point.position.clamp(0.0, 1.0);
        let next_speed = point.speed.clamp(0.1, 10.0);
        if end > start {
            segments.push(SpeedSegment { start, end, speed, slope: (next_speed - speed) / (end - start) });
        }
        start = end;
        speed = next_speed;
    }
    if start < 1.0 {
        segments.push(SpeedSegment { start, end: 1.0, speed, slope: 0.0 });
    }
    segments
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolates_linear_hold_eases_and_bezier() {
        assert!((apply_easing(0.5, EasingKind::Linear, None) - 0.5).abs() < 1e-6);
        assert_eq!(apply_easing(0.99, EasingKind::Hold, None), 0.0);
        assert_eq!(apply_easing(1.0, EasingKind::Hold, None), 1.0);
        assert!(apply_easing(0.5, EasingKind::EaseIn, None) < 0.25);
        assert!(apply_easing(0.5, EasingKind::EaseOut, None) > 0.75);
        assert!((apply_easing(0.5, EasingKind::EaseInOut, None) - 0.5).abs() < 1e-6);
        let bz = apply_easing(0.5, EasingKind::Bezier, Some([0.42, 0.0, 0.58, 1.0]));
        assert!((bz - 0.5).abs() < 0.05);
    }

    #[test]
    fn evaluates_loop_and_ping_pong_keyframes() {
        let mut track = KeyframeTrack {
            property: "opacity".into(),
            loop_mode: LoopMode::Loop,
            keyframes: vec![
                Keyframe { id: "1".into(), time_us: 0, value: 0.0, easing: EasingKind::Linear, bezier: None },
                Keyframe { id: "2".into(), time_us: 1_000_000, value: 1.0, easing: EasingKind::Linear, bezier: None },
            ],
        };
        assert!((evaluate_track(&track, 1_500_000, 0.0) - 0.5).abs() < 1e-5);
        track.loop_mode = LoopMode::PingPong;
        assert!((evaluate_track(&track, 1_250_000, 0.0) - 0.75).abs() < 1e-5);
    }

    #[test]
    fn integrates_narrow_speed_ramp_with_exact_segment_boundaries() {
        let points = [(0.0, 1.0), (0.124, 1.0), (0.125, 9.0), (0.126, 1.0), (1.0, 1.0)]
            .map(|(position, speed)| SpeedPoint { position, speed });
        assert_eq!(timeline_us_to_source_us(10_000_000, 10_000_000, &points, 1.0), 10_080_000);
    }

    #[test]
    fn integrates_speed_ramp_accurately() {
        let pts = vec![
            SpeedPoint { position: 0.0, speed: 1.0 },
            SpeedPoint { position: 1.0, speed: 3.0 },
        ];
        // Average speed over [0, 1] is 2.0 => source elapsed = 2 * duration
        let mapped = timeline_us_to_source_us(2_000_000, 2_000_000, &pts, 1.0);
        assert!((mapped - 4_000_000).abs() < 5_000);
    }
}
