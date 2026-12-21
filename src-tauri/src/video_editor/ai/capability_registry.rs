//! Universal Capability Registry (`schema_version = "1.0"`).
//! Single machine-readable source of truth describing available editor operations,
//! media formats, effects, transitions, AI models, tracking, captions, hardware
//! acceleration, export formats, and current permissions.
use crate::video_editor::ai::inspect_ai_models;
use crate::video_editor::effects::EFFECT_CATALOG;
use crate::video_editor::export::probe_capabilities;
use crate::video_editor::storage::NleDatabase;
use crate::video_editor::tools::{list_tool_definitions, ToolDefinition};
use crate::video_editor::tracking::probe_tracking_provider;
use crate::video_editor::transitions::TRANSITION_CATALOG;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectEntry {
    pub id: String,
    pub name: String,
    pub category: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransitionEntry {
    pub id: String,
    pub name: String,
    pub ffmpeg_xfade: String,
    pub default_duration_us: i64,
    pub category: String,
}
use crate::video_editor::types::{NleAiModelStatus, NleCapabilities, NlePermissionPolicy};
use chrono::Utc;
use serde::{Deserialize, Serialize};

pub const CAPABILITY_REGISTRY_VERSION: &str = "1.0";

pub const ORDINARY_MODEL_TOOLS: &[&str] = &[
    "split_clip",
    "trim_clip",
    "move_clip",
    "add_text",
    "add_transition",
    "set_volume",
    "create_captions",
    "apply_color_filter",
    "export_video",
    "set_aspect_ratio",
    "add_marker",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaFormatGroups {
    pub video: Vec<String>,
    pub audio: Vec<String>,
    pub image: Vec<String>,
    pub subtitle: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackingCapabilityInfo {
    pub available: bool,
    pub provider: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionCapabilityInfo {
    pub manual_formats: Vec<String>,
    pub burn_in_vietnamese_utf8: bool,
    pub auto_transcribe_available: bool,
    pub auto_transcribe_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionCapabilityInfo {
    pub policy: NlePermissionPolicy,
    pub requires_confirmation_for_destructive: bool,
    pub allows_direct_db_write: bool,
    pub allows_arbitrary_shell: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareAccelerationInfo {
    pub hw_accels: Vec<String>,
    pub verified_hw_encoders: Vec<String>,
    pub software_fallback_available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportFormatInfo {
    pub containers: Vec<String>,
    pub video_codecs: Vec<String>,
    pub audio_encoders: Vec<String>,
    pub ffmpeg_available: bool,
    pub ffprobe_available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UniversalCapabilityRegistry {
    pub schema_version: String,
    pub tool_api_version: String,
    pub generated_at: String,
    pub operations: Vec<ToolDefinition>,
    pub ordinary_model_tools: Vec<String>,
    pub media_formats: MediaFormatGroups,
    pub effects: Vec<EffectEntry>,
    pub transitions: Vec<TransitionEntry>,
    pub ai_models: Vec<NleAiModelStatus>,
    pub tracking: TrackingCapabilityInfo,
    pub captions: CaptionCapabilityInfo,
    pub hardware_acceleration: HardwareAccelerationInfo,
    pub export_formats: ExportFormatInfo,
    pub current_permissions: PermissionCapabilityInfo,
    pub capabilities_raw: NleCapabilities,
}

pub fn build_capability_registry(
    db: &NleDatabase,
    policy: NlePermissionPolicy,
) -> UniversalCapabilityRegistry {
    let operations = list_tool_definitions(db);
    let caps = probe_capabilities();
    let ai_models = inspect_ai_models(&db.paths);
    let (has_cv2, cv2_note) = probe_tracking_provider();

    let mut video_codecs: Vec<String> = caps
        .video_encoders
        .iter()
        .map(|e| e.codec.clone())
        .collect();
    video_codecs.sort();
    video_codecs.dedup();

    let verified_hw_encoders: Vec<String> = caps
        .video_encoders
        .iter()
        .filter(|e| e.hardware && e.verified)
        .map(|e| e.encoder.clone())
        .collect();

    let software_fallback_available = caps
        .video_encoders
        .iter()
        .any(|e| !e.hardware && e.verified);

    let requires_confirmation_for_destructive = matches!(
        policy,
        NlePermissionPolicy::ReadOnly
            | NlePermissionPolicy::ConfirmBeforeApply
            | NlePermissionPolicy::AllowRoutine
            | NlePermissionPolicy::SessionAuto
    );

    UniversalCapabilityRegistry {
        schema_version: CAPABILITY_REGISTRY_VERSION.into(),
        tool_api_version: "1.0".into(),
        generated_at: Utc::now().to_rfc3339(),
        operations,
        ordinary_model_tools: ORDINARY_MODEL_TOOLS
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
        media_formats: MediaFormatGroups {
            video: vec!["mp4", "mov", "mkv", "webm", "avi"]
                .into_iter()
                .map(String::from)
                .collect(),
            audio: vec!["mp3", "wav", "aac", "flac", "opus"]
                .into_iter()
                .map(String::from)
                .collect(),
            image: vec!["png", "jpg", "webp", "gif", "svg"]
                .into_iter()
                .map(String::from)
                .collect(),
            subtitle: vec!["srt", "vtt", "ass"]
                .into_iter()
                .map(String::from)
                .collect(),
        },
        effects: EFFECT_CATALOG
            .iter()
            .map(|e| EffectEntry {
                id: e.id.to_string(),
                name: e.name.to_string(),
                category: e.category.to_string(),
            })
            .collect(),
        transitions: TRANSITION_CATALOG
            .iter()
            .map(|t| TransitionEntry {
                id: t.id.to_string(),
                name: t.name.to_string(),
                ffmpeg_xfade: t.ffmpeg_xfade.to_string(),
                default_duration_us: t.default_duration_us,
                category: t.category.to_string(),
            })
            .collect(),
        ai_models,
        tracking: TrackingCapabilityInfo {
            available: false,
            provider: if has_cv2 { "opencv-python".into() } else { "none".into() },
            note: format!("{cv2_note}. The editor tool has no tracking job route."),
        },
        captions: CaptionCapabilityInfo {
            manual_formats: vec!["srt", "vtt", "ass"].into_iter().map(String::from).collect(),
            burn_in_vietnamese_utf8: caps.libass_available,
            auto_transcribe_available: false,
            auto_transcribe_note: "Manual subtitle import is available. The editor tool has no transcription job route.".into(),
        },
        hardware_acceleration: HardwareAccelerationInfo {
            hw_accels: caps.hardware_accels.clone(),
            verified_hw_encoders,
            software_fallback_available,
        },
        export_formats: ExportFormatInfo {
            containers: caps.supported_containers.clone(),
            video_codecs,
            audio_encoders: caps.audio_encoders.clone(),
            ffmpeg_available: caps.ffmpeg_version.is_some(),
            ffprobe_available: caps.ffprobe_available,
        },
        current_permissions: PermissionCapabilityInfo {
            policy,
            requires_confirmation_for_destructive,
            allows_direct_db_write: false,
            allows_arbitrary_shell: false,
        },
        capabilities_raw: caps,
    }
}
