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
    #[serde(default)]
    pub deadline_policy: Option<crate::agents::manifest::AgentDeadlinePolicy>,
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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ScriptProduction {
    pub objective: String,
    pub audience: String,
    pub platform: String,
    pub aspect_ratio: String,
    pub target_seconds: Option<f64>,
    pub writing_style: String,
    pub visual_style: String,
    pub motion_style: String,
    pub hook: String,
    pub call_to_action: String,
    pub sources: Vec<ScriptSource>,
    pub outline: String,
    pub scene_plans: BTreeMap<String, ScriptScenePlan>,
    pub voice: Option<ScriptVoice>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ScriptSource {
    pub id: String,
    pub title: String,
    pub url: String,
    pub notes: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ScriptScenePlan {
    pub on_screen_text: String,
    pub transition: String,
    pub notes: String,
    pub locked: bool,
    pub approved: bool,
    pub asset_paths: Vec<String>,
    pub source_ids: Vec<String>,
    pub subtitle_path: String,
    pub subtitle_timing: String,
    pub subtitle_voice_path: String,
    pub voice: Option<ScriptVoice>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptVoice {
    pub path: String,
    pub duration_ms: u64,
    pub source_text: String,
    #[serde(default)]
    pub words: Vec<crate::tts::types::TtsWordTiming>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptVersion {
    pub id: String,
    pub label: String,
    pub created_at: String,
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
    #[serde(default)]
    pub production: ScriptProduction,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMediaAssetRecord {
    pub id: String,
    pub project_id: String,
    pub source_url: String,
    pub provider_id: String,
    pub original_filename: String,
    pub local_path: String,
    pub relative_path: String,
    pub mime_type: String,
    pub file_size: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_secs: Option<f64>,
    pub content_hash: String,
    pub author: Option<String>,
    pub license: Option<String>,
    pub license_url: Option<String>,
    pub attribution: Option<String>,
    pub license_verified: bool,
    pub commercial_use: String, // "allowed" | "attribution_required" | "non_commercial" | "unknown"
    pub downloaded_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomMediaSearchProvider {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub endpoint_url: String,
    #[serde(default)]
    pub auth_header: Option<String>,
    #[serde(default = "default_results_path")]
    pub results_path: String,
    #[serde(default = "default_url_field")]
    pub url_field: String,
    #[serde(default = "default_title_field")]
    pub title_field: String,
    #[serde(default)]
    pub license_field: Option<String>,
    #[serde(default)]
    pub author_field: Option<String>,
    #[serde(default)]
    pub width_field: Option<String>,
    #[serde(default)]
    pub height_field: Option<String>,
    #[serde(default)]
    pub mime_field: Option<String>,
    #[serde(default)]
    pub secret_ref: Option<String>,
    #[serde(default)]
    pub has_secret: bool,
}

fn default_results_path() -> String {
    "results".into()
}
fn default_url_field() -> String {
    "url".into()
}
fn default_title_field() -> String {
    "title".into()
}
fn default_true() -> bool {
    true
}
fn default_max_download_mb() -> u64 {
    50
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaSearchSettings {
    #[serde(default = "default_true")]
    pub openverse_enabled: bool,
    #[serde(default = "default_true")]
    pub wikimedia_enabled: bool,
    #[serde(default = "default_true")]
    pub github_assets_enabled: bool,
    #[serde(default)]
    pub searxng_enabled: bool,
    #[serde(default)]
    pub searxng_base_url: String,
    #[serde(default)]
    pub searxng_auth_header: Option<String>,
    #[serde(default)]
    pub searxng_has_secret: bool,
    #[serde(default)]
    pub openverse_has_secret: bool,
    #[serde(default)]
    pub github_has_secret: bool,
    #[serde(default = "default_max_download_mb")]
    pub max_download_mb: u64,
    #[serde(default)]
    pub custom_providers: Vec<CustomMediaSearchProvider>,
}

impl Default for MediaSearchSettings {
    fn default() -> Self {
        Self {
            openverse_enabled: true,
            wikimedia_enabled: true,
            github_assets_enabled: true,
            searxng_enabled: false,
            searxng_base_url: String::new(),
            searxng_auth_header: None,
            searxng_has_secret: false,
            openverse_has_secret: false,
            github_has_secret: false,
            max_download_mb: default_max_download_mb(),
            custom_providers: Vec::new(),
        }
    }
}
