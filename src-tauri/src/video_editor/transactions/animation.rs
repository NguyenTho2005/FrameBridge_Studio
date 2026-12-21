use crate::video_editor::types::{
    EasingKind, Keyframe, KeyframeTrack, LoopMode, NleClip, SpeedPoint,
};
use serde_json::Value;

fn time(op: &Value, duration: i64) -> Result<Option<i64>, String> {
    let Some(raw) = op.get("time_us").or_else(|| op.get("timeUs")) else {
        return Ok(None);
    };
    raw.as_i64()
        .filter(|n| (0..=duration).contains(n))
        .map(Some)
        .ok_or_else(|| format!("Keyframe time_us must be an integer between 0 and {duration}"))
}

fn value(op: &Value, property: &str) -> Result<Option<f64>, String> {
    let bounds = match property {
        "x" | "y" | "positionX" | "positionY" => (-4.0, 4.0),
        "scale" => (0.05, 8.0),
        "rotation" | "rotationDeg" => (-3600.0, 3600.0),
        "opacity" => (0.0, 1.0),
        "volume" => (0.0, 4.0),
        _ => return Err(format!("Unsupported keyframe property '{property}'")),
    };
    let Some(raw) = op.get("value") else {
        return Ok(None);
    };
    raw.as_f64()
        .filter(|n| (bounds.0..=bounds.1).contains(n))
        .map(Some)
        .ok_or_else(|| {
            format!(
                "Keyframe {property} value must be between {} and {}",
                bounds.0, bounds.1
            )
        })
}

fn set_easing(key: &mut Keyframe, op: &Value) -> Result<(), String> {
    if let Some(easing) = op.get("easing") {
        key.easing =
            serde_json::from_value(easing.clone()).map_err(|_| "Unsupported keyframe easing")?;
    }
    if let Some(bezier) = op.get("bezier") {
        let [x1, y1, x2, y2]: [f64; 4] = serde_json::from_value(bezier.clone())
            .map_err(|_| "bezier must contain four numbers [x1,y1,x2,y2]")?;
        if ![x1, x2].iter().all(|x| (0.0..=1.0).contains(x))
            || ![y1, y2].iter().all(|y| (-4.0..=4.0).contains(y))
        {
            return Err("Bezier x handles must be in [0,1] and y handles in [-4,4]".into());
        }
        if key.easing != EasingKind::Bezier {
            return Err("Bezier handles require bezier easing".into());
        }
        key.bezier = Some([x1, y1, x2, y2]);
    }
    if key.easing != EasingKind::Bezier {
        key.bezier = None;
    } else if key.bezier.is_none() {
        key.bezier = Some([0.25, 0.1, 0.25, 1.0]);
    }
    Ok(())
}

pub(super) fn edit_keyframe(clip: &mut NleClip, kind: &str, op: &Value) -> Result<String, String> {
    let at = time(op, clip.duration_us)?;
    if kind == "add_keyframe" {
        let property = op["property"].as_str().ok_or("property is required")?;
        let mut key = Keyframe {
            id: uuid::Uuid::new_v4().to_string(),
            time_us: at.ok_or("time_us is required")?,
            value: value(op, property)?.ok_or("value is required")?,
            easing: EasingKind::EaseInOut,
            bezier: None,
        };
        set_easing(&mut key, op)?;
        let track = match clip.keyframes.iter_mut().find(|t| t.property == property) {
            Some(track) => track,
            None => {
                clip.keyframes.push(KeyframeTrack {
                    property: property.into(),
                    loop_mode: LoopMode::None,
                    keyframes: Vec::new(),
                });
                clip.keyframes.last_mut().unwrap()
            }
        };
        if track.keyframes.len() >= 256 || track.keyframes.iter().any(|k| k.time_us == key.time_us)
        {
            return Err("Duplicate keyframe time or per-property keyframe limit reached".into());
        }
        let id = key.id.clone();
        track.keyframes.push(key);
        track.keyframes.sort_by_key(|k| k.time_us);
        return Ok(id);
    }

    let id = op["keyframe_id"]
        .as_str()
        .ok_or("keyframe_id is required")?;
    let (track_index, key_index) = clip
        .keyframes
        .iter()
        .enumerate()
        .find_map(|(i, track)| {
            track
                .keyframes
                .iter()
                .position(|key| key.id == id)
                .map(|j| (i, j))
        })
        .ok_or("Keyframe not found")?;
    let track = &mut clip.keyframes[track_index];
    if kind == "remove_keyframe" {
        track.keyframes.remove(key_index);
        if track.keyframes.is_empty() {
            clip.keyframes.remove(track_index);
        }
        return Ok(id.into());
    }
    let mut key = track.keyframes[key_index].clone();
    if let Some(at) = at {
        if track
            .keyframes
            .iter()
            .any(|k| k.id != id && k.time_us == at)
        {
            return Err("Another keyframe already exists at time_us".into());
        }
        key.time_us = at;
    }
    if let Some(value) = value(op, &track.property)? {
        key.value = value;
    }
    set_easing(&mut key, op)?;
    track.keyframes[key_index] = key;
    track.keyframes.sort_by_key(|k| k.time_us);
    Ok(id.into())
}

pub(super) fn set_speed_curve(clip: &mut NleClip, op: &Value) -> Result<(), String> {
    let raw = op["points"].as_array().ok_or("points array is required")?;
    if raw.len() > 128 {
        return Err("A speed curve can contain at most 128 points".into());
    }
    let points: Vec<SpeedPoint> = raw
        .iter()
        .map(|point| {
            serde_json::from_value(point.clone())
                .map_err(|_| "Each speed point requires numeric position and speed")
        })
        .collect::<Result<_, _>>()?;
    if points
        .iter()
        .any(|p| !(0.0..=1.0).contains(&p.position) || !(0.1..=10.0).contains(&p.speed))
        || points.windows(2).any(|p| p[0].position >= p[1].position)
    {
        return Err(
            "Speed positions must increase strictly in [0,1], with speeds in [0.1,10]".into(),
        );
    }
    clip.speed_ramp = points;
    Ok(())
}
