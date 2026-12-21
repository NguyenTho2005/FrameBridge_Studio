//! Auto-generated, versioned FrameBridge Video Editor Skill.
//! Derived directly from the live `UniversalCapabilityRegistry` and `ToolDefinition` list
//! so documentation never drifts from the actual implemented Editor Tool API.
//! Never injects unrelated HyperFrames, RAEA, or Mech Pixel instructions.
use crate::video_editor::ai::capability_registry::{
    build_capability_registry, ORDINARY_MODEL_TOOLS,
};
use crate::video_editor::storage::NleDatabase;
use crate::video_editor::tools::ToolDefinition;
use crate::video_editor::transactions::TX_SCHEMA_VERSION;
use crate::video_editor::types::{NleAgentMode, NlePermissionPolicy};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const SKILL_VERSION: &str = "1.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillTier {
    Minimal,
    Contextual,
    Full,
}

impl SkillTier {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "full" | "complete" => Self::Full,
            "contextual" | "context" => Self::Contextual,
            _ => Self::Minimal,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedEditorSkill {
    pub skill_version: String,
    pub tool_api_version: String,
    pub tier: SkillTier,
    pub estimated_tokens: usize,
    pub included_tool_count: usize,
    pub total_tool_count: usize,
    pub markdown: String,
    pub tool_schemas: Vec<ToolDefinition>,
}

fn estimate_tokens(text: &str) -> usize {
    // Standard rough approximation: ~4 chars per token for ASCII/JSON/Markdown
    (text.len() + 3) / 4
}

fn short_name(tool_name: &str) -> &str {
    tool_name.strip_prefix("editor.").unwrap_or(tool_name)
}

fn compact_props(schema: &serde_json::Value) -> String {
    match schema.get("properties").and_then(|p| p.as_object()) {
        Some(map) if !map.is_empty() => map
            .iter()
            .map(|(k, v)| {
                let kind = if let Some(choices) = v.get("enum").and_then(|e| e.as_array()) {
                    choices.iter().filter_map(|choice| choice.as_str()).collect::<Vec<_>>().join("|")
                } else {
                    v.get("type").and_then(|t| t.as_str()).unwrap_or("any").to_owned()
                };
                format!("{k}:{kind}")
            })
            .collect::<Vec<_>>()
            .join(", "),
        _ => "none".into(),
    }
}

fn select_contextual_categories(mode: Option<NleAgentMode>, prompt_hint: Option<&str>) -> BTreeSet<&'static str> {
    let mut cats = BTreeSet::new();
    let lower = prompt_hint.unwrap_or("").to_ascii_lowercase();

    if lower.contains("cut")
        || lower.contains("split")
        || lower.contains("trim")
        || lower.contains("move")
        || lower.contains("delete")
        || lower.contains("ripple")
        || lower.contains("track")
        || lower.contains("marker")
        || lower.contains("cắt")
        || lower.contains("short")
        || lower.contains("vertical")
        || lower.contains("9:16")
    {
        cats.insert("timeline");
        cats.insert("project");
    }
    if lower.contains("audio")
        || lower.contains("volume")
        || lower.contains("gain")
        || lower.contains("music")
        || lower.contains("loud")
        || lower.contains("normalize")
        || lower.contains("silent")
        || lower.contains("silence")
        || lower.contains("beat")
        || lower.contains("fade")
        || lower.contains("âm thanh")
        || lower.contains("nhạc")
    {
        cats.insert("audio");
    }
    if lower.contains("color")
        || lower.contains("filter")
        || lower.contains("grade")
        || lower.contains("cinematic")
        || lower.contains("warm")
        || lower.contains("cool")
        || lower.contains("effect")
        || lower.contains("blur")
        || lower.contains("transition")
        || lower.contains("keyframe")
        || lower.contains("zoom")
        || lower.contains("màu")
        || lower.contains("hiệu ứng")
        || lower.contains("chuyển cảnh")
    {
        cats.insert("effect");
        cats.insert("video");
    }
    if lower.contains("caption")
        || lower.contains("subtitle")
        || lower.contains("text")
        || lower.contains("title")
        || lower.contains("viet")
        || lower.contains("phụ đề")
        || lower.contains("tiêu đề")
        || lower.contains("chữ")
    {
        cats.insert("text");
    }
    if lower.contains("export")
        || lower.contains("render")
        || lower.contains("mp4")
        || lower.contains("xuất")
    {
        cats.insert("workflow");
    }

    if ["animate", "animation", "keyframe", "easing", "bezier", "bézier", "scale", "rotat", "đường cong"]
        .iter().any(|word| lower.contains(word)) {
        cats.insert("animation");
    }
    if ["speed", "ramp", "slow motion", "tốc độ"]
        .iter().any(|word| lower.contains(word)) {
        cats.insert("speed");
    }

    if ["mask", "feather", "chroma", "green screen", "green-screen", "mặt nạ"]
        .iter().any(|word| lower.contains(word)) {
        cats.insert("mask");
    }

    let review_hint = ["review", "quality", "visual", "observation", "frame", "preview", "self-refine", "refine", "safe area", "caption", "đánh giá", "kiểm tra", "chất lượng", "phụ đề", "khung hình", "tinh chỉnh"]
        .iter()
        .any(|word| lower.contains(word));
    if review_hint {
        cats.insert("review_observation");
        cats.insert("review_analysis");
        cats.insert("review_report");
        cats.insert("review_comparison");
        cats.insert("review_workflow");
    }
    if matches!(mode, Some(NleAgentMode::Review)) {
        cats.insert("read");
        cats.insert("review_observation");
        cats.insert("review_analysis");
        cats.insert("review_report");
        cats.insert("review_comparison");
        cats.insert("review_workflow");
    }

    match mode {
        Some(NleAgentMode::Analyze | NleAgentMode::Review) => {
            cats.insert("read");
        }
        Some(NleAgentMode::Export) => {
            cats.insert("workflow");
        }
        Some(NleAgentMode::AutoEdit) => {
            cats.insert("timeline");
            cats.insert("animation");
            cats.insert("speed");
            cats.insert("audio");
            cats.insert("effect");
            cats.insert("text");
        }
        _ => {}
    }

    cats
}

pub fn generate_editor_skill(
    db: &NleDatabase,
    tier: SkillTier,
    mode: Option<NleAgentMode>,
    prompt_hint: Option<&str>,
    policy: NlePermissionPolicy,
) -> GeneratedEditorSkill {
    let reg = build_capability_registry(db, policy);
    let total_tool_count = reg.operations.len();

    let selected: Vec<ToolDefinition> = match tier {
        SkillTier::Full => reg.operations.clone(),
        SkillTier::Minimal => reg
            .operations
            .iter()
            .filter(|t| t.available && ORDINARY_MODEL_TOOLS.contains(&short_name(&t.name)))
            .cloned()
            .collect(),
        SkillTier::Contextual => {
            let cats = select_contextual_categories(mode, prompt_hint);
            if cats.is_empty() {
                reg.operations
                    .iter()
                    .filter(|t| t.available && ORDINARY_MODEL_TOOLS.contains(&short_name(&t.name)))
                    .cloned()
                    .collect()
            } else {
                reg.operations
                    .iter()
                    .filter(|t| {
                        t.available && (cats.contains(t.category.as_str())
                            || ORDINARY_MODEL_TOOLS.contains(&short_name(&t.name)))
                    })
                    .cloned()
                    .collect()
            }
        }
    };

    let included_tool_count = selected.len();
    let mut md = String::new();

    match tier {
        SkillTier::Minimal => {
            md.push_str(&format!(
                "# FrameBridge Video Editor Skill (v{SKILL_VERSION} · Minimal)\n\
                Edit videos strictly by returning a fenced ```json transaction with schema_version \"{TX_SCHEMA_VERSION}\".\n\
                - Time units: integer microseconds (`1_000_000` = 1 second). Never use floating-point seconds.\n\
                - Required fields: `schema_version`, `project_id`, `base_revision`, `description`, `operations[]`.\n\
                - Chaining: set `\"output_ref\": \"alias\"` on create/split ops and reference via `\"$ref:alias\"` or `\"$last_clip\"`.\n\
                - Safety: policy `{:?}`. Never request raw SQL or shell commands. Use the native Export dialog to execute `export_video` requests.\n\n\
                ## Deterministic Operations\n",
                policy
            ));
            for t in &selected {
                let status = if t.available { "ready" } else { "unavailable" };
                md.push_str(&format!(
                    "- `{}` ({}) [{}]: {} — args: {{{}}}\n",
                    short_name(&t.name),
                    t.permission,
                    status,
                    t.description,
                    compact_props(&t.input_schema)
                ));
            }
            md.push_str(&format!(
                "\n## Example\n```json\n{{\n  \"schema_version\": \"{TX_SCHEMA_VERSION}\",\n  \"project_id\": \"<project_id>\",\n  \"base_revision\": 1,\n  \"description\": \"Apply cinematic filter and caption\",\n  \"operations\": [\n    {{ \"type\": \"apply_color_filter\", \"preset\": \"cinematic\" }},\n    {{ \"type\": \"create_captions\", \"text\": \"Xin chào Việt Nam\", \"time_us\": 0, \"duration_us\": 3000000 }}\n  ]\n}}\n```\n"
            ));
        }
        SkillTier::Contextual => {
            let installed_ai: Vec<&str> = reg
                .ai_models
                .iter()
                .filter(|m| m.status == "available")
                .map(|m| m.id.as_str())
                .collect();
            md.push_str(&format!(
                "# FrameBridge Video Editor Skill (v{SKILL_VERSION} · Contextual)\n\
                - Transaction envelope: fenced ```json with `schema_version: \"{TX_SCHEMA_VERSION}\"`, `project_id`, `base_revision`, `description`, `operations[]`.\n\
                - Time unit: integer microseconds (`TimeUs`, `1_000_000` = 1s).\n\
                - Chaining: `\"output_ref\": \"alias\"` → `\"$ref:alias\"` (plus automatic `$last_clip` / `$last_track`).\n\
                - Permissions: policy `{:?}`; destructive ops (`delete_clip`, `ripple_delete`, `remove_track`, `export_video`) require explicit user confirmation.\n\
                - Review workflow: observation tools (`capture_frame`, `generate_contact_sheet`, `analyze_*`, `run_technical_review`) render real low-res timeline previews; plans are validated via `review.create_refinement_plan` / `review.apply_refinement` (or `editor.apply_transaction`) and never write SQLite directly. A text-only model must never claim it visually inspected frames.
                - Live capabilities: FFmpeg={}, libass UTF-8={}, tracking={}, installed AI models=[{}].\n\n\
                ## Relevant Operations ({}/{})\n",
                policy,
                reg.export_formats.ffmpeg_available,
                reg.captions.burn_in_vietnamese_utf8,
                reg.tracking.available,
                if installed_ai.is_empty() { "none".into() } else { installed_ai.join(", ") },
                included_tool_count,
                total_tool_count
            ));
            for t in &selected {
                let avail = if t.available { "" } else { " [UNAVAILABLE]" };
                md.push_str(&format!(
                    "- `{}` ({}){}: {} — {{{}}}\n",
                    short_name(&t.name),
                    t.permission,
                    avail,
                    t.description,
                    compact_props(&t.input_schema)
                ));
            }
            md.push_str(&format!(
                "\nPut operation parameters directly on each object (flat, NOT nested inside `args`):\n```json\n{{\"schema_version\":\"{TX_SCHEMA_VERSION}\",\"project_id\":\"EXAMPLE_PROJECT_ID\",\"base_revision\":1,\"description\":\"...\",\"operations\":[{{\"type\":\"trim_clip\",\"clip_id\":\"c1\",\"start_us\":0,\"duration_us\":4000000}},{{\"type\":\"set_volume\",\"clip_id\":\"bgm\",\"gain_db\":-12}}]}}\n```\nIf a transaction fails validation, read `correction_hints` and re-submit with the corrected `base_revision` or `clip_id`.\n"
            ));
        }
        SkillTier::Full => {
            md.push_str(&format!(
                "# FrameBridge Video Editor Skill (v{SKILL_VERSION} · Full)\n\
                Tool API Version: `{}` · Transaction Schema: `{TX_SCHEMA_VERSION}`\n\n\
                ## 1. Timeline Data Model\n\
                - Single source of truth: integer microsecond `NleTimeline` (`TimeUs = i64`, `1_000_000 us = 1.0 s`).\n\
                - Tracks have `id`, `name`, `kind` (`video|audio|overlay|text|subtitle|sticker|adjustment|effect`), `locked`, `muted`, `clips[]`.\n\
                - Every committed transaction atomically validates, snapshots a pre-edit checkpoint, and increments `project.revision`.\n\n\
                ## 2. Live Runtime Capabilities\n\
                - Video formats: {}\n\
                - Audio formats: {}\n\
                - Image formats: {}\n\
                - Subtitle formats: {}\n\
                - Export containers: {}\n\
                - Verified video codecs: {}\n\
                - Verified hardware encoders: {}\n\
                - Vietnamese UTF-8 libass burn-in: {}\n\
                - Effects installed: {} · Transitions installed: {}\n\
                - Object tracking: {} ({})\n\
                - Optional AI models:\n",
                reg.tool_api_version,
                reg.media_formats.video.join(", "),
                reg.media_formats.audio.join(", "),
                reg.media_formats.image.join(", "),
                reg.media_formats.subtitle.join(", "),
                reg.export_formats.containers.join(", "),
                reg.export_formats.video_codecs.join(", "),
                if reg.hardware_acceleration.verified_hw_encoders.is_empty() {
                    "none (software fallback active)".into()
                } else {
                    reg.hardware_acceleration.verified_hw_encoders.join(", ")
                },
                reg.captions.burn_in_vietnamese_utf8,
                reg.effects.len(),
                reg.transitions.len(),
                reg.tracking.available,
                reg.tracking.note,
            ));
            for m in &reg.ai_models {
                md.push_str(&format!("  - `{}` ({}): {} — {}\n", m.id, m.status, m.name, m.note));
            }

            md.push_str(&format!("\n## 3. Editor Tool API ({total_tool_count} live tools)\n"));
            for t in &selected {
                md.push_str(&format!(
                    "- **`{}`** [cat: `{}`, perm: `{}`, tier: `{}`, available: `{}`]: {} | args: `{{{}}}`\n",
                    t.name,
                    t.category,
                    t.permission,
                    t.resource_tier,
                    t.available,
                    t.description,
                    compact_props(&t.input_schema)
                ));
            }

            md.push_str(&format!(
                "\n## 4. Editing Workflow\n\
                1. Inspect project (`editor.get_project` / `editor.get_timeline`) and check `base_revision`.\n\
                2. Plan deterministic operations using integer microseconds (`TimeUs`).\n\
                3. Validate (`editor.validate_plan` / `editor.preview_changes`) before committing.\n\
                4. Apply atomically (`editor.apply_transaction`) or return a fenced ```json transaction.\n\
                5. Undo or restore via `editor.undo` / `editor.restore_checkpoint`.\n\n\
                ## 5. Transaction Example (with `$ref:` chaining)\n\
                ```json\n\
                {{\n  \"schema_version\": \"{TX_SCHEMA_VERSION}\",\n  \"project_id\": \"example-project\",\n  \"base_revision\": 1,\n  \"description\": \"Vertical short with split, trim, color filter, and Vietnamese captions\",\n  \"operations\": [\n    {{ \"type\": \"set_aspect_ratio\", \"ratio\": \"9:16\" }},\n    {{ \"type\": \"split_clip\", \"clip_id\": \"clip-1\", \"time_us\": 2500000, \"output_ref\": \"tail\" }},\n    {{ \"type\": \"apply_color_filter\", \"preset\": \"cinematic\" }},\n    {{ \"type\": \"create_captions\", \"text\": \"Xin chào Việt Nam\", \"time_us\": 0, \"duration_us\": 2500000 }},\n    {{ \"type\": \"set_volume\", \"clip_id\": \"$ref:tail\", \"gain_db\": -6 }}\n  ]\n}}\n```\n\n\
                ## 6. Permission Rules & Safety\n\
                - Active policy: `{:?}`.\n\
                - Direct SQLite writes and arbitrary shell execution are forbidden.\n\
                - Destructive operations (`delete_clip`, `ripple_delete`, `remove_track`, `export_video`) always require explicit user confirmation.\n\
                - Access is strictly scoped to the selected editor project.\n\n\
                ## 7. Error Handling & Correction Guidance\n\
                - `REVISION_CONFLICT`: re-read project revision and update `base_revision`.\n\
                - `NOT_FOUND` (clip/track): read `correction_hints` for valid IDs.\n\
                - `PERMISSION_DENIED`: request user confirmation or check active policy.\n\
                - `UNAVAILABLE`: report missing optional local model/provider honestly — never simulate output.\n\n\
                ## 8. Preview & Export Workflow\n\
                - Preview reflects timeline edits immediately without rendering the full video.\n\
                - Exports validate codec/container support via FFmpeg/FFprobe, require explicit confirmation, and support cancellation without leaving corrupted output files.\n",
                policy
            ));
        }
    }

    let estimated_tokens = estimate_tokens(&md);
    GeneratedEditorSkill {
        skill_version: SKILL_VERSION.into(),
        tool_api_version: reg.tool_api_version,
        tier,
        estimated_tokens,
        included_tool_count,
        total_tool_count,
        markdown: md,
        tool_schemas: selected,
    }
}
