use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub root_path: String,
    pub engine_id: String,
    pub agent_profile_id: Option<String>,
    pub model_id: Option<String>,
    pub selected_skills: Vec<String>,
    pub archived: bool,
    pub template_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub last_opened_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentProfile {
    #[serde(default)]
    pub adapter_options: Option<crate::agents::manifest::AdapterOptions>,
    pub id: String,
    pub name: String,
    pub adapter_kind: String,
    pub executable_path: Option<String>,
    pub args: Vec<String>,
    pub input_mode: String,
    pub model_arg_flag: Option<String>,
    pub env: BTreeMap<String, String>,
    pub working_dir_override: Option<String>,
    pub timeout_secs: u64,
    pub endpoint_url: Option<String>,
    pub secret_ref: Option<String>,
    pub has_secret: bool,
    pub default_model: Option<String>,
    pub last_used_model: Option<String>,
    pub manual_models: Vec<String>,
    pub is_default: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSession {
    pub id: String,
    pub project_id: String,
    pub agent_profile_id: Option<String>,
    pub external_session_id: Option<String>,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: String,
    pub session_id: String,
    pub role: String,
    pub content: String,
    pub attachments: Vec<String>,
    pub status: String,
    pub logs: Vec<String>,
    pub changed_files: Vec<String>,
    pub output_path: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderJobRecord {
    pub id: String,
    pub project_id: String,
    pub engine_id: String,
    pub quality: String,
    pub entry_file: Option<String>,
    pub output_path: Option<String>,
    pub status: String,
    pub error: Option<String>,
    pub started_at: String,
    pub finished_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSnapshot {
    pub id: String,
    pub project_id: String,
    pub reason: String,
    pub file_count: usize,
    pub snapshot_dir: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillSource {
    pub id: String,
    pub path: String,
    pub kind: String,
    pub enabled: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptScene {
    pub id: String,
    pub index: usize,
    pub title: String,
    pub duration_secs: f64,
    pub narration: String,
    pub visual_cue: String,
    pub camera_motion: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoryboardCard {
    pub id: String,
    pub scene_id: String,
    pub shot_type: String,
    pub composition_notes: String,
    pub audio_notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptDoc {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub language: String,
    pub idea: String,
    pub script_text: String,
    pub scenes: Vec<ScriptScene>,
    pub storyboard: Vec<StoryboardCard>,
    pub notes: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectVoiceoverSettings {
    pub project_id: String,
    pub enabled: bool,
    pub provider_id: Option<String>,
    pub voice_id: Option<String>,
    pub language: String,
    pub speed: f64,
    pub pitch: f64,
    pub volume: f64,
    pub target_duration_secs: Option<f64>,
    pub auto_subtitles: bool,
    pub sync_animations: bool,
    pub timing_mode: String,
    pub output_format: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioModelRecord {
    pub id: String,
    pub engine_id: String,
    pub name: String,
    pub version: String,
    pub revision: String,
    pub model_type: String,
    pub source_kind: String, // "managed" | "linked" | "copied"
    pub install_path: String,
    pub canonical_path: String,
    pub size_bytes: u64,
    pub sha256_manifest_json: String,
    pub license: String,
    pub commercial_ok: Option<bool>,
    pub source_repo: Option<String>,
    pub status: String,
    pub metadata_json: String,
    pub installed_at: String,
    pub last_used_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioVoiceProfile {
    pub id: String,
    pub name: String,
    pub engine_id: String,
    pub compatible_models: Vec<String>,
    pub language: String,
    pub voice_type: String, // "preset" | "cloned" | "designed" | "imported"
    pub reference_audio_path: Option<String>,
    pub managed_reference: bool,
    pub preview_audio_path: Option<String>,
    pub description: String,
    pub tags: Vec<String>,
    pub preset_params: serde_json::Value,
    pub favorite: bool,
    pub is_default: bool,
    pub storage_bytes: u64,
    pub created_at: String,
    pub last_used_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioAssetRecord {
    pub id: String,
    pub project_id: Option<String>,
    pub name: String,
    pub kind: String, // "generated" | "imported" | "edited" | "dubbed" | "sfx" | "music"
    pub file_path: String,
    pub engine_id: Option<String>,
    pub model_id: Option<String>,
    pub voice_id: Option<String>,
    pub duration_ms: i64,
    pub format: String,
    pub size_bytes: u64,
    pub metadata: serde_json::Value,
    pub created_at: String,
}
