//! Production-safe structured editing transactions (`schema_version = "1.0"`).
//! Enforces optimistic concurrency (`base_revision`), deterministic `$ref:<alias>` ID
//! resolution, track lock checks, permission policies, automatic checkpoints, and atomic rollback.
mod animation;
mod appearance;

use crate::error::{AppError, AppResult};
use crate::video_editor::effects::EFFECT_CATALOG;
use crate::video_editor::project::resolution_for_aspect;
use crate::video_editor::storage::NleDatabase;
use crate::video_editor::timeline::{
    add_marker, add_track, remove_track, ripple_delete_clip, split_clip, trim_clip,
};
use crate::video_editor::transitions::TRANSITION_CATALOG;
use crate::video_editor::types::{
    ClipEffect, ClipKind, ClipTransition, NleClip,
    NleCheckpoint, NlePermissionPolicy, NleProject, NleTimeline, SubtitleCue, TextStyle, TrackKind,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

pub const TX_SCHEMA_VERSION: &str = "1.0";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditorTransaction {
    pub schema_version: String,
    pub project_id: String,
    pub base_revision: i64,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub idempotency_key: Option<String>,
    pub operations: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransactionPreview {
    pub valid: bool,
    pub base_revision: i64,
    pub current_revision: i64,
    pub expected_next_revision: i64,
    pub summary: String,
    pub diff_lines: Vec<String>,
    pub requires_confirmation: bool,
    pub destructive_reasons: Vec<String>,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
    #[serde(default)]
    pub correction_hints: Vec<String>,
    pub resolved_refs: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransactionCommitResult {
    pub project: NleProject,
    pub checkpoint: Option<NleCheckpoint>,
    pub applied_count: usize,
    pub resolved_refs: BTreeMap<String, String>,
}

fn is_destructive_op(op_type: &str) -> bool {
    matches!(op_type, "delete_clip" | "ripple_delete" | "remove_track" | "export_video")
}

fn resolve_ref(raw: &str, refs: &BTreeMap<String, String>) -> Result<String, String> {
    if let Some(alias) = raw.strip_prefix("$ref:") {
        refs.get(alias)
            .cloned()
            .ok_or_else(|| format!("Unresolved operation reference '$ref:{alias}'"))
    } else {
        Ok(raw.to_string())
    }
}

fn op_str<'a>(op: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    op.get(key).and_then(|v| v.as_str())
}

fn op_clip_id<'a>(op: &'a serde_json::Value) -> Option<&'a str> {
    op_str(op, "clip_id")
        .or_else(|| op_str(op, "clipId"))
        .or_else(|| op_str(op, "target_clip_id"))
        .or_else(|| op_str(op, "targetClipId"))
        .or_else(|| op_str(op, "id"))
}

fn op_track_id<'a>(op: &'a serde_json::Value) -> Option<&'a str> {
    op_str(op, "track_id")
        .or_else(|| op_str(op, "trackId"))
}

fn op_i64(op: &serde_json::Value, key: &str) -> Option<i64> {
    op.get(key).and_then(|v| v.as_i64())
}

fn op_f64(op: &serde_json::Value, key: &str) -> Option<f64> {
    op.get(key).and_then(|v| v.as_f64())
}

fn sample_valid_clip_ids(tl: &NleTimeline) -> String {
    let items: Vec<String> = tl
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .take(8)
        .map(|c| format!("{} ({})", c.id, c.name))
        .collect();
    if items.is_empty() {
        "none (timeline has no clips yet; use add_clip first)".into()
    } else {
        items.join(", ")
    }
}

fn resolve_target_clip_id(
    raw: Option<&str>,
    tl: &NleTimeline,
    refs: &mut BTreeMap<String, String>,
) -> Result<String, String> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(r) => resolve_ref(r, refs),
        None => {
            let all: Vec<&NleClip> = tl.tracks.iter().flat_map(|t| t.clips.iter()).collect();
            if all.len() == 1 {
                let id = all[0].id.clone();
                refs.insert("auto_clip".into(), id.clone());
                Ok(id)
            } else {
                Err("Missing 'clip_id' (multiple or zero clips present on timeline)".into())
            }
        }
    }
}

fn push_color_preset(preset: &str, color: &mut crate::video_editor::types::ClipColorGrade) -> Result<(), String> {
    match preset.to_ascii_lowercase().as_str() {
        "cinematic" => {
            color.contrast = 0.18;
            color.saturation = 1.08;
            color.temperature = 0.06;
            color.vignette = 0.25;
        }
        "warm" | "sunset" | "golden" => {
            color.temperature = 0.28;
            color.saturation = 1.15;
            color.exposure = 0.05;
        }
        "cool" | "cold" | "teal" => {
            color.temperature = -0.25;
            color.contrast = 0.1;
            color.saturation = 0.96;
        }
        "bw" | "black_and_white" | "monochrome" => {
            color.saturation = 0.0;
            color.contrast = 0.22;
        }
        "vintage" | "retro" | "film" => {
            color.saturation = 0.78;
            color.temperature = 0.18;
            color.contrast = 0.08;
            color.vignette = 0.35;
        }
        "vibrant" | "pop" => {
            color.saturation = 1.32;
            color.contrast = 0.12;
            color.exposure = 0.05;
        }
        other => {
            return Err(format!(
                "Unknown color filter preset '{other}'. Valid presets: cinematic, warm, cool, bw, vintage, vibrant"
            ));
        }
    }
    Ok(())
}

fn validate_hex_color(raw: &str, field: &str) -> Result<(), String> {
    let valid = raw
        .strip_prefix('#')
        .is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()));
    if valid {
        Ok(())
    } else {
        Err(format!("{field} must use #RRGGBB format"))
    }
}

fn parse_track_kind(raw: &str) -> TrackKind {
    match raw.to_ascii_lowercase().as_str() {
        "audio" => TrackKind::Audio,
        "overlay" | "image" => TrackKind::Overlay,
        "text" => TrackKind::Text,
        "subtitle" => TrackKind::Subtitle,
        "sticker" => TrackKind::Sticker,
        "adjustment" => TrackKind::Adjustment,
        "effect" => TrackKind::Effect,
        _ => TrackKind::Video,
    }
}

fn normalize_op(raw: &serde_json::Value) -> std::borrow::Cow<'_, serde_json::Value> {
    let nested = raw
        .get("args")
        .or_else(|| raw.get("arguments"))
        .or_else(|| raw.get("params"))
        .and_then(|v| v.as_object());
    match (raw.as_object(), nested) {
        (Some(top), Some(inner)) => {
            let mut merged = serde_json::Map::new();
            for (k, v) in inner {
                merged.insert(k.clone(), v.clone());
            }
            for (k, v) in top {
                if !matches!(k.as_str(), "args" | "arguments" | "params") {
                    merged.insert(k.clone(), v.clone());
                }
            }
            std::borrow::Cow::Owned(serde_json::Value::Object(merged))
        }
        _ => std::borrow::Cow::Borrowed(raw),
    }
}

fn editable_clip<'a>(timeline: &'a mut NleTimeline, id: &str) -> Result<&'a mut NleClip, String> {
    for track in &mut timeline.tracks {
        if let Some(clip) = track.clips.iter_mut().find(|clip| clip.id == id) {
            if track.locked {
                return Err(format!("Track '{}' is locked", track.name));
            }
            return Ok(clip);
        }
    }
    Err(format!("Clip '{id}' not found"))
}

fn execute_operations_on_clone(
    project: &NleProject,
    tx: &EditorTransaction,
    policy: NlePermissionPolicy,
    confirmed: bool,
    db: Option<&NleDatabase>,
) -> (NleTimeline, TransactionPreview) {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let mut correction_hints = Vec::new();
    let mut diff_lines = Vec::new();
    let mut destructive_reasons = Vec::new();
    let mut refs = BTreeMap::new();
    let mut tl = project.timeline.clone();

    if tx.schema_version != TX_SCHEMA_VERSION {
        errors.push(format!(
            "Unsupported transaction schema_version '{}'; expected '{TX_SCHEMA_VERSION}'",
            tx.schema_version
        ));
        correction_hints.push(format!("Set \"schema_version\": \"{TX_SCHEMA_VERSION}\"."));
    }
    if tx.project_id != project.id {
        errors.push(format!(
            "Project mismatch: transaction targets '{}', open project is '{}'",
            tx.project_id, project.id
        ));
        correction_hints.push(format!("Set \"project_id\": \"{}\".", project.id));
    }
    if tx.base_revision != project.revision {
        errors.push(format!(
            "REVISION_CONFLICT: plan base_revision {} does not match current project revision {}. Refresh project context and re-plan.",
            tx.base_revision, project.revision
        ));
        correction_hints.push(format!(
            "Call editor.get_project and re-submit with \"base_revision\": {}.",
            project.revision
        ));
    }
    if tx.operations.is_empty() {
        errors.push("Transaction contains no operations".into());
        correction_hints.push("Provide at least one operation object in \"operations\": [{\"type\": \"...\"}].".into());
    }
    if policy == NlePermissionPolicy::ReadOnly {
        errors.push("PERMISSION_DENIED: active permission policy is read_only".into());
        correction_hints.push("Switch permission policy to confirm_before_apply or allow_routine to apply edits.".into());
    }

    for (idx, raw_op) in tx.operations.iter().enumerate() {
        let op_cow = normalize_op(raw_op);
        let op = op_cow.as_ref();
        let Some(op_type) = op_str(op, "type").or_else(|| op_str(op, "op")) else {
            errors.push(format!("Operation #{idx}: missing 'type' field"));
            continue;
        };
        let out_ref = op_str(op, "output_ref").or_else(|| op_str(op, "outputRef"));

        if is_destructive_op(op_type) {
            destructive_reasons.push(format!("#{idx} {op_type}"));
        }

        let res: Result<String, String> = match op_type {
            "set_aspect_ratio" => {
                let ratio = op_str(op, "ratio").or_else(|| op_str(op, "aspect")).unwrap_or("16:9");
                let (w, h) = resolution_for_aspect(ratio);
                tl.width = w;
                tl.height = h;
                tl.aspect_preset = ratio.to_string();
                Ok(format!("Set canvas aspect ratio to {ratio} ({w}x{h})"))
            }
            "set_project_settings" => {
                if let Some(w) = op_i64(op, "width") { tl.width = w.clamp(240, 7680) as u32; }
                if let Some(h) = op_i64(op, "height") { tl.height = h.clamp(240, 4320) as u32; }
                if let Some(bg) = op_str(op, "background_color") { tl.background_color = bg.into(); }
                Ok(format!("Updated project settings ({}x{})", tl.width, tl.height))
            }
            "add_track" => {
                let kind = parse_track_kind(op_str(op, "kind").unwrap_or("video"));
                let name = op_str(op, "name").unwrap_or("New Track").to_string();
                let id = add_track(&mut tl, name.clone(), kind);
                refs.insert("last_track".into(), id.clone());
                if let Some(r) = out_ref {
                    refs.insert(r.into(), id.clone());
                }
                Ok(format!("Added track '{name}' ({id})"))
            }
            "remove_track" => {
                let raw = op_track_id(op).unwrap_or("");
                match resolve_ref(raw, &refs) {
                    Ok(tid) => {
                        if remove_track(&mut tl, &tid) {
                            Ok(format!("Removed track {tid}"))
                        } else {
                            Err(format!("Track '{tid}' not found"))
                        }
                    }
                    Err(e) => Err(e),
                }
            }
            "add_clip" => {
                let start_us = op_i64(op, "start_us").or_else(|| op_i64(op, "time_us")).unwrap_or(0).max(0);
                let dur_us = op_i64(op, "duration_us").unwrap_or(3_000_000).max(100_000);
                let name = op_str(op, "name").unwrap_or("Clip").to_string();
                let asset_id = op_str(op, "asset_id").map(String::from);
                let resolved_asset = match (db, &asset_id) {
                    (Some(database), Some(ref aid)) => {
                        let found = database.get_asset(aid).ok().flatten();
                        if found.is_none() {
                            warnings.push(format!("Asset '{aid}' not registered in project media bin"));
                        }
                        found
                    }
                    _ => None,
                };
                let kind_str = op_str(op, "kind")
                    .or_else(|| resolved_asset.as_ref().map(|a| a.kind.as_str()))
                    .unwrap_or("video");
                let kind = match kind_str {
                    "audio" => ClipKind::Audio,
                    "image" => ClipKind::Image,
                    "text" => ClipKind::Text,
                    "subtitle" => ClipKind::Subtitle,
                    _ => ClipKind::Video,
                };
                let cid = uuid::Uuid::new_v4().to_string();
                let clip = NleClip::new_basic(cid.clone(), name.clone(), kind, asset_id, start_us, dur_us);
                let track_idx = if let Some(raw_tid) = op_track_id(op) {
                    let tid = resolve_ref(raw_tid, &refs).unwrap_or_default();
                    tl.tracks.iter().position(|t| t.id == tid)
                } else {
                    let want = if kind == ClipKind::Audio { TrackKind::Audio } else if kind == ClipKind::Image { TrackKind::Overlay } else { TrackKind::Video };
                    tl.tracks.iter().position(|t| t.kind == want).or(Some(0))
                };
                match track_idx {
                    Some(ti) if tl.tracks[ti].locked => Err("Target track is locked".into()),
                    Some(ti) => {
                        tl.tracks[ti].clips.push(clip);
                        refs.insert("last_clip".into(), cid.clone());
                        if let Some(r) = out_ref {
                            refs.insert(r.into(), cid.clone());
                        }
                        Ok(format!("Added clip '{name}' ({cid}) at {start_us}us"))
                    }
                    None => Err("No track available for clip".into()),
                }
            }
            "split_clip" => {
                let split_us = op_i64(op, "time_us").or_else(|| op_i64(op, "timeUs")).unwrap_or(0);
                match resolve_target_clip_id(op_clip_id(op), &tl, &mut refs).and_then(|cid| split_clip(&mut tl, &cid, split_us)) {
                    Ok((left_id, right_id)) => {
                        refs.insert("last_clip".into(), right_id.clone());
                        if let Some(r) = out_ref {
                            refs.insert(r.into(), right_id.clone());
                            refs.insert(format!("{r}_left"), left_id.clone());
                        }
                        Ok(format!("Split clip at {split_us}us -> left={left_id}, right={right_id}"))
                    }
                    Err(e) => Err(e),
                }
            }
            "trim_clip" => {
                let start_us = op_i64(op, "start_us")
                    .or_else(|| op_i64(op, "startUs"))
                    .or_else(|| op_i64(op, "time_us"))
                    .or_else(|| op_i64(op, "timeUs"))
                    .unwrap_or(0);
                let dur_us = op_i64(op, "duration_us")
                    .or_else(|| op_i64(op, "durationUs"))
                    .unwrap_or(1_000_000);
                let ripple = op.get("ripple").and_then(|v| v.as_bool()).unwrap_or(false);
                resolve_target_clip_id(op_clip_id(op), &tl, &mut refs)
                    .and_then(|cid| trim_clip(&mut tl, &cid, start_us, dur_us, ripple))
                    .map(|_| format!("Trimmed clip to start={start_us}us, dur={dur_us}us"))
            }
            "move_clip" => {
                let new_start = op_i64(op, "start_us")
                    .or_else(|| op_i64(op, "startUs"))
                    .or_else(|| op_i64(op, "time_us"))
                    .or_else(|| op_i64(op, "timeUs"))
                    .unwrap_or(0)
                    .max(0);
                resolve_target_clip_id(op_clip_id(op), &tl, &mut refs).and_then(|cid| {
                    for tr in &mut tl.tracks {
                        if let Some(c) = tr.clips.iter_mut().find(|x| x.id == cid) {
                            if tr.locked {
                                return Err(format!("Track '{}' is locked", tr.name));
                            }
                            c.start_us = new_start;
                            return Ok(format!("Moved clip {cid} to {new_start}us"));
                        }
                    }
                    Err(format!("Clip '{cid}' not found"))
                })
            }
            "duplicate_clip" => {
                let raw_cid = op_clip_id(op).unwrap_or("");
                resolve_ref(raw_cid, &refs).and_then(|cid| {
                    for tr in &mut tl.tracks {
                        if let Some(c) = tr.clips.iter().find(|x| x.id == cid).cloned() {
                            if tr.locked {
                                return Err(format!("Track '{}' is locked", tr.name));
                            }
                            let mut dup = c;
                            dup.id = uuid::Uuid::new_v4().to_string();
                            dup.start_us = dup.end_us();
                            let new_id = dup.id.clone();
                            tr.clips.push(dup);
                            refs.insert("last_clip".into(), new_id.clone());
                            if let Some(r) = out_ref {
                                refs.insert(r.into(), new_id.clone());
                            }
                            return Ok(format!("Duplicated clip -> {new_id}"));
                        }
                    }
                    Err(format!("Clip '{cid}' not found"))
                })
            }
            "delete_clip" => {
                let raw_cid = op_clip_id(op).unwrap_or("");
                resolve_ref(raw_cid, &refs).and_then(|cid| {
                    for tr in &mut tl.tracks {
                        if let Some(pos) = tr.clips.iter().position(|x| x.id == cid) {
                            if tr.locked {
                                return Err("Track is locked".into());
                            }
                            tr.clips.remove(pos);
                            return Ok(format!("Deleted clip {cid}"));
                        }
                    }
                    Err(format!("Clip '{cid}' not found"))
                })
            }
            "ripple_delete" => {
                let raw_cid = op_clip_id(op).unwrap_or("");
                resolve_ref(raw_cid, &refs)
                    .and_then(|cid| ripple_delete_clip(&mut tl, &cid))
                    .map(|_| format!("Ripple-deleted clip {raw_cid}"))
            }
            "set_pan" | "set_fade" | "apply_equalizer" | "apply_compressor" | "reduce_noise"
            | "enhance_voice" | "adjust_pitch" => {
                resolve_target_clip_id(op_clip_id(op), &tl, &mut refs).and_then(|cid| {
                    let clip = editable_clip(&mut tl, &cid)?;
                    appearance::audio_settings(clip, op_type, op)?;
                    Ok(format!("{op_type} on {cid}"))
                })
            }
            "set_volume" => {
                let vol = if let Some(db_val) = op_f64(op, "gain_db").or_else(|| op_f64(op, "gainDb")) {
                    10.0_f64.powf(db_val / 20.0).clamp(0.0, 4.0)
                } else {
                    op_f64(op, "volume").unwrap_or(1.0).clamp(0.0, 4.0)
                };
                resolve_target_clip_id(op_clip_id(op), &tl, &mut refs).and_then(|cid| {
                    editable_clip(&mut tl, &cid)?.audio.volume = vol;
                    Ok(format!("Set volume of {cid} to {vol:.2}"))
                })
            }
            "normalize_audio" => {
                let target = op_f64(op, "target_lufs").unwrap_or(-14.0).clamp(-30.0, -5.0);
                if let Some(raw_id) = op_clip_id(op) {
                    resolve_ref(raw_id, &refs).and_then(|id| {
                        editable_clip(&mut tl, &id)?.audio.normalize_lufs = Some(target);
                        Ok(format!("Set normalization target of {id} to {target:.1} LUFS"))
                    })
                } else {
                    let mut count = 0usize;
                    for tr in &mut tl.tracks {
                        if !tr.locked && matches!(tr.kind, TrackKind::Audio | TrackKind::Video) {
                            for c in &mut tr.clips {
                                c.audio.normalize_lufs = Some(target);
                                count += 1;
                            }
                        }
                    }
                    Ok(format!("Set normalization on {count} clip(s) to {target:.1} LUFS"))
                }
            }
            "set_transform" => {
                resolve_target_clip_id(op_clip_id(op), &tl, &mut refs).and_then(|cid| {
                    editable_clip(&mut tl, &cid).map(|c| {
                        if let Some(v) = op_f64(op, "x") { c.transform.x = v; }
                        if let Some(v) = op_f64(op, "y") { c.transform.y = v; }
                        if let Some(v) = op_f64(op, "scale") { c.transform.scale_x = v; c.transform.scale_y = v; }
                        if let Some(v) = op_f64(op, "scale_x").or_else(|| op_f64(op, "scaleX")) { c.transform.scale_x = v; }
                        if let Some(v) = op_f64(op, "scale_y").or_else(|| op_f64(op, "scaleY")) { c.transform.scale_y = v; }
                        if let Some(v) = op_f64(op, "rotation_deg").or_else(|| op_f64(op, "rotationDeg")) { c.transform.rotation_deg = v; }
                        if let Some(v) = op_f64(op, "anchor_x").or_else(|| op_f64(op, "anchorX")) { c.transform.anchor_x = v; }
                        if let Some(v) = op_f64(op, "anchor_y").or_else(|| op_f64(op, "anchorY")) { c.transform.anchor_y = v; }
                        format!("Updated transform on {cid}")
                    })
                })
            }
            "crop" => {
                resolve_target_clip_id(op_clip_id(op), &tl, &mut refs).and_then(|cid| {
                    let clip = editable_clip(&mut tl, &cid)?;
                    for (key, dest) in [
                        ("top", &mut clip.crop.top),
                        ("bottom", &mut clip.crop.bottom),
                        ("left", &mut clip.crop.left),
                        ("right", &mut clip.crop.right),
                    ] {
                        if let Some(v) = op_f64(op, key) {
                            if !(0.0..=0.45).contains(&v) {
                                return Err(format!("crop.{key} must be between 0 and 0.45"));
                            }
                            *dest = v;
                        }
                    }
                    Ok(format!("Updated crop on {cid}"))
                })
            }
            "freeze_frame" | "reverse_clip" => {
                resolve_target_clip_id(op_clip_id(op), &tl, &mut refs).and_then(|cid| {
                    let clip = editable_clip(&mut tl, &cid)?;
                    if op_type == "reverse_clip" {
                        clip.reverse = op.get("enabled").and_then(|v| v.as_bool()).unwrap_or(!clip.reverse);
                        Ok(format!("Set reverse={} on {cid}", clip.reverse))
                    } else {
                        let enabled = op.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true);
                        if enabled {
                            let at = op_i64(op, "time_us").or_else(|| op_i64(op, "freeze_us")).unwrap_or(0).max(0);
                            clip.freeze_frame_us = Some(at.min(clip.duration_us));
                            Ok(format!("Froze {cid} at {at}us"))
                        } else {
                            clip.freeze_frame_us = None;
                            Ok(format!("Removed freeze frame from {cid}"))
                        }
                    }
                })
            }
            "apply_lut" => {
                let lut_path = op_str(op, "lut_path").unwrap_or("").to_string();
                let intensity = op_f64(op, "lut_intensity").unwrap_or(1.0).clamp(0.0, 1.0);
                match crate::video_editor::color::validate_cube_lut(Path::new(&lut_path)) {
                    Err(e) => Err(format!("Invalid LUT: {e}")),
                    Ok(_) => {
                        let raw_cid = op_clip_id(op).map(|raw| resolve_ref(raw, &refs)).transpose();
                        match raw_cid {
                            Err(e) => Err(e),
                            Ok(only_clip) => {
                                let mut count = 0usize;
                                for tr in &mut tl.tracks {
                                    if tr.locked { continue; }
                                    for c in &mut tr.clips {
                                        if only_clip.as_deref().is_some_and(|id| id != c.id) { continue; }
                                        c.color.lut_path = Some(lut_path.clone());
                                        c.color.lut_intensity = intensity;
                                        count += 1;
                                    }
                                }
                                Ok(format!("Applied LUT to {count} clip(s) at intensity {intensity:.2}"))
                            }
                        }
                    }
                }
            }
            "set_text_style" | "update_text" => {
                resolve_target_clip_id(op_clip_id(op), &tl, &mut refs).and_then(|cid| {
                    let clip = editable_clip(&mut tl, &cid)?;
                    let Some(existing) = clip.text.take() else {
                        return Err(format!("Clip '{cid}' has no text style"));
                    };
                    let mut ts = existing;
                    if let Some(content) = op_str(op, "content").or_else(|| op_str(op, "text")) {
                        ts.content = content.chars().take(2000).collect();
                    }
                    if let Some(v) = op_str(op, "font_family").or_else(|| op_str(op, "fontFamily")) {
                        ts.font_family = v.chars().take(80).collect();
                    }
                    if let Some(v) = op_f64(op, "font_size").or_else(|| op_f64(op, "fontSize")) {
                        if !(8.0..=400.0).contains(&v) {
                            return Err("font_size must be between 8 and 400".into());
                        }
                        ts.font_size = v;
                    }
                    if let Some(v) = op_i64(op, "font_weight").or_else(|| op_i64(op, "fontWeight")) {
                        if !(100..=900).contains(&v) {
                            return Err("font_weight must be between 100 and 900".into());
                        }
                        ts.font_weight = v as u16;
                    }
                    if let Some(v) = op_str(op, "color") {
                        validate_hex_color(v, "color")?;
                        ts.color = v.to_string();
                    }
                    if let Some(v) = op_str(op, "align") {
                        if !matches!(v, "left" | "center" | "right") {
                            return Err("align must be left, center, or right".into());
                        }
                        ts.align = v.to_string();
                    }
                    if let Some(v) = op_f64(op, "letter_spacing").or_else(|| op_f64(op, "letterSpacing")) {
                        ts.letter_spacing = v.clamp(-10.0, 40.0);
                    }
                    if let Some(v) = op_f64(op, "line_height").or_else(|| op_f64(op, "lineHeight")) {
                        ts.line_height = v.clamp(0.6, 3.0);
                    }
                    if let Some(v) = op_f64(op, "stroke_width").or_else(|| op_f64(op, "strokeWidth")) {
                        ts.stroke_width = v.clamp(0.0, 12.0);
                    }
                    if let Some(v) = op_str(op, "background_color").or_else(|| op_str(op, "backgroundColor")) {
                        if v == "none" || v.is_empty() {
                            ts.background_color = None;
                        } else {
                            validate_hex_color(v, "background_color")?;
                            ts.background_color = Some(v.to_string());
                        }
                    }
                    if let Some(v) = op_f64(op, "background_opacity").or_else(|| op_f64(op, "backgroundOpacity")) {
                        ts.background_opacity = v.clamp(0.0, 1.0);
                    }
                    if let Some(v) = op_str(op, "animation_preset").or_else(|| op_str(op, "animationPreset")) {
                        if !matches!(v, "none" | "fade" | "typewriter" | "pop" | "bounce" | "slide" | "karaoke" | "wordByWord") {
                            return Err("Unsupported animation_preset".into());
                        }
                        ts.animation_preset = v.to_string();
                    }
                    if let Some(v) = op_f64(op, "x") {
                        clip.transform.x = v.clamp(-2.0, 2.0);
                    }
                    if let Some(v) = op_f64(op, "y") {
                        clip.transform.y = v.clamp(-2.0, 2.0);
                    }
                    clip.text = Some(ts);
                    clip.name = clip
                        .text
                        .as_ref()
                        .map(|t| t.content.chars().take(24).collect())
                        .unwrap_or_else(|| clip.name.clone());
                    Ok(format!("Updated text style on {cid}"))
                })
            }
            "update_subtitle" => {
                resolve_target_clip_id(op_clip_id(op), &tl, &mut refs).and_then(|cid| {
                    let clip = editable_clip(&mut tl, &cid)?;
                    if let Some(text) = op_str(op, "text").or_else(|| op_str(op, "content")) {
                        if let Some(cue) = clip.subtitles.first_mut() {
                            cue.text = text.chars().take(2000).collect();
                        } else {
                            clip.subtitles.push(SubtitleCue {
                                id: uuid::Uuid::new_v4().to_string(),
                                start_us: 0,
                                end_us: clip.duration_us,
                                text: text.chars().take(2000).collect(),
                                ..Default::default()
                            });
                        }
                    }
                    if let Some(cue_id) = op_str(op, "cue_id").or_else(|| op_str(op, "cueId")) {
                        let Some(cue) = clip.subtitles.iter_mut().find(|c| c.id == cue_id) else {
                            return Err(format!("Subtitle cue '{cue_id}' not found on {cid}"));
                        };
                        if let Some(text) = op_str(op, "cue_text") {
                            cue.text = text.chars().take(2000).collect();
                        }
                        if let Some(s) = op_i64(op, "cue_start_us") {
                            cue.start_us = s.clamp(0, clip.duration_us);
                        }
                        if let Some(e) = op_i64(op, "cue_end_us") {
                            cue.end_us = e.clamp(0, clip.duration_us);
                        }
                    }
                    if let Some(start) = op_i64(op, "start_us") {
                        if start < 0 { return Err("start_us must be >= 0".into()); }
                        clip.start_us = start;
                    }
                    if let Some(dur) = op_i64(op, "duration_us") {
                        if dur < 100_000 { return Err("duration_us must be >= 100000".into()); }
                        clip.duration_us = dur;
                    }
                    if let Some(v) = op_f64(op, "font_size").or_else(|| op_f64(op, "fontSize")) {
                        let ts = clip.text.get_or_insert_with(TextStyle::default);
                        ts.font_size = v.clamp(8.0, 400.0);
                    }
                    if let Some(v) = op_str(op, "color") {
                        validate_hex_color(v, "color")?;
                        let ts = clip.text.get_or_insert_with(TextStyle::default);
                        ts.color = v.to_string();
                    }
                    if let Some(v) = op_f64(op, "x") {
                        clip.transform.x = v.clamp(-2.0, 2.0);
                    }
                    if let Some(v) = op_f64(op, "y") {
                        clip.transform.y = v.clamp(-2.0, 2.0);
                    }
                    Ok(format!("Updated subtitle clip {cid}"))
                })
            }
            "set_opacity" => {
                let opacity = op_f64(op, "opacity").unwrap_or(1.0).clamp(0.0, 1.0);
                resolve_target_clip_id(op_clip_id(op), &tl, &mut refs).and_then(|cid| {
                    for tr in &mut tl.tracks {
                        if let Some(c) = tr.clips.iter_mut().find(|x| x.id == cid) {
                            c.opacity = opacity;
                            return Ok(format!("Set opacity of {cid} to {opacity:.2}"));
                        }
                    }
                    Err(format!("Clip '{cid}' not found"))
                })
            }
            "set_speed" => {
                let speed = op_f64(op, "speed").unwrap_or(1.0).clamp(0.1, 10.0);
                resolve_target_clip_id(op_clip_id(op), &tl, &mut refs).and_then(|cid| {
                    for tr in &mut tl.tracks {
                        if let Some(c) = tr.clips.iter_mut().find(|x| x.id == cid) {
                            c.speed = speed;
                            return Ok(format!("Set speed of {cid} to {speed:.2}x"));
                        }
                    }
                    Err(format!("Clip '{cid}' not found"))
                })
            }
            "add_effect" => {
                let eid = op_str(op, "effect_id").or_else(|| op_str(op, "effectId")).unwrap_or("vignette").to_string();
                if !EFFECT_CATALOG.iter().any(|e| e.id == eid) {
                    Err(format!("Unknown effect_id '{eid}'"))
                } else {
                    let intensity = op_f64(op, "intensity").unwrap_or(0.6).clamp(0.0, 1.0);
                    resolve_target_clip_id(op_clip_id(op), &tl, &mut refs).and_then(|cid| {
                        for tr in &mut tl.tracks {
                            if let Some(c) = tr.clips.iter_mut().find(|x| x.id == cid) {
                                let fx_id = uuid::Uuid::new_v4().to_string();
                                c.effects.push(ClipEffect {
                                    id: fx_id.clone(),
                                    effect_id: eid.clone(),
                                    enabled: true,
                                    intensity,
                                    params: BTreeMap::new(),
                                });
                                if let Some(r) = out_ref {
                                    refs.insert(r.into(), fx_id);
                                }
                                return Ok(format!("Added effect '{eid}' ({intensity:.2}) to {cid}"));
                            }
                        }
                        Err(format!("Clip '{cid}' not found"))
                    })
                }
            }
            "add_transition" => {
                let tid = op_str(op, "transition_id").or_else(|| op_str(op, "transitionId")).unwrap_or("crossDissolve").to_string();
                if !TRANSITION_CATALOG.iter().any(|t| t.id == tid) {
                    Err(format!("Unknown transition_id '{tid}'"))
                } else {
                    let dur = op_i64(op, "duration_us").or_else(|| op_i64(op, "durationUs")).unwrap_or(500_000).max(50_000);
                    let mut applied = 0usize;
                    if let Some(raw_cid) = op_clip_id(op) {
                        let cid = resolve_ref(raw_cid, &refs).unwrap_or_default();
                        for tr in &mut tl.tracks {
                            if let Some(c) = tr.clips.iter_mut().find(|x| x.id == cid) {
                                c.transition_in = Some(ClipTransition { transition_id: tid.clone(), duration_us: dur, params: BTreeMap::new() });
                                applied += 1;
                            }
                        }
                    } else {
                        for tr in &mut tl.tracks {
                            if tr.kind == TrackKind::Video {
                                for i in 1..tr.clips.len() {
                                    let safe = dur.min(tr.clips[i].duration_us / 3).min(tr.clips[i - 1].duration_us / 3);
                                    if safe >= 50_000 {
                                        tr.clips[i].transition_in = Some(ClipTransition { transition_id: tid.clone(), duration_us: safe, params: BTreeMap::new() });
                                        applied += 1;
                                    }
                                }
                            }
                        }
                    }
                    Ok(format!("Applied transition '{tid}' to {applied} clip boundary(s)"))
                }
            }
            "set_color_grading" | "apply_color_filter" => {
                let preset = op_str(op, "preset").or_else(|| op_str(op, "filter"));
                let contrast = op_f64(op, "contrast");
                let sat = op_f64(op, "saturation");
                let temp = op_f64(op, "temperature");
                let exp = op_f64(op, "exposure");
                let vig = op_f64(op, "vignette");
                let target_cid = op_clip_id(op).map(|raw| resolve_ref(raw, &refs)).transpose();
                match target_cid {
                    Err(e) => Err(e),
                    Ok(only_clip) => {
                        let preset_err = preset.and_then(|p_name| {
                            let mut probe = crate::video_editor::types::ClipColorGrade::default();
                            push_color_preset(p_name, &mut probe).err()
                        });
                        if let Some(e) = preset_err {
                            Err(e)
                        } else {
                            let mut count = 0usize;
                            for tr in &mut tl.tracks {
                                if matches!(tr.kind, TrackKind::Video | TrackKind::Overlay) {
                                    for c in &mut tr.clips {
                                        if only_clip.as_deref().is_some_and(|id| id != c.id) {
                                            continue;
                                        }
                                        if let Some(p_name) = preset {
                                            let _ = push_color_preset(p_name, &mut c.color);
                                        }
                                        if let Some(v) = contrast { c.color.contrast = v.clamp(-1.0, 1.0); }
                                        if let Some(v) = sat { c.color.saturation = v.clamp(0.0, 3.0); }
                                        if let Some(v) = temp { c.color.temperature = v.clamp(-1.0, 1.0); }
                                        if let Some(v) = exp { c.color.exposure = v.clamp(-2.0, 2.0); }
                                        if let Some(v) = vig { c.color.vignette = v.clamp(0.0, 1.0); }
                                        count += 1;
                                    }
                                }
                            }
                            Ok(format!(
                                "Applied color grading{} to {count} visual clip(s)",
                                preset.map(|p| format!(" preset '{p}'")).unwrap_or_default()
                            ))
                        }
                    }
                }
            }
            "apply_mask" | "update_mask" | "remove_mask" | "update_effect" | "remove_effect" | "apply_chroma_key" => {
                resolve_target_clip_id(op_clip_id(op), &tl, &mut refs).and_then(|cid| {
                    let clip = editable_clip(&mut tl, &cid)?;
                    let id = match op_type {
                        "apply_mask" | "update_mask" | "remove_mask" => appearance::edit_mask(clip, op_type, op)?,
                        "update_effect" | "remove_effect" => appearance::edit_effect(clip, op_type, op)?,
                        _ => {
                            appearance::chroma_key(clip, op)?;
                            return Ok(format!("Updated chroma key on {cid}"));
                        }
                    };
                    if let Some(alias) = out_ref {
                        refs.insert(alias.into(), id.clone());
                    }
                    Ok(format!("{op_type} {id} on {cid}"))
                })
            }
            "add_keyframe" | "update_keyframe" | "remove_keyframe" | "set_speed_curve" => {
                resolve_target_clip_id(op_clip_id(op), &tl, &mut refs).and_then(|cid| {
                    let clip = editable_clip(&mut tl, &cid)?;
                    if op_type == "set_speed_curve" {
                        animation::set_speed_curve(clip, op)?;
                        return Ok(format!("Updated speed curve on {cid}"));
                    }
                    let id = animation::edit_keyframe(clip, op_type, op)?;
                    if let Some(alias) = out_ref {
                        refs.insert(alias.into(), id.clone());
                    }
                    Ok(format!("{op_type} {id} on {cid}"))
                })
            }
            "add_text" => {
                let text = op_str(op, "text").unwrap_or("Tiêu đề").to_string();
                let start_us = op_i64(op, "time_us").unwrap_or(0).max(0);
                let dur_us = op_i64(op, "duration_us").unwrap_or(3_000_000).max(200_000);
                let anim = op_str(op, "animation").unwrap_or("pop").to_string();
                let cid = uuid::Uuid::new_v4().to_string();
                let mut clip = NleClip::new_basic(cid.clone(), text.chars().take(24).collect(), ClipKind::Text, None, start_us, dur_us);
                clip.text = Some(TextStyle { content: text.clone(), animation_preset: anim, ..TextStyle::default() });
                if let Some(tr) = tl.tracks.iter_mut().find(|t| t.kind == TrackKind::Text) {
                    tr.clips.push(clip);
                } else {
                    let tid = add_track(&mut tl, "Text".into(), TrackKind::Text);
                    if let Some(tr) = tl.tracks.iter_mut().find(|t| t.id == tid) { tr.clips.push(clip); }
                }
                if let Some(r) = out_ref {
                    refs.insert(r.into(), cid.clone());
                }
                refs.insert("last_clip".into(), cid.clone());
                Ok(format!("Added text clip '{text}' ({cid})"))
            }
            "add_subtitle" | "create_captions" => {
                let cues_input: Vec<(String, i64, i64)> = if let Some(arr) = op.get("cues").and_then(|v| v.as_array()) {
                    arr.iter()
                        .filter_map(|item| {
                            let text = item.get("text").and_then(|v| v.as_str())?.to_string();
                            let start = item.get("start_us").or_else(|| item.get("time_us")).and_then(|v| v.as_i64()).unwrap_or(0).max(0);
                            let dur = item.get("duration_us").and_then(|v| v.as_i64()).unwrap_or(2_500_000).max(200_000);
                            Some((text, start, dur))
                        })
                        .collect()
                } else {
                    vec![(
                        op_str(op, "text").unwrap_or("Phụ đề mới").to_string(),
                        op_i64(op, "time_us").or_else(|| op_i64(op, "start_us")).unwrap_or(0).max(0),
                        op_i64(op, "duration_us").unwrap_or(3_000_000).max(200_000),
                    )]
                };
                if cues_input.is_empty() {
                    Err("create_captions requires 'text' or a non-empty 'cues' array".into())
                } else {
                    let mut added_count = 0usize;
                    let mut last_cid = String::new();
                    for (text, start_us, dur_us) in cues_input {
                        let cid = uuid::Uuid::new_v4().to_string();
                        let mut clip = NleClip::new_basic(cid.clone(), "Subtitles".into(), ClipKind::Subtitle, None, start_us, dur_us);
                        clip.subtitles.push(SubtitleCue {
                            id: uuid::Uuid::new_v4().to_string(),
                            start_us: 0,
                            end_us: dur_us,
                            text,
                            ..Default::default()
                        });
                        if let Some(tr) = tl.tracks.iter_mut().find(|t| matches!(t.kind, TrackKind::Subtitle | TrackKind::Text)) {
                            tr.clips.push(clip);
                        } else {
                            let tid = add_track(&mut tl, "Subtitles".into(), TrackKind::Subtitle);
                            if let Some(tr) = tl.tracks.iter_mut().find(|t| t.id == tid) { tr.clips.push(clip); }
                        }
                        last_cid = cid;
                        added_count += 1;
                    }
                    refs.insert("last_clip".into(), last_cid.clone());
                    if let Some(r) = out_ref {
                        refs.insert(r.into(), last_cid);
                    }
                    Ok(format!("Added {added_count} caption cue(s)"))
                }
            }
            "export_video" => {
                let format = op_str(op, "format").unwrap_or("mp4");
                let resolution = op_str(op, "resolution").unwrap_or("1080p");
                let allowed_formats = ["mp4", "mov", "webm", "mkv", "gif", "mp3", "wav"];
                if !allowed_formats.contains(&format.to_ascii_lowercase().as_str()) {
                    Err(format!("Unsupported export format '{format}'. Allowed: {}", allowed_formats.join(", ")))
                } else {
                    destructive_reasons.push("export_video requires explicit export confirmation".into());
                    warnings.push("export_video validates parameters here; trigger final render from the Export dialog after confirmation.".into());
                    Ok(format!("Validated export request ({format}, {resolution})"))
                }
            }
            "add_marker" => {
                let time_us = op_i64(op, "time_us").unwrap_or(0).max(0);
                let label = op_str(op, "label").or_else(|| op_str(op, "text")).unwrap_or("Marker").to_string();
                let color = op_str(op, "color").unwrap_or("#C84435").to_string();
                let m = add_marker(&mut tl, time_us, label.clone(), color, op_str(op, "marker_type").unwrap_or("note").into());
                if let Some(r) = out_ref {
                    refs.insert(r.into(), m.id);
                }
                Ok(format!("Added marker '{label}' at {time_us}us"))
            }
            "group_clips" => {
                let ids: Vec<String> = op
                    .get("clip_ids")
                    .and_then(|v| v.as_array())
                    .map(|arr| arr.iter().filter_map(|v| v.as_str()).filter_map(|s| resolve_ref(s, &refs).ok()).collect())
                    .unwrap_or_default();
                if ids.len() < 2 {
                    Err("group_clips requires at least 2 clip_ids".into())
                } else {
                    tl.groups.push(ids.clone());
                    Ok(format!("Grouped {} clips", ids.len()))
                }
            }
            other => Err(format!("Unsupported transaction operation type: '{other}'")),
        };

        match res {
            Ok(line) => diff_lines.push(line),
            Err(e) => {
                if e.contains("not found") && e.contains("Clip") {
                    correction_hints.push(format!("Valid clip IDs on timeline: {}", sample_valid_clip_ids(&tl)));
                } else if e.contains("locked") {
                    correction_hints.push("Unlock the target track or choose an unlocked track before editing.".into());
                } else if e.contains("Split time") || e.contains("split") {
                    correction_hints.push("Split time_us must be strictly inside (clip.start_us, clip.start_us + clip.duration_us).".into());
                } else if e.contains("Unknown effect_id") {
                    let sample: Vec<&str> = EFFECT_CATALOG.iter().take(10).map(|fx| fx.id).collect();
                    correction_hints.push(format!("Sample valid effect_id values: {}", sample.join(", ")));
                } else if e.contains("Unknown transition_id") {
                    let sample: Vec<&str> = TRANSITION_CATALOG.iter().take(10).map(|tr| tr.id).collect();
                    correction_hints.push(format!("Sample valid transition_id values: {}", sample.join(", ")));
                } else if e.contains("Unsupported transaction operation") {
                    correction_hints.push("Core operations: split_clip, trim_clip, move_clip, add_text, add_transition, set_volume, create_captions, apply_color_filter, export_video, set_aspect_ratio, add_marker.".into());
                }
                errors.push(format!("Operation #{idx} ({op_type}): {e}"));
            }
        }
    }

    tl.recompute_duration();

    let requires_confirmation = match policy {
        NlePermissionPolicy::ReadOnly => true,
        NlePermissionPolicy::ConfirmBeforeApply => true,
        NlePermissionPolicy::AllowRoutine | NlePermissionPolicy::SessionAuto => !destructive_reasons.is_empty(),
    };
    if requires_confirmation && !confirmed {
        warnings.push("User confirmation required before committing this transaction".into());
    }

    let summary = if tx.description.trim().is_empty() {
        format!("{} operation(s)", tx.operations.len())
    } else {
        tx.description.clone()
    };

    (
        tl,
        TransactionPreview {
            valid: errors.is_empty(),
            base_revision: tx.base_revision,
            current_revision: project.revision,
            expected_next_revision: project.revision + 1,
            summary,
            diff_lines,
            requires_confirmation,
            destructive_reasons,
            warnings,
            errors,
            correction_hints,
            resolved_refs: refs,
        },
    )
}

pub fn preview_transaction(
    db: &NleDatabase,
    tx: &EditorTransaction,
    policy: NlePermissionPolicy,
) -> AppResult<TransactionPreview> {
    let project = db
        .get_project(&tx.project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{}' not found", tx.project_id)))?;
    let (_, preview) = execute_operations_on_clone(&project, tx, policy, false, Some(db));
    Ok(preview)
}

pub fn commit_transaction(
    db: &NleDatabase,
    tx: &EditorTransaction,
    policy: NlePermissionPolicy,
    confirmed: bool,
) -> AppResult<TransactionCommitResult> {
    let project = db
        .get_project(&tx.project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{}' not found", tx.project_id)))?;
    let (next_tl, preview) = execute_operations_on_clone(&project, tx, policy, confirmed, Some(db));

    if !preview.valid {
        return Err(AppError::Validation(preview.errors.join("; ")));
    }
    if preview.requires_confirmation && !confirmed {
        return Err(AppError::PermissionDenied(
            "Explicit user confirmation required to apply this transaction".into(),
        ));
    }

    // Automatic pre-edit checkpoint so any AI edit can be rolled back cleanly
    let cp_label = format!("Before AI: {}", preview.summary.chars().take(48).collect::<String>());
    let checkpoint = db.create_checkpoint(&project.id, &cp_label, "ai_pre_edit").ok();
    let saved = db.save_at_revision(&project.id, None, next_tl, false, Some(tx.base_revision))?;

    Ok(TransactionCommitResult {
        project: saved,
        checkpoint,
        applied_count: tx.operations.len(),
        resolved_refs: preview.resolved_refs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video_editor::security::NlePaths;
    use crate::video_editor::types::RationalFps;

    #[test]
    fn resolves_refs_enforces_revision_and_rolls_back_on_error() {
        let tmp = std::env::temp_dir().join(format!("fb_tx_{}", uuid::Uuid::new_v4()));
        let paths = NlePaths::from_roots(tmp.join("data"), tmp.join("cache")).unwrap();
        let db = NleDatabase::open(paths).unwrap();

        let mut tl = NleTimeline::default_for_resolution(1920, 1080, RationalFps::default(), "16:9");
        let c1 = NleClip::new_basic("clip-1".into(), "Intro".into(), ClipKind::Video, None, 0, 5_000_000);
        let a1 = NleClip::new_basic("music-1".into(), "BGM".into(), ClipKind::Audio, None, 0, 5_000_000);
        tl.tracks[2].clips.push(c1);
        tl.tracks[3].clips.push(a1);
        let p = db.create_project("TX Test", tl).unwrap();
        assert_eq!(p.revision, 1);

        // Stale base_revision must be rejected
        let stale = EditorTransaction {
            schema_version: "1.0".into(),
            project_id: p.id.clone(),
            base_revision: 99,
            description: "stale".into(),
            idempotency_key: None,
            operations: vec![serde_json::json!({ "type": "set_aspect_ratio", "ratio": "9:16" })],
        };
        assert!(!preview_transaction(&db, &stale, NlePermissionPolicy::AllowRoutine).unwrap().valid);

        // Valid transaction chaining $ref:tail from split_clip -> ripple_delete
        let tx = EditorTransaction {
            schema_version: "1.0".into(),
            project_id: p.id.clone(),
            base_revision: 1,
            description: "Make vertical short".into(),
            idempotency_key: None,
            operations: vec![
                serde_json::json!({ "type": "set_aspect_ratio", "ratio": "9:16" }),
                serde_json::json!({ "type": "split_clip", "clip_id": "clip-1", "time_us": 2_500_000, "output_ref": "tail" }),
                serde_json::json!({ "type": "ripple_delete", "clip_id": "$ref:tail" }),
                serde_json::json!({ "type": "set_volume", "clip_id": "music-1", "gain_db": -6.0 }),
            ],
        };
        // Without confirmation on destructive op, AllowRoutine rejects
        assert!(commit_transaction(&db, &tx, NlePermissionPolicy::AllowRoutine, false).is_err());

        // With confirmation, commits atomically and bumps revision + creates checkpoint
        let res = commit_transaction(&db, &tx, NlePermissionPolicy::AllowRoutine, true).unwrap();
        assert_eq!(res.project.revision, 2);
        assert_eq!(res.project.timeline.aspect_preset, "9:16");
        assert_eq!(res.project.timeline.tracks[2].clips.len(), 1);
        assert!(res.checkpoint.is_some());

        // Restore checkpoint rolls timeline back cleanly to rev 1 snapshot (as new rev 3)
        let restored = db.restore_checkpoint(&p.id, &res.checkpoint.unwrap().id).unwrap();
        assert_eq!(restored.timeline.aspect_preset, "16:9");
        assert_eq!(restored.revision, 3);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn add_clip_infers_clip_kind_from_registered_asset_when_omitted() {
        let tmp = std::env::temp_dir().join(format!("fb_tx_kind_{}", uuid::Uuid::new_v4()));
        let paths = NlePaths::from_roots(tmp.join("data"), tmp.join("cache")).unwrap();
        let db = NleDatabase::open(paths).unwrap();
        let tl = NleTimeline::default_for_resolution(1920, 1080, RationalFps::default(), "16:9");
        let p = db.create_project("TX Kind Test", tl).unwrap();
        let audio_asset = crate::video_editor::types::NleMediaAsset {
            id: "aud-1".into(),
            project_id: p.id.clone(),
            name: "voice.wav".into(),
            source_path: tmp.join("voice.wav").to_string_lossy().into_owned(),
            managed_copy: false,
            kind: "audio".into(),
            duration_us: 2_000_000,
            width: None,
            height: None,
            fps_num: None,
            fps_den: None,
            video_codec: None,
            audio_codec: Some("pcm_s16le".into()),
            sample_rate: Some(24_000),
            channels: Some(1),
            file_size: 1024,
            proxy_path: None,
            thumbnail_path: None,
            waveform_path: None,
            folder: String::new(),
            tags: vec![],
            missing: false,
            created_at: chrono::Utc::now().to_rfc3339(),
        };
        db.upsert_asset(&audio_asset).unwrap();
        let tx = EditorTransaction {
            schema_version: "1.0".into(),
            project_id: p.id.clone(),
            base_revision: 1,
            description: "Add audio clip without explicit kind".into(),
            idempotency_key: None,
            operations: vec![serde_json::json!({
                "type": "add_clip",
                "asset_id": "aud-1",
                "start_us": 0,
                "duration_us": 2_000_000,
                "name": "Voice"
            })],
        };
        let res = commit_transaction(&db, &tx, NlePermissionPolicy::AllowRoutine, true).unwrap();
        let audio_track = res.project.timeline.tracks.iter().find(|t| t.kind == TrackKind::Audio).unwrap();
        assert_eq!(audio_track.clips.len(), 1);
        assert_eq!(audio_track.clips[0].kind, ClipKind::Audio);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
