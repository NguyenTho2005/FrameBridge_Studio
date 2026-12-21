//! Universal Editor Tool API (`editor.*`) — machine-readable capability catalog
//! and validated dispatcher shared across Tauri IPC, CLI bridge, and stdio MCP server.
use crate::error::{AppError, AppResult};
use crate::video_editor::ai::detect_scene_cuts;
use crate::video_editor::audio::{detect_beats, detect_silence};
use crate::video_editor::effects::EFFECT_CATALOG;
use crate::video_editor::export::probe_capabilities;
use crate::video_editor::media::read_waveform_peaks;
use crate::video_editor::storage::NleDatabase;
use crate::video_editor::transactions::{commit_transaction, preview_transaction, EditorTransaction};
use crate::video_editor::transitions::TRANSITION_CATALOG;
use crate::video_editor::types::{NlePermissionPolicy, NleTimeline, RationalFps};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDefinition {
    pub name: String,
    pub version: String,
    pub category: String,
    pub description: String,
    pub input_schema: serde_json::Value,
    pub output_schema: serde_json::Value,
    pub permission: String, // "read" | "write" | "destructive" | "export"
    pub available: bool,
    pub availability_note: String,
    pub resource_tier: String, // "light" | "medium" | "heavy"
    pub cancellable: bool,
    pub error_codes: Vec<String>,
}

fn def(
    name: &str,
    category: &str,
    description: &str,
    permission: &str,
    available: bool,
    availability_note: &str,
    resource_tier: &str,
    cancellable: bool,
    input_schema: serde_json::Value,
) -> ToolDefinition {
    ToolDefinition {
        name: name.into(),
        version: "1.0".into(),
        category: category.into(),
        description: description.into(),
        input_schema,
        output_schema: json!({ "type": "object" }),
        permission: permission.into(),
        available,
        availability_note: availability_note.into(),
        resource_tier: resource_tier.into(),
        cancellable,
        error_codes: vec!["NOT_FOUND".into(), "VALIDATION_FAILED".into(), "PERMISSION_DENIED".into(), "REVISION_CONFLICT".into(), "UNAVAILABLE".into()],
    }
}

fn unavailable_tool(name: &str) -> Option<&'static str> {
    match name {
        "editor.generate_captions" | "editor.remove_background" | "editor.upscale_video"
        | "editor.generate_voiceover" | "editor.track_object" | "editor.translate_captions" =>
            Some("No provider invocation is connected to this tool"),
        "editor.export_video" | "editor.cancel_job" =>
            Some("Use the native Export dialog for render queue operations"),
        "editor.get_preview_frame" | "editor.render_preview" =>
            Some("The interactive preview runs in the native workspace"),
        "editor.get_selected_clips" | "editor.save_project" | "editor.import_media"
        | "editor.link_audio_video" | "editor.perform_ducking"
        | "editor.sync_to_beats" | "editor.import_subtitles" | "editor.apply_caption_style"
        | "editor.auto_reframe" | "editor.analyze_media" | "editor.redo" =>
            Some("No implementation is connected to this tool"),
        _ => None,
    }
}

fn runtime_unavailable(name: &str) -> Option<&'static str> {
    if matches!(name, "editor.detect_beats" | "editor.detect_silence" | "editor.detect_scenes")
        && crate::paths::resolve_executable("ffmpeg").is_none()
    {
        return Some("FFmpeg is required");
    }
    None
}

pub fn list_tool_definitions(_db: &NleDatabase) -> Vec<ToolDefinition> {
    let obj = |props: serde_json::Value| json!({ "type": "object", "properties": props });
    let pid = json!({ "project_id": { "type": "string" } });

    let mut tools = vec![
        // Read-only (17)
        def("editor.get_project", "read", "Get project metadata, revision, and settings", "read", true, "ready", "light", false, obj(pid.clone())),
        def("editor.get_capabilities", "read", "Inspect FFmpeg encoders, hardware acceleration, filters, and AI model status", "read", true, "ready", "light", false, obj(json!({}))),
        def("editor.get_capability_registry", "read", "Return versioned machine-readable registry of operations, formats, effects, transitions, AI models, and permissions", "read", true, "ready", "light", false, obj(json!({}))),
        def("editor.get_editor_skill", "read", "Return auto-generated Video Editor skill derived from the live Tool API (minimal | contextual | full)", "read", true, "ready", "light", false, obj(json!({ "tier": { "type": "string" }, "prompt_hint": { "type": "string" } }))),
        def("editor.get_timeline", "read", "Return full integer-microsecond timeline JSON", "read", true, "ready", "light", false, obj(pid.clone())),
        def("editor.get_tracks", "read", "List all timeline tracks and flags", "read", true, "ready", "light", false, obj(pid.clone())),
        def("editor.get_selected_clips", "read", "Get currently selected clip metadata", "read", true, "ready", "light", false, obj(pid.clone())),
        def("editor.list_media", "read", "List registered media assets in project bin", "read", true, "ready", "light", false, obj(pid.clone())),
        def("editor.get_media_metadata", "read", "Return metadata for a specific media asset", "read", true, "ready", "light", false, obj(json!({ "asset_id": { "type": "string" } }))),
        def("editor.get_clip", "read", "Return details of a single timeline clip", "read", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "clip_id": { "type": "string" } }))),
        def("editor.get_transcript", "read", "Extract subtitle cues and timestamps on timeline", "read", true, "ready", "light", false, obj(pid.clone())),
        def("editor.get_audio_peaks", "read", "Return cached audio waveform peak array", "read", true, "ready", "light", false, obj(json!({ "asset_id": { "type": "string" } }))),
        def("editor.get_scene_boundaries", "read", "Return scene cut markers on timeline", "read", true, "ready", "light", false, obj(pid.clone())),
        def("editor.get_keyframes", "read", "List keyframes on a clip", "read", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "clip_id": { "type": "string" } }))),
        def("editor.list_effects", "read", "List all 33 original effects and categories", "read", true, "ready", "light", false, obj(json!({}))),
        def("editor.list_transitions", "read", "List all 15 transitions and default durations", "read", true, "ready", "light", false, obj(json!({}))),
        def("editor.get_preview_frame", "read", "Report preview frame metadata at timestamp", "read", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "time_us": { "type": "integer" } }))),
        def("editor.get_render_settings", "read", "List supported export containers and codecs", "read", true, "ready", "light", false, obj(json!({}))),
        def("editor.get_job_status", "read", "List render job status entries", "read", true, "ready", "light", false, obj(pid.clone())),

        // Project (5)
        def("editor.create_project", "project", "Create a new isolated NLE project", "write", true, "ready", "light", false, obj(json!({ "name": { "type": "string" }, "aspect": { "type": "string" } }))),
        def("editor.save_project", "project", "Save project and increment revision", "write", true, "ready", "light", false, obj(pid.clone())),
        def("editor.set_project_settings", "project", "Update canvas dimensions or background color", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "width": { "type": "integer" }, "height": { "type": "integer" } }))),
        def("editor.set_aspect_ratio", "project", "Change canvas aspect ratio (16:9, 9:16, 1:1, 4:5, 4:3)", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "ratio": { "type": "string" } }))),
        def("editor.import_media", "project", "Import local media file into project bin", "write", true, "ready", "medium", false, obj(json!({ "project_id": { "type": "string" }, "path": { "type": "string" } }))),

        // Timeline (12)
        def("editor.add_track", "timeline", "Add a new track", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "name": { "type": "string" }, "kind": { "type": "string" } }))),
        def("editor.remove_track", "timeline", "Remove a track and its clips", "destructive", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "track_id": { "type": "string" } }))),
        def("editor.add_clip", "timeline", "Place a clip onto a track", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "name": { "type": "string" }, "start_us": { "type": "integer" }, "duration_us": { "type": "integer" } }))),
        def("editor.move_clip", "timeline", "Move a clip to a new start timestamp", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "clip_id": { "type": "string" }, "time_us": { "type": "integer" } }))),
        def("editor.split_clip", "timeline", "Split a clip at an exact integer microsecond timestamp", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "clip_id": { "type": "string" }, "time_us": { "type": "integer" } }))),
        def("editor.trim_clip", "timeline", "Trim start/duration of a clip", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "clip_id": { "type": "string" }, "time_us": { "type": "integer" }, "duration_us": { "type": "integer" } }))),
        def("editor.delete_clip", "timeline", "Delete a clip from timeline", "destructive", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "clip_id": { "type": "string" } }))),
        def("editor.duplicate_clip", "timeline", "Duplicate a clip immediately after itself", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "clip_id": { "type": "string" } }))),
        def("editor.ripple_delete", "timeline", "Delete a clip and close the gap", "destructive", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "clip_id": { "type": "string" } }))),
        def("editor.group_clips", "timeline", "Group multiple clip IDs", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "clip_ids": { "type": "array" } }))),
        def("editor.link_audio_video", "timeline", "Link audio and video clip IDs", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "clip_id": { "type": "string" } }))),
        def("editor.add_marker", "timeline", "Add a timeline marker", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "time_us": { "type": "integer" }, "label": { "type": "string" } }))),

        // Video (9)
        def("editor.set_transform", "video", "Set clip position, scale, and rotation", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "clip_id": { "type": "string" }, "x": { "type": "number" }, "y": { "type": "number" }, "scale": { "type": "number" } }))),
        def("editor.crop", "video", "Crop clip edges", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "clip_id": { "type": "string" } }))),
        def("editor.set_opacity", "video", "Set clip opacity (0..1)", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "clip_id": { "type": "string" }, "opacity": { "type": "number" } }))),
        def("editor.set_speed", "video", "Set constant playback speed (0.1..10)", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "clip_id": { "type": "string" }, "speed": { "type": "number" } }))),
        def("editor.set_speed_curve", "speed", "Replace clip-relative speed points (strictly increasing positions); affects timeline, preview and forward video export. Ramped clip audio cannot be exported.", "write", true, "timeline, preview, and forward video export without ramped clip audio", "light", false, json!({"type":"object","required":["project_id","clip_id","points"],"properties":{"project_id":{"type":"string"},"clip_id":{"type":"string"},"points":{"type":"array","maxItems":128,"items":{"type":"object","required":["position","speed"],"properties":{"position":{"type":"number","minimum":0,"maximum":1},"speed":{"type":"number","minimum":0.1,"maximum":10}}}}}})),
        def("editor.freeze_frame", "video", "Freeze clip at relative offset", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "clip_id": { "type": "string" } }))),
        def("editor.reverse_clip", "video", "Toggle reverse playback on clip", "write", true, "ready", "medium", false, obj(json!({ "project_id": { "type": "string" }, "clip_id": { "type": "string" } }))),
        def("editor.apply_mask", "mask", "Add a rectangle, ellipse, or linear mask in normalized clip coordinates.", "write", true, "shape support; preview/render parity varies", "light", false, mask_schema(false)),
        def("editor.update_mask", "mask", "Update a mask by ID while preserving omitted properties.", "write", true, "shape support; preview/render parity varies", "light", false, mask_schema(true)),
        def("editor.remove_mask", "mask", "Remove one mask by ID.", "write", true, "ready", "light", false, json!({"type":"object","required":["project_id","clip_id","mask_id"],"properties":{"project_id":{"type":"string"},"clip_id":{"type":"string"},"mask_id":{"type":"string"}}})),
        def("editor.apply_chroma_key", "mask", "Configure clip chroma key and spill suppression.", "write", true, "preview and FFmpeg implementations; parity unverified", "light", false, obj(json!({"project_id":{"type":"string"},"clip_id":{"type":"string"},"color_hex":{"type":"string","pattern":"^#[A-Fa-f0-9]{6}$"},"tolerance":{"type":"number","minimum":0.01,"maximum":0.9},"softness":{"type":"number","minimum":0,"maximum":0.6},"spill_suppression":{"type":"number","minimum":0,"maximum":1},"enabled":{"type":"boolean"}}))),

        // Effects & Color (8)
        def("editor.add_effect", "effect", "Stack an original effect on a clip", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "clip_id": { "type": "string" }, "effect_id": { "type": "string" }, "intensity": { "type": "number" } }))),
        def("editor.update_effect", "effect", "Change an effect instance's intensity, enabled flag or position in the stack.", "write", true, "editable parameters; filter coverage varies by effect", "light", false, json!({"type":"object","required":["project_id","clip_id","effect_instance_id"],"properties":{"project_id":{"type":"string"},"clip_id":{"type":"string"},"effect_instance_id":{"type":"string"},"intensity":{"type":"number","minimum":0,"maximum":1},"enabled":{"type":"boolean"},"index":{"type":"integer","minimum":0}}})),
        def("editor.remove_effect", "effect", "Remove an effect instance by its ID.", "write", true, "ready", "light", false, json!({"type":"object","required":["project_id","clip_id","effect_instance_id"],"properties":{"project_id":{"type":"string"},"clip_id":{"type":"string"},"effect_instance_id":{"type":"string"}}})),
        def("editor.add_transition", "effect", "Add transition between adjacent video clips", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "transition_id": { "type": "string" }, "duration_us": { "type": "integer" } }))),
        def("editor.set_color_grading", "effect", "Apply color grading values to visual clips", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "contrast": { "type": "number" }, "saturation": { "type": "number" }, "temperature": { "type": "number" } }))),
        def("editor.apply_color_filter", "effect", "Apply named color filter preset (cinematic, warm, cool, bw, vintage, vibrant) with optional overrides", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "preset": { "type": "string" }, "clip_id": { "type": "string" } }))),
        def("editor.apply_lut", "effect", "Validate and attach a .cube 3D LUT", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "lut_path": { "type": "string" } }))),
        def("editor.add_keyframe", "animation", "Add a clip-relative property keyframe. X and Y are normalized canvas offsets (positive right and down, not pixels); scale is a multiplier; rotation is in degrees; opacity is 0–1. Easing applies to the following segment.", "write", true, "timeline and preview; export coverage varies by property", "light", false, keyframe_schema("add")),
        def("editor.update_keyframe", "animation", "Move a keyframe or update its value and easing, leaving omitted fields unchanged.", "write", true, "timeline and preview; export coverage varies by property", "light", false, keyframe_schema("update")),
        def("editor.remove_keyframe", "animation", "Remove a keyframe by its stable ID.", "write", true, "ready", "light", false, keyframe_schema("remove")),

        // Audio (10)
        def("editor.set_volume", "audio", "Set clip volume or gain_db", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "clip_id": { "type": "string" }, "gain_db": { "type": "number" } }))),
        def("editor.set_pan", "audio", "Set stereo pan, from -1 (left) to 1 (right).", "write", true, "timeline and local FFmpeg audio filters", "light", false, obj(json!({"project_id":{"type":"string"},"clip_id":{"type":"string"},"pan":{"type":"number","minimum":-1,"maximum":1}}))),
        def("editor.set_fade", "audio", "Set clip-relative fade lengths in integer microseconds.", "write", true, "timeline and local FFmpeg audio filters", "light", false, obj(json!({"project_id":{"type":"string"},"clip_id":{"type":"string"},"fade_in_us":{"type":"integer","minimum":0},"fade_out_us":{"type":"integer","minimum":0}}))),
        def("editor.normalize_audio", "audio", "Normalize clips to target LUFS", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "clip_id": { "type": "string" }, "target_lufs": { "type": "number" } }))),
        def("editor.apply_equalizer", "audio", "Set the three EQ bands in dB.", "write", true, "timeline and local FFmpeg audio filters", "light", false, obj(json!({"project_id":{"type":"string"},"clip_id":{"type":"string"},"low_db":{"type":"number","minimum":-18,"maximum":18},"mid_db":{"type":"number","minimum":-18,"maximum":18},"high_db":{"type":"number","minimum":-18,"maximum":18}}))),
        def("editor.apply_compressor", "audio", "Toggle the clip compressor with its fixed threshold and ratio.", "write", true, "timeline and local FFmpeg audio filters", "light", false, obj(json!({"project_id":{"type":"string"},"clip_id":{"type":"string"},"enabled":{"type":"boolean"}}))),
        def("editor.reduce_noise", "audio", "Set amount of local FFT-based audio denoising.", "write", true, "timeline and local FFmpeg audio filters", "light", false, obj(json!({"project_id":{"type":"string"},"clip_id":{"type":"string"},"amount":{"type":"number","minimum":0,"maximum":1}}))),
        def("editor.adjust_pitch", "audio", "Adjust pitch in semitones using FFmpeg filters.", "write", true, "timeline and local FFmpeg audio filters", "light", false, obj(json!({"project_id":{"type":"string"},"clip_id":{"type":"string"},"semitones":{"type":"number","minimum":-12,"maximum":12}}))),
        def("editor.perform_ducking", "audio", "Toggle audio ducking under speech", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "clip_id": { "type": "string" } }))),
        def("editor.detect_beats", "audio", "Detect beat/onset timestamps via PCM energy flux", "read", true, "ready (local FFmpeg/Rust)", "medium", false, obj(json!({ "asset_id": { "type": "string" } }))),
        def("editor.sync_to_beats", "audio", "Add beat markers onto timeline", "write", true, "ready", "medium", false, obj(json!({ "project_id": { "type": "string" }, "asset_id": { "type": "string" } }))),
        def("editor.detect_silence", "audio", "Detect silent segments via FFmpeg silencedetect", "read", true, "ready (local FFmpeg)", "medium", false, obj(json!({ "asset_id": { "type": "string" } }))),

        // Text & Captions (8)
        def("editor.add_text", "text", "Add Vietnamese Unicode styled text clip", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "text": { "type": "string" }, "time_us": { "type": "integer" }, "duration_us": { "type": "integer" } }))),
        def("editor.update_text", "text", "Update text content or style", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "clip_id": { "type": "string" } }))),
        def("editor.add_subtitle", "text", "Add subtitle cue clip", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "text": { "type": "string" }, "time_us": { "type": "integer" }, "duration_us": { "type": "integer" } }))),
        def("editor.create_captions", "text", "Create one or more Vietnamese/Unicode caption cues on the Subtitle track", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "text": { "type": "string" }, "cues": { "type": "array" } }))),
        def("editor.update_subtitle", "text", "Edit subtitle cue text or timing", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "clip_id": { "type": "string" } }))),
        def("editor.import_subtitles", "text", "Import SRT/VTT/ASS subtitle file", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "path": { "type": "string" } }))),
        def("editor.generate_captions", "text", "Auto-transcribe speech captions (requires Whisper)", "write", false, "Requires optional local Whisper/Faster-Whisper model", "heavy", true, obj(json!({ "asset_id": { "type": "string" } }))),
        def("editor.translate_captions", "text", "Translate captions via configured agent/model", "write", false, "Requires configured translation model or agent", "medium", true, obj(json!({ "project_id": { "type": "string" }, "target_lang": { "type": "string" } }))),
        def("editor.apply_caption_style", "text", "Apply font/box/animation preset to subtitle clips", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" } }))),

        // AI Processing (8)
        def("editor.detect_scenes", "ai", "Detect scene cuts via FFmpeg select filter", "read", true, "ready (local FFmpeg)", "medium", false, obj(json!({ "asset_id": { "type": "string" } }))),
        def("editor.remove_background", "ai", "Remove portrait background (requires RVM/MODNet)", "write", false, "Requires optional local RVM/MODNet model", "heavy", true, obj(json!({ "asset_id": { "type": "string" } }))),
        def("editor.track_object", "ai", "Track object motion path (requires OpenCV)", "read", false, "No tracking tool handler", "heavy", true, obj(json!({ "asset_id": { "type": "string" } }))),
        def("editor.enhance_voice", "audio", "Toggle the clip voice enhancement filter chain.", "write", true, "timeline and local FFmpeg audio filters", "light", false, obj(json!({"project_id":{"type":"string"},"clip_id":{"type":"string"},"enabled":{"type":"boolean"}}))),
        def("editor.auto_reframe", "ai", "Reframe timeline to vertical 9:16 or requested ratio", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "ratio": { "type": "string" } }))),
        def("editor.upscale_video", "ai", "Upscale video (requires Real-ESRGAN)", "write", false, "Requires optional local Real-ESRGAN binary", "heavy", true, obj(json!({ "asset_id": { "type": "string" } }))),
        def("editor.generate_voiceover", "ai", "Synthesize local TTS (requires Piper/Kokoro)", "write", false, "Requires optional local Piper/Kokoro binary", "heavy", true, obj(json!({ "text": { "type": "string" } }))),
        def("editor.analyze_media", "ai", "Analyze media duration, codecs, loudness, and silence", "read", true, "ready (local FFmpeg)", "medium", false, obj(json!({ "asset_id": { "type": "string" } }))),

        // Workflow (10)
        def("editor.validate_plan", "workflow", "Validate a structured transaction without mutating state", "read", true, "ready", "light", false, obj(json!({ "transaction": { "type": "object" } }))),
        def("editor.preview_changes", "workflow", "Preview transaction diff and confirmation requirements", "read", true, "ready", "light", false, obj(json!({ "transaction": { "type": "object" } }))),
        def("editor.apply_transaction", "workflow", "Commit validated atomic transaction with checkpoint", "write", true, "ready", "light", false, obj(json!({ "transaction": { "type": "object" }, "confirmed": { "type": "boolean" } }))),
        def("editor.undo", "workflow", "Restore latest pre-edit checkpoint", "write", true, "ready", "light", false, obj(pid.clone())),
        def("editor.redo", "workflow", "Re-apply undone checkpoint", "write", true, "ready", "light", false, obj(pid.clone())),
        def("editor.create_checkpoint", "workflow", "Snapshot current timeline revision as checkpoint", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "label": { "type": "string" } }))),
        def("editor.restore_checkpoint", "workflow", "Restore a named project checkpoint", "write", true, "ready", "light", false, obj(json!({ "project_id": { "type": "string" }, "checkpoint_id": { "type": "string" } }))),
        def("editor.render_preview", "workflow", "Report preview readiness for current project", "read", true, "ready", "light", false, obj(pid.clone())),
        def("editor.export_video", "workflow", "Queue real FFmpeg export (confirmation required)", "export", true, "ready", "heavy", true, obj(json!({ "request": { "type": "object" } }))),
        def("editor.cancel_job", "workflow", "Cancel an active render job", "write", true, "ready", "light", false, obj(json!({ "job_id": { "type": "string" } }))),
    ];
    for tool in &mut tools {
        if let Some(reason) = unavailable_tool(&tool.name).or_else(|| runtime_unavailable(&tool.name)) {
            tool.available = false;
            tool.availability_note = reason.into();
        }
    }
    tools.extend(crate::video_editor::review::review_tool_definitions());
    tools
}

fn mask_schema(update: bool) -> serde_json::Value {
    let mut schema = json!({"type":"object","required":["project_id","clip_id"],"properties":{
        "project_id":{"type":"string"},"clip_id":{"type":"string"},
        "shape":{"enum":["rectangle","ellipse","circle","linear"]},
        "x":{"type":"number","minimum":0,"maximum":1},"y":{"type":"number","minimum":0,"maximum":1},
        "width":{"type":"number","minimum":0.02,"maximum":2},"height":{"type":"number","minimum":0.02,"maximum":2},
        "feather":{"type":"number","minimum":0,"maximum":1},"expansion":{"type":"number","minimum":-1,"maximum":1},
        "invert":{"type":"boolean"},"enabled":{"type":"boolean"}
    }});
    if update {
        schema["required"].as_array_mut().unwrap().push(json!("mask_id"));
        schema["properties"]["mask_id"] = json!({"type":"string"});
    }
    schema
}

fn keyframe_schema(action: &str) -> serde_json::Value {
    let mut schema = json!({"type":"object","properties":{"project_id":{"type":"string"},"clip_id":{"type":"string"}}});
    let mut required = vec!["project_id", "clip_id"];
    if action == "add" {
        schema["properties"]["property"] = json!({"enum":["x","y","positionX","positionY","scale","rotation","rotationDeg","opacity","volume"]});
        required.extend(["property", "time_us", "value"]);
    } else {
        schema["properties"]["keyframe_id"] = json!({"type":"string"});
        required.push("keyframe_id");
    }
    if action != "remove" {
        schema["properties"]["time_us"] = json!({"type":"integer","minimum":0});
        schema["properties"]["value"] = json!({"type":"number"});
        schema["properties"]["easing"] = json!({"enum":["linear","hold","easeIn","easeOut","easeInOut","bezier"]});
        schema["properties"]["bezier"] = json!({"type":"array","minItems":4,"maxItems":4,"items":{"type":"number"}});
    }
    schema["required"] = json!(required);
    schema
}

/// Executes a validated `editor.*` tool directly against `NleDatabase` and local media engines.
pub fn invoke_tool(db: &NleDatabase, name: &str, args: &serde_json::Value) -> AppResult<serde_json::Value> {
    if name.starts_with("review.") {
        return crate::video_editor::review::invoke_review_tool(db, name, args);
    }
    if let Some(reason) = unavailable_tool(name).or_else(|| runtime_unavailable(name)) {
        return Err(AppError::Unavailable(format!("TOOL_UNAVAILABLE: {name}: {reason}")));
    }
    let project_id = args.get("project_id").and_then(|v| v.as_str()).unwrap_or("");
    match name {
        "editor.get_capabilities" | "editor.get_render_settings" => Ok(serde_json::to_value(probe_capabilities())?),
        "editor.get_capability_registry" => {
            let reg = crate::video_editor::ai::capability_registry::build_capability_registry(
                db,
                NlePermissionPolicy::ConfirmBeforeApply,
            );
            Ok(serde_json::to_value(reg)?)
        }
        "editor.get_editor_skill" => {
            let tier_raw = args.get("tier").and_then(|v| v.as_str()).unwrap_or("minimal");
            let tier = crate::video_editor::ai::skill_generator::SkillTier::parse(tier_raw);
            let hint = args.get("prompt_hint").and_then(|v| v.as_str());
            let skill = crate::video_editor::ai::skill_generator::generate_editor_skill(
                db,
                tier,
                None,
                hint,
                NlePermissionPolicy::ConfirmBeforeApply,
            );
            Ok(serde_json::to_value(skill)?)
        }
        "editor.list_effects" => Ok(serde_json::to_value(EFFECT_CATALOG)?),
        "editor.list_transitions" => Ok(serde_json::to_value(TRANSITION_CATALOG)?),
        "editor.get_project" | "editor.get_timeline" => {
            let p = db.get_project(project_id)?.ok_or_else(|| AppError::NotFound("Project not found".into()))?;
            if name == "editor.get_timeline" { Ok(serde_json::to_value(p.timeline)?) } else { Ok(serde_json::to_value(p)?) }
        }
        "editor.get_tracks" => {
            let p = db.get_project(project_id)?.ok_or_else(|| AppError::NotFound("Project not found".into()))?;
            Ok(serde_json::to_value(p.timeline.tracks)?)
        }
        "editor.list_media" => Ok(serde_json::to_value(db.list_assets(project_id)?)?),
        "editor.get_media_metadata" => {
            let aid = args.get("asset_id").and_then(|v| v.as_str()).unwrap_or("");
            let a = db.get_asset(aid)?.ok_or_else(|| AppError::NotFound("Asset not found".into()))?;
            Ok(serde_json::to_value(a)?)
        }
        "editor.get_clip" | "editor.get_keyframes" => {
            let cid = args.get("clip_id").and_then(|v| v.as_str()).unwrap_or("");
            let p = db.get_project(project_id)?.ok_or_else(|| AppError::NotFound("Project not found".into()))?;
            let found = p.timeline.tracks.iter().flat_map(|t| t.clips.iter()).find(|c| c.id == cid)
                .ok_or_else(|| AppError::NotFound("Clip not found".into()))?;
            if name == "editor.get_keyframes" { Ok(serde_json::to_value(&found.keyframes)?) } else { Ok(serde_json::to_value(found)?) }
        }
        "editor.get_transcript" => {
            let p = db.get_project(project_id)?.ok_or_else(|| AppError::NotFound("Project not found".into()))?;
            let cues: Vec<_> = p.timeline.tracks.iter().flat_map(|t| t.clips.iter()).flat_map(|c| c.subtitles.clone()).collect();
            Ok(serde_json::to_value(cues)?)
        }
        "editor.get_scene_boundaries" => {
            let p = db.get_project(project_id)?.ok_or_else(|| AppError::NotFound("Project not found".into()))?;
            Ok(serde_json::to_value(p.timeline.markers)?)
        }
        "editor.get_audio_peaks" => {
            let aid = args.get("asset_id").and_then(|v| v.as_str()).unwrap_or("");
            let a = db.get_asset(aid)?.ok_or_else(|| AppError::NotFound("Asset not found".into()))?;
            let peaks = a.waveform_path.as_deref().map(|p| read_waveform_peaks(Path::new(p))).unwrap_or_default();
            Ok(json!({ "assetId": aid, "peaks": peaks }))
        }
        "editor.get_job_status" => Ok(serde_json::to_value(db.list_render_jobs((!project_id.is_empty()).then_some(project_id))?)?),
        "editor.create_project" => {
            let pname = args.get("name").and_then(|v| v.as_str()).unwrap_or("AI Created Project");
            let aspect = args.get("aspect").and_then(|v| v.as_str()).unwrap_or("16:9");
            let (w, h) = crate::video_editor::project::resolution_for_aspect(aspect);
            let tl = NleTimeline::default_for_resolution(w, h, RationalFps::default(), aspect);
            Ok(serde_json::to_value(db.create_project(pname, tl)?)?)
        }
        "editor.detect_silence" => {
            let aid = args.get("asset_id").and_then(|v| v.as_str()).unwrap_or("");
            let a = db.get_asset(aid)?.ok_or_else(|| AppError::NotFound("Asset not found".into()))?;
            Ok(serde_json::to_value(detect_silence(Path::new(&a.source_path), -32.0, 0.4)?)?)
        }
        "editor.detect_beats" => {
            let aid = args.get("asset_id").and_then(|v| v.as_str()).unwrap_or("");
            let a = db.get_asset(aid)?.ok_or_else(|| AppError::NotFound("Asset not found".into()))?;
            Ok(serde_json::to_value(detect_beats(Path::new(&a.source_path), 0.5)?)?)
        }
        "editor.detect_scenes" => {
            let aid = args.get("asset_id").and_then(|v| v.as_str()).unwrap_or("");
            let a = db.get_asset(aid)?.ok_or_else(|| AppError::NotFound("Asset not found".into()))?;
            Ok(serde_json::to_value(detect_scene_cuts(Path::new(&a.source_path), 0.35)?)?)
        }
        "editor.validate_plan" | "editor.preview_changes" => {
            let tx_val = args.get("transaction").cloned().unwrap_or(args.clone());
            let tx: EditorTransaction = serde_json::from_value(tx_val)?;
            Ok(serde_json::to_value(preview_transaction(db, &tx, NlePermissionPolicy::ConfirmBeforeApply)?)?)
        }
        "editor.apply_transaction" => {
            let tx_val = args.get("transaction").cloned().unwrap_or(args.clone());
            let tx: EditorTransaction = serde_json::from_value(tx_val)?;
            let confirmed = args.get("confirmed").and_then(|v| v.as_bool()).unwrap_or(false);
            Ok(serde_json::to_value(commit_transaction(db, &tx, NlePermissionPolicy::AllowRoutine, confirmed)?)?)
        }
        "editor.create_checkpoint" => {
            let label = args.get("label").and_then(|v| v.as_str()).unwrap_or("Manual checkpoint");
            Ok(serde_json::to_value(db.create_checkpoint(project_id, label, "manual")?)?)
        }
        "editor.restore_checkpoint" => {
            let cp_id = args.get("checkpoint_id").and_then(|v| v.as_str()).unwrap_or("");
            Ok(serde_json::to_value(db.restore_checkpoint(project_id, cp_id)?)?)
        }
        "editor.undo" => {
            let cps = db.list_checkpoints(project_id)?;
            let latest = cps.first().ok_or_else(|| AppError::NotFound("No checkpoint to undo to".into()))?;
            Ok(serde_json::to_value(db.restore_checkpoint(project_id, &latest.id)?)?)
        }
        // Single-operation timeline/video/audio/text tools route cleanly through the transaction engine
        op_name if op_name.starts_with("editor.") => {
            let short = op_name.trim_start_matches("editor.");
            let p = db.get_project(project_id)?.ok_or_else(|| AppError::NotFound("Project not found".into()))?;
            let mut op_obj = args.clone();
            if let Some(map) = op_obj.as_object_mut() {
                map.insert("type".into(), json!(short));
            }
            let tx = EditorTransaction {
                schema_version: "1.0".into(),
                project_id: p.id,
                base_revision: p.revision,
                description: format!("Tool call {op_name}"),
                idempotency_key: None,
                operations: vec![op_obj],
            };
            Ok(serde_json::to_value(commit_transaction(db, &tx, NlePermissionPolicy::AllowRoutine, false)?)?)
        }
        _ => Err(AppError::NotFound(format!("Unknown editor tool: {name}"))),
    }
}
