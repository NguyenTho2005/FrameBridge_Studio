use crate::video_editor::types::{ClipMask, MaskShape, NleClip};
use serde_json::Value;

fn number(op: &Value, key: &str, min: f64, max: f64, dest: &mut f64) -> Result<(), String> {
    if let Some(raw) = op.get(key) {
        *dest = raw
            .as_f64()
            .filter(|v| (min..=max).contains(v))
            .ok_or_else(|| format!("{key} must be between {min} and {max}"))?;
    }
    Ok(())
}

fn flag(op: &Value, key: &str, dest: &mut bool) -> Result<(), String> {
    if let Some(raw) = op.get(key) {
        *dest = raw
            .as_bool()
            .ok_or_else(|| format!("{key} must be a boolean"))?;
    }
    Ok(())
}

pub(super) fn edit_mask(clip: &mut NleClip, kind: &str, op: &Value) -> Result<String, String> {
    let is_new = kind == "apply_mask";
    let mut index = None;
    let mut mask = if is_new {
        if clip.masks.len() >= 16 {
            return Err("A clip can contain at most 16 masks".into());
        }
        ClipMask {
            id: uuid::Uuid::new_v4().to_string(),
            shape: MaskShape::Rectangle,
            enabled: true,
            x: 0.5,
            y: 0.5,
            width: 0.7,
            height: 0.7,
            rotation_deg: 0.0,
            feather: 0.05,
            expansion: 0.0,
            invert: false,
            points: Vec::new(),
        }
    } else {
        let id = op["mask_id"].as_str().ok_or("mask_id is required")?;
        let idx = clip
            .masks
            .iter()
            .position(|m| m.id == id)
            .ok_or("Mask not found")?;
        if kind == "remove_mask" {
            return Ok(clip.masks.remove(idx).id);
        }
        index = Some(idx);
        clip.masks[idx].clone()
    };
    if let Some(shape) = op.get("shape") {
        mask.shape = match shape.as_str() {
            Some("rectangle") => MaskShape::Rectangle,
            Some("circle" | "ellipse") => MaskShape::Circle,
            Some("linear") => MaskShape::Linear,
            _ => {
                return Err("Supported tool mask shapes are rectangle, ellipse, and linear".into())
            }
        };
    }
    if op.get("points").is_some() {
        return Err("Mask path editing is unavailable through this tool".into());
    }
    number(op, "x", 0.0, 1.0, &mut mask.x)?;
    number(op, "y", 0.0, 1.0, &mut mask.y)?;
    number(op, "width", 0.02, 2.0, &mut mask.width)?;
    number(op, "height", 0.02, 2.0, &mut mask.height)?;
    number(op, "feather", 0.0, 1.0, &mut mask.feather)?;
    number(op, "expansion", -1.0, 1.0, &mut mask.expansion)?;
    flag(op, "enabled", &mut mask.enabled)?;
    flag(op, "invert", &mut mask.invert)?;
    let id = mask.id.clone();
    if let Some(index) = index {
        clip.masks[index] = mask;
    } else {
        clip.masks.push(mask);
    }
    Ok(id)
}

pub(super) fn edit_effect(clip: &mut NleClip, kind: &str, op: &Value) -> Result<String, String> {
    let id = op["effect_instance_id"]
        .as_str()
        .ok_or("effect_instance_id is required")?;
    let index = clip
        .effects
        .iter()
        .position(|effect| effect.id == id)
        .ok_or("Effect instance not found")?;
    if kind == "remove_effect" {
        return Ok(clip.effects.remove(index).id);
    }
    let mut effect = clip.effects[index].clone();
    number(op, "intensity", 0.0, 1.0, &mut effect.intensity)?;
    flag(op, "enabled", &mut effect.enabled)?;
    let dest = if let Some(raw) = op.get("index") {
        raw.as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n < clip.effects.len())
            .ok_or("Effect index is outside the stack")?
    } else {
        index
    };
    clip.effects.remove(index);
    clip.effects.insert(dest, effect);
    Ok(id.into())
}

pub(super) fn chroma_key(clip: &mut NleClip, op: &Value) -> Result<(), String> {
    let key = &mut clip.chroma_key;
    key.enabled = true;
    flag(op, "enabled", &mut key.enabled)?;
    if let Some(raw) = op.get("color_hex") {
        let value = raw
            .as_str()
            .and_then(|text| text.strip_prefix('#'))
            .filter(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or("color_hex must use #RRGGBB format")?;
        key.color_hex = format!("#{value}");
    }
    number(op, "tolerance", 0.01, 0.9, &mut key.tolerance)?;
    number(op, "softness", 0.0, 0.6, &mut key.softness)?;
    number(
        op,
        "spill_suppression",
        0.0,
        1.0,
        &mut key.spill_suppression,
    )?;
    Ok(())
}

pub(super) fn audio_settings(clip: &mut NleClip, kind: &str, op: &Value) -> Result<(), String> {
    let audio = &mut clip.audio;
    match kind {
        "set_pan" => number(op, "pan", -1.0, 1.0, &mut audio.pan)?,
        "set_fade" => {
            for (field, current) in [
                ("fade_in_us", &mut audio.fade_in_us),
                ("fade_out_us", &mut audio.fade_out_us),
            ] {
                if let Some(value) = op.get(field) {
                    *current = value
                        .as_i64()
                        .filter(|v| (0..=clip.duration_us).contains(v))
                        .ok_or_else(|| {
                            format!("{field} must be an integer within the clip duration")
                        })?;
                }
            }
        }
        "apply_equalizer" => {
            number(op, "low_db", -18.0, 18.0, &mut audio.eq_low_db)?;
            number(op, "mid_db", -18.0, 18.0, &mut audio.eq_mid_db)?;
            number(op, "high_db", -18.0, 18.0, &mut audio.eq_high_db)?;
        }
        "apply_compressor" => {
            audio.compressor_enabled = true;
            flag(op, "enabled", &mut audio.compressor_enabled)?;
        }
        "reduce_noise" => number(op, "amount", 0.0, 1.0, &mut audio.noise_reduction)?,
        "enhance_voice" => {
            audio.voice_enhance = true;
            flag(op, "enabled", &mut audio.voice_enhance)?;
        }
        "adjust_pitch" => number(op, "semitones", -12.0, 12.0, &mut audio.pitch_semitones)?,
        _ => return Err(format!("Unsupported audio operation '{kind}'")),
    }
    Ok(())
}
