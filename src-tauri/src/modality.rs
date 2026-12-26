//! Honest, conservative multimodal capability detection for configured agents/models.
//!
//! Capabilities are never "universally supported": they combine the adapter's real
//! attachment transport with known model families and optional explicit overrides stored in
//! `<config_dir>/framebridge-rust-studio/model-capabilities.json` (or supplied by callers).
//! Detection is heuristic unless explicitly configured or live-verified; callers must not
//! claim a model visually inspected an image when delivery was unavailable.
use crate::db::models::AgentProfile;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModelModalityCapability {
    pub profile_id: String,
    pub adapter_kind: String,
    pub model_id: String,
    /// Effective capability: text prompt input.
    pub text_input: bool,
    /// True only when BOTH the adapter can deliver image files AND the model family is
    /// recognised as vision-capable (or an explicit override enabled it).
    pub image_input: bool,
    pub multiple_images: bool,
    /// Effective capability; requires adapter delivery + model support.
    pub video_input: bool,
    pub audio_input: bool,
    pub tool_calling: bool,
    pub structured_output: bool,
    pub local_file_attachments: bool,
    pub context_window: Option<u64>,
    pub media_limits: Value,
    /// Model-side assessment: "supported" | "unsupported" | "unknown".
    pub model_image_support: String,
    /// Adapter-side transport: "image_attachments" | "file_references_only" | "none".
    pub image_delivery: String,
    pub delivery_note: String,
    /// "heuristic" | "configured" | "adapter_contract" | "unknown"
    pub source: String,
    /// True only after a live end-to-end check confirmed image delivery and understanding.
    pub live_verified: bool,
    pub notes: Vec<String>,
}

/// Adapter-level image delivery support derived from the actual command builders in
/// `agents/adapters/*.rs`. No flags are invented here.
pub fn adapter_image_delivery(profile: &AgentProfile) -> (&'static str, bool, String) {
    match profile.adapter_kind.as_str() {
        "opencode" => (
            "image_attachments",
            true,
            "OpenCode CLI forwards each attachment with `-f <path>`.".into(),
        ),
        "codex" => (
            "image_attachments",
            true,
            "Codex CLI forwards PNG/JPG/JPEG/WEBP attachments with `-i <path>`.".into(),
        ),
        "xkiro" => (
            "image_attachments",
            true,
            "xKCode CLI forwards attachments with `--attach <path>`.".into(),
        ),
        "claude" | "gemini" | "agy" | "custom_cli" | "custom_pty" | "custom_rpc" | "custom_http" => {
            if profile.adapter_kind == "custom_cli"
                && profile
                    .adapter_options
                    .as_ref()
                    .is_some_and(|o| !o.attachment_args.is_empty())
            {
                (
                    "image_attachments",
                    true,
                    "custom CLI adapter declares attachmentArgs (e.g. [\"--image\", \"{attachment}\"]); each attachment path is forwarded.".into(),
                )
            } else {
                (
                    "file_references_only",
                    false,
                    format!(
                        "{}: the current FrameBridge adapter does not send an image attachment flag; only local file path references can be included in the prompt. Visual delivery is not claimed.",
                        profile.adapter_kind
                    ),
                )
            }
        }
        other => (
            "none",
            false,
            format!("Adapter '{other}' has no verified image attachment transport."),
        ),
    }
}

/// Conservative model-family vision heuristic. Unknown IDs return "unknown".
pub fn model_image_support_hint(model_id: &str) -> (&'static str, &'static str) {
    let lower = model_id.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return ("unknown", "No model id selected");
    }
    const VISION_PATTERNS: &[&str] = &[
        "gpt-4o",
        "gpt-4.1",
        "gpt-4-turbo",
        "gpt-5",
        "gpt-6",
        "chatgpt-4o",
        "o4-mini",
        "claude-3",
        "claude-4",
        "claude-sonnet",
        "claude-opus",
        "claude-haiku",
        "gemini-1.5",
        "gemini-2",
        "gemini-3",
        "qwen-vl",
        "qwen2-vl",
        "qwen2.5-vl",
        "qwen3-vl",
        "llava",
        "bakllava",
        "moondream",
        "pixtral",
        "internvl",
        "minicpm-v",
        "glm-4v",
        "kimi-vl",
        "grok-2-vision",
        "grok-4",
        "llama-3.2-11b-vision",
        "llama-3.2-90b-vision",
        "llama-4",
        "mistral-small-3.1",
        "phi-4-multimodal",
        "gemma-3",
    ];
    const TEXT_ONLY_PATTERNS: &[&str] = &[
        "deepseek-v3",
        "deepseek-r1",
        "deepseek-chat",
        "deepseek-reasoner",
        "qwen3-coder",
        "llama-3.1-8b",
        "llama-3.3",
        "mistral-7b",
        "codestral",
        "devstral",
    ];
    if VISION_PATTERNS.iter().any(|p| lower.contains(p)) {
        ("supported", "heuristic: model id matches a known vision-capable family")
    } else if TEXT_ONLY_PATTERNS.iter().any(|p| lower.contains(p)) {
        ("unsupported", "heuristic: model id matches a text-only family")
    } else {
        ("unknown", "heuristic: model vision support unknown; configure an explicit override to enable")
    }
}

fn load_overrides(path: &Path) -> Option<Value> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Applies explicit user overrides. Override entries may match by `profileId` and
/// optional `modelContains` substring:
/// `{ "overrides": [ { "profileId": "...", "modelContains": "my-model", "imageInput": true,
///    "multipleImages": true, "videoInput": false, "audioInput": false,
///    "contextWindow": 128000, "imageDelivery": "image_attachments" } ] }`
fn apply_override(
    cap: &mut ModelModalityCapability,
    overrides: Option<&Value>,
    profile: &AgentProfile,
    model_id: &str,
) -> bool {
    let Some(list) = overrides
        .and_then(|v| v.get("overrides"))
        .and_then(|v| v.as_array())
    else {
        return false;
    };
    let lower_model = model_id.to_ascii_lowercase();
    for entry in list {
        let pid_matches = entry
            .get("profileId")
            .and_then(|v| v.as_str())
            .is_none_or(|pid| pid == profile.id || pid == "*");
        let model_matches = entry
            .get("modelContains")
            .and_then(|v| v.as_str())
            .is_none_or(|needle| lower_model.contains(&needle.to_ascii_lowercase()));
        if !pid_matches || !model_matches {
            continue;
        }
        if let Some(v) = entry.get("imageInput").and_then(|v| v.as_bool()) {
            cap.image_input = v;
            cap.model_image_support = if v { "supported".into() } else { "unsupported".into() };
        }
        if let Some(v) = entry.get("multipleImages").and_then(|v| v.as_bool()) {
            cap.multiple_images = v;
        }
        if let Some(v) = entry.get("videoInput").and_then(|v| v.as_bool()) {
            cap.video_input = v;
        }
        if let Some(v) = entry.get("audioInput").and_then(|v| v.as_bool()) {
            cap.audio_input = v;
        }
        if let Some(v) = entry.get("toolCalling").and_then(|v| v.as_bool()) {
            cap.tool_calling = v;
        }
        if let Some(v) = entry.get("structuredOutput").and_then(|v| v.as_bool()) {
            cap.structured_output = v;
        }
        if let Some(v) = entry.get("contextWindow").and_then(|v| v.as_u64()) {
            cap.context_window = Some(v);
        }
        if let Some(v) = entry.get("imageDelivery").and_then(|v| v.as_str()) {
            cap.image_delivery = v.into();
            cap.delivery_note = "Explicit user configuration override.".into();
        }
        if let Some(v) = entry.get("notes").and_then(|v| v.as_str()) {
            cap.notes.push(format!("override: {v}"));
        }
        cap.source = "configured".into();
        return true;
    }
    false
}

pub fn detect_model_capabilities(
    profile: &AgentProfile,
    model_id: &str,
    overrides: Option<&Value>,
) -> ModelModalityCapability {
    let (delivery, adapter_supports_images, delivery_note) = adapter_image_delivery(profile);
    let (model_support, hint_note) = model_image_support_hint(model_id);
    let effective_image = adapter_supports_images && model_support == "supported";
    let coding_cli = matches!(
        profile.adapter_kind.as_str(),
        "opencode" | "codex" | "claude" | "gemini" | "agy" | "xkiro" | "custom_cli" | "custom_pty"
    );
    let mut cap = ModelModalityCapability {
        profile_id: profile.id.clone(),
        adapter_kind: profile.adapter_kind.clone(),
        model_id: model_id.to_string(),
        text_input: true,
        image_input: effective_image,
        multiple_images: effective_image,
        video_input: false,
        audio_input: false,
        tool_calling: coding_cli,
        structured_output: true,
        local_file_attachments: matches!(
            profile.adapter_kind.as_str(),
            "opencode" | "codex" | "claude" | "gemini" | "agy" | "xkiro" | "custom_cli" | "custom_pty"
        ),
        context_window: None,
        media_limits: json!({ "max_images": Value::Null, "max_image_bytes": Value::Null }),
        model_image_support: model_support.into(),
        image_delivery: delivery.into(),
        delivery_note: delivery_note.clone(),
        source: "heuristic".into(),
        live_verified: false,
        notes: vec![
            hint_note.into(),
            if !adapter_supports_images && model_support == "supported" {
                "Model family appears vision-capable, but this adapter cannot deliver image attachments; visual review is not claimed.".into()
            } else {
                delivery_note
            },
        ],
    };
    let overridden = apply_override(&mut cap, overrides, profile, model_id);
    if overridden {
        // An override can declare model modalities, but cannot fabricate adapter image transport.
        if cap.image_input && !adapter_supports_images {
            cap.image_input = false;
            cap.multiple_images = false;
            cap.notes.push(
                "Override requested image input, but this adapter has no verified image attachment transport; visual delivery remains disabled."
                    .into(),
            );
        }
        cap.notes.push("Capability overridden by explicit model-capabilities.json configuration.".into());
    }
    cap
}

pub fn load_capability_overrides(app_data_dir: &Path) -> Option<Value> {
    load_overrides(&app_data_dir.join("model-capabilities.json"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn profile(kind: &str) -> AgentProfile {
        AgentProfile {
            deadline_policy: None,
            adapter_options: None,
            id: "p1".into(),
            name: "Test".into(),
            adapter_kind: kind.into(),
            executable_path: None,
            args: vec![],
            input_mode: "arg".into(),
            model_arg_flag: None,
            env: BTreeMap::new(),
            working_dir_override: None,
            timeout_secs: 60,
            endpoint_url: None,
            secret_ref: None,
            has_secret: false,
            default_model: None,
            last_used_model: None,
            manual_models: vec![],
            is_default: false,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn text_only_models_never_claim_image_input() {
        let p = profile("opencode");
        let cap = detect_model_capabilities(&p, "deepseek/deepseek-v3", None);
        assert!(!cap.image_input);
        assert_eq!(cap.model_image_support, "unsupported");
        let unknown = detect_model_capabilities(&p, "mystery-model", None);
        assert!(!unknown.image_input);
        assert_eq!(unknown.source, "heuristic");
    }

    #[test]
    fn adapters_without_attachment_flags_report_file_references_only() {
        let p = profile("claude");
        let cap = detect_model_capabilities(&p, "claude-sonnet-4", None);
        assert_eq!(cap.image_delivery, "file_references_only");
        assert!(!cap.image_input);
        let codex = detect_model_capabilities(&profile("codex"), "gpt-5-codex", None);
        assert!(codex.image_input);
        assert_eq!(codex.image_delivery, "image_attachments");
        assert!(!codex.live_verified);
    }

    #[test]
    fn explicit_override_can_enable_custom_capability() {
        let mut p = profile("custom_cli");
        // A custom CLI adapter must declare a real attachment transport before an override can
        // enable image input; an override alone cannot fabricate transport.
        let overrides = json!({ "overrides": [{ "profileId": "p1", "modelContains": "vl", "imageInput": true }] });
        let blocked = detect_model_capabilities(&p, "acme-vl-7b", Some(&overrides));
        assert!(!blocked.image_input);
        assert_eq!(blocked.source, "configured");
        p.adapter_options = Some(crate::agents::manifest::AdapterOptions {
            attachment_args: vec!["--image".into(), "{attachment}".into()],
            ..Default::default()
        });
        let cap = detect_model_capabilities(&p, "acme-vl-7b", Some(&overrides));
        assert!(cap.image_input);
        assert_eq!(cap.image_delivery, "image_attachments");
        assert_eq!(cap.source, "configured");
        // Unknown model without override still stays conservative.
        let unknown = detect_model_capabilities(&p, "unknown-model", None);
        assert!(!unknown.image_input);
        assert_eq!(unknown.model_image_support, "unknown");
    }
}
