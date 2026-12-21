use crate::video_editor::types::{EasingKind, Keyframe, LoopMode, NleClip, US_PER_SEC};

fn cubic(u: &str, p1: f64, p2: f64) -> String {
    format!(
        "({}*(1-{u})^2*{u}+{}*(1-{u})*{u}^2+{u}^3)",
        3.0 * p1,
        3.0 * p2
    )
}

// FFmpeg expression registers are local to an expression. Register 0 contains normalized time.
fn segment_easing(key: &Keyframe) -> String {
    let x = "ld(0)";
    match key.easing {
        EasingKind::Linear => x.into(),
        EasingKind::Hold => "0".into(),
        EasingKind::EaseIn => format!("{x}^3"),
        EasingKind::EaseOut => format!("1-(1-{x})^3"),
        EasingKind::EaseInOut => format!("if(lt({x},0.5),4*{x}^3,1-4*(1-{x})^3)"),
        EasingKind::Bezier => {
            let [x1, y1, x2, y2] = key.bezier.unwrap_or([0.25, 0.1, 0.25, 1.0]);
            let cx = cubic("ld(3)", x1.clamp(0.0, 1.0), x2.clamp(0.0, 1.0));
            let cy = cubic("ld(3)", y1, y2);
            // Bisection of x(u) followed by y(u). Handles are validated by the editor API.
            format!("if(lte({x},0),0,st(1,0);st(2,1);st(4,0);while(lt(ld(4),20),st(3,(ld(1)+ld(2))/2);if(lt({cx},{x}),st(1,ld(3)),st(2,ld(3)));st(4,ld(4)+1));st(3,(ld(1)+ld(2))/2);{cy})")
        }
    }
}

fn seconds(micros: i64) -> f64 {
    micros as f64 / US_PER_SEC as f64
}

fn segments(keys: &[&Keyframe]) -> String {
    if keys.len() == 2 {
        let a = keys[0];
        let b = keys[1];
        let start = seconds(a.time_us);
        let duration = seconds(b.time_us.saturating_sub(a.time_us).max(1));
        let delta = b.value - a.value;
        let easing = segment_easing(a);
        return format!(
            "(st(0,clip((ld(9)-{start})/{duration},0,1));{}+({delta})*({easing}))",
            a.value
        );
    }
    let mid = keys.len() / 2;
    let boundary = seconds(keys[mid].time_us);
    format!(
        "if(lt(ld(9),{boundary}),{}, {})",
        segments(&keys[..=mid]),
        segments(&keys[mid..])
    )
}

pub(super) fn property_expression(
    clip: &NleClip,
    properties: &[&str],
    time: &str,
) -> Option<String> {
    // Canvas evaluates tracks in order. The last non-empty track for a property supplies its value.
    let track = clip.keyframes.iter().rev().find(|track| {
        properties.contains(&track.property.as_str()) && !track.keyframes.is_empty()
    })?;
    if track.keyframes.len() > 256
        || track.keyframes.iter().any(|key| {
            !key.value.is_finite()
                || key
                    .bezier
                    .is_some_and(|handles| handles.iter().any(|v| !v.is_finite()))
        })
    {
        return None;
    }
    let mut keys: Vec<_> = track.keyframes.iter().collect();
    keys.sort_by_key(|key| key.time_us);
    keys.dedup_by_key(|key| key.time_us);
    let first = keys[0];
    let last = keys[keys.len() - 1];
    if keys.len() == 1 {
        return Some(first.value.to_string());
    }
    let start = seconds(first.time_us);
    let end = seconds(last.time_us);
    let span = end - start;
    let local = match track.loop_mode {
        LoopMode::None => time.to_owned(),
        LoopMode::Loop => {
            format!("if(lt({time},{start}),{time},{start}+mod({time}-{start},{span}))")
        }
        LoopMode::PingPong => {
            let cycle = 2.0 * span;
            format!("if(lt({time},{start}),{time},{end}-abs(mod({time}-{start},{cycle})-{span}))")
        }
    };
    Some(format!(
        "(st(9,{local});if(lte(ld(9),{start}),{},if(gte(ld(9),{end}),{},{})))",
        first.value,
        last.value,
        segments(&keys),
    ))
}
