# AI Editor Tool API Specification (`schema_version: "1.0"`)

The Universal Editor Tool API exposes the exact same validated editor core used by manual GUI interactions. Every tool advertises machine-readable metadata (`name`, `version`, `category`, `description`, `input_schema`, `output_schema`, `permission`, `available`, `availability_note`, `resource_tier`, `cancellable`, `error_codes`).

## Access Pathways

1. **Tauri IPC (in-app)**: `nle_list_tools`, `nle_invoke_tool`, `nle_get_capability_registry`, `nle_get_editor_skill`, `nle_detect_agent_protocols`, `nle_run_agent_onboarding_test`, `nle_validate_transaction`, `nle_preview_transaction`, `nle_apply_transaction`, `nle_run_agent_edit`, `nle_cancel_agent_edit`.
2. **Local CLI Bridge** (for PTY, shell, or custom CLI agents):
   - `framebridge-rust-studio --nle-tools` — prints complete JSON catalog
   - `framebridge-rust-studio --nle-capabilities` — prints versioned `UniversalCapabilityRegistry` JSON
   - `framebridge-rust-studio --nle-skill [minimal|contextual|full]` — prints auto-generated Video Editor skill Markdown derived directly from the live Tool API
   - `framebridge-rust-studio --nle-exec <tool_name> '<json_args>'` — executes a validated tool and returns structured JSON
3. **On-Demand Stdio MCP Server** (JSON-RPC 2.0):
   - `framebridge-rust-studio --nle-mcp` — handles `initialize`, `notifications/initialized`, `tools/list`, and `tools/call`.

## Structured Transaction Format (`schema_version: "1.0"`)

```json
{
  "schema_version": "1.0",
  "project_id": "<uuid>",
  "base_revision": 3,
  "description": "Create a vertical short and trim silence",
  "idempotency_key": "optional-key",
  "operations": [
    { "type": "set_aspect_ratio", "ratio": "9:16" },
    { "type": "split_clip", "clip_id": "clip-1", "time_us": 2000000, "output_ref": "tail" },
    { "type": "ripple_delete", "clip_id": "$ref:tail" },
    { "type": "set_volume", "clip_id": "music-1", "gain_db": -12 }
  ]
}
```

### Safety Guarantees
- **Optimistic Concurrency**: rejects transactions when `base_revision != project.revision` (`REVISION_CONFLICT`).
- **Deterministic `$ref:<alias>` Resolution**: generated IDs from `add_track`, `add_clip`, `split_clip`, `duplicate_clip`, `add_text`, `add_subtitle`, `add_marker`, `group_clips`, `add_effect` resolve deterministically within the same transaction.
- **Permission Policies**: `read_only`, `confirm_before_apply`, `allow_routine`, `session_auto`.
- **Automatic Checkpoint & Rollback**: every atomic commit snapshots a pre-edit `NleCheckpoint`; any operation error rolls back the entire transaction cleanly.

## Tool Categories

- **Read-Only (19)**: `editor.get_project`, `editor.get_capabilities`, `editor.get_capability_registry`, `editor.get_editor_skill`, `editor.get_timeline`, `editor.get_tracks`, `editor.get_selected_clips`, `editor.list_media`, `editor.get_media_metadata`, `editor.get_clip`, `editor.get_transcript`, `editor.get_audio_peaks`, `editor.get_scene_boundaries`, `editor.get_keyframes`, `editor.list_effects`, `editor.list_transitions`, `editor.get_preview_frame`, `editor.get_render_settings`, `editor.get_job_status`
- **Project (5)**: `editor.create_project`, `editor.save_project`, `editor.set_project_settings`, `editor.set_aspect_ratio`, `editor.import_media`
- **Timeline (12)**: `editor.add_track`, `editor.remove_track`, `editor.add_clip`, `editor.move_clip`, `editor.split_clip`, `editor.trim_clip`, `editor.delete_clip`, `editor.duplicate_clip`, `editor.ripple_delete`, `editor.group_clips`, `editor.link_audio_video`, `editor.add_marker`
- **Video (9)**: `editor.set_transform`, `editor.crop`, `editor.set_opacity`, `editor.set_speed`, `editor.set_speed_curve`, `editor.freeze_frame`, `editor.reverse_clip`, `editor.apply_mask`, `editor.apply_chroma_key`
- **Effects & Color (9)**: `editor.add_effect`, `editor.update_effect`, `editor.remove_effect`, `editor.add_transition`, `editor.set_color_grading`, `editor.apply_color_filter`, `editor.apply_lut`, `editor.add_keyframe`, `editor.update_keyframe`
- **Audio (10)**: `editor.set_volume`, `editor.set_pan`, `editor.set_fade`, `editor.normalize_audio`, `editor.apply_equalizer`, `editor.apply_compressor`, `editor.perform_ducking`, `editor.detect_beats`, `editor.sync_to_beats`, `editor.detect_silence`
- **Text & Captions (9)**: `editor.add_text`, `editor.update_text`, `editor.add_subtitle`, `editor.create_captions`, `editor.update_subtitle`, `editor.import_subtitles`, `editor.generate_captions`, `editor.translate_captions`, `editor.apply_caption_style`
- **AI Processing (8)**: `editor.detect_scenes`, `editor.remove_background`, `editor.track_object`, `editor.enhance_voice`, `editor.auto_reframe`, `editor.upscale_video`, `editor.generate_voiceover`, `editor.analyze_media`
- **Workflow (10)**: `editor.validate_plan`, `editor.preview_changes`, `editor.apply_transaction`, `editor.undo`, `editor.redo`, `editor.create_checkpoint`, `editor.restore_checkpoint`, `editor.render_preview`, `editor.export_video`, `editor.cancel_job`

## Auto-Generated Editor Skill & Universal Agent Auto-Onboarding

- **Single Source of Truth**: `src-tauri/src/video_editor/ai/skill_generator.rs` derives `GeneratedEditorSkill` (`skill_version: "1.0"`) directly from `UniversalCapabilityRegistry` (`capability_registry.rs`), so tool documentation never drifts from `list_tool_definitions`.
- **Three Skill Tiers**:
  - `Minimal`: compact (< 1,500 est. tokens) deterministic tools for ordinary models (`split_clip`, `trim_clip`, `move_clip`, `add_text`, `add_transition`, `set_volume`, `create_captions`, `apply_color_filter`, `export_video`, `set_aspect_ratio`, `add_marker`).
  - `Contextual`: auto-injected only when editing context is needed (zero injection on greetings or context-free chat; zero HyperFrames/RAEA/Mech Pixel instructions).
  - `Full`: complete machine-readable reference of all 91 tools, timeline data model, capabilities, permissions, error handling, and export workflow.
- **Ordinary-Model Ergonomics**:
  - Friendly operation aliases: `create_captions` (single cue or `cues[]`) and `apply_color_filter` (presets: `cinematic`, `warm`, `cool`, `bw`, `vintage`, `vibrant`).
  - Deterministic references: `$ref:<alias>`, `$last_clip`, `$last_track`, and unambiguous single-clip auto-resolution.
  - Structured `correction_hints` on validation errors (exact `base_revision`, valid `clip_id` list, locked track notice, valid `effect_id`/`transition_id` samples).
  - `export_video` validates parameters and forces explicit confirmation before rendering.
- **Protocol Selection & 6-Step Compatibility Wizard** (`onboarding.rs`, `AgentCompatibilityWizard.tsx`):
  - Honest detection across `native_function_calling`, `mcp`, `cli_bridge`, `json_rpc`, `http`, `structured_json_plan`, and `interactive_pty_cli`.
  - Runs live Step 4 (`read_project`) and Step 5 (`reversible_edit` + checkpoint rollback) probes inside a disposable isolated project with RAII cleanup.
  - Never assumes native function calling or model discovery when unverified; falls back to `structured_json_plan`.
  - `custom_http` (OpenAI-compatible / SSE) supported directly in both onboarding probes and `run_agent_edit_job`.
