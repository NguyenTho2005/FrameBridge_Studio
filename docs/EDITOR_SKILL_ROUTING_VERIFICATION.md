# Editor Skill Routing Verification (`v1.2.0`)

## Auto-Generated Skill Source of Truth
- Generator: [`src-tauri/src/video_editor/ai/skill_generator.rs`](file:///home/tho/VIDEO-EDITOR/FrameBridge_studio/src-tauri/src/video_editor/ai/skill_generator.rs)
- Registry: [`src-tauri/src/video_editor/ai/capability_registry.rs`](file:///home/tho/VIDEO-EDITOR/FrameBridge_studio/src-tauri/src/video_editor/ai/capability_registry.rs)
- Verified by `nle_agent_onboarding::skill_generator_tracks_live_tool_api_and_skips_greetings`:
  - `Full` tier includes **100% (91/91)** of live `list_tool_definitions` entries with zero drift.
  - `Minimal` tier stays **< 1,500 estimated tokens** (actual packaged CLI output: `2,464` chars ≈ `616` tokens) and covers all ordinary-model deterministic operations (`split_clip`, `trim_clip`, `move_clip`, `add_text`, `add_transition`, `set_volume`, `create_captions`, `apply_color_filter`, `export_video`, `set_aspect_ratio`, `add_marker`).
  - Zero occurrences of `HyperFrames`, `RAEA`, or `Mech Pixel` inside any generated NLE skill tier.

## Routing Scenarios

| Scenario | Prompt / Context | Expected | Actual | Status |
| --- | --- | --- | --- | --- |
| English greeting | `"Hello!"` in `Chat` mode | Zero skill & zero timeline JSON | Neither `FrameBridge Video Editor Skill` nor `base_revision` present | `PASS` |
| Vietnamese greeting | `"Xin chào"` in `Chat` mode | Zero skill & zero timeline JSON | Caught diacritics bug during test, fixed `is_simple_greeting`, verified clean | `PASS` |
| NLE edit request | `"Apply cinematic color filter and add Vietnamese captions"` | Contextual NLE skill + active project context, zero code-to-video skills | Contains `apply_color_filter`, `create_captions`, `base_revision`; zero `HyperFrames`/`RAEA` | `PASS` |
| Existing HyperFrames skill routing | `skills::build_skill_prompt_context(&[], &[], "hyperframes")` | Zero NLE skill injection | Neither `FrameBridge Video Editor Skill` nor `apply_color_filter` present | `PASS` |
| Active Project Context ordering | Edit & onboarding prompts | Real `project_id` appears before skill example | Reordered; example uses `"EXAMPLE_PROJECT_ID"` | `PASS` |
