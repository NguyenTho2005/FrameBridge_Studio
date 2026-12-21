//! Versioned types & manifest schemas for FrameBridge Universal TTS Manager.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const TTS_MANIFEST_SCHEMA_VERSION: &str = "1.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TtsProviderType {
    Zerotts,
    EdgeTts,
    Piper,
    Kokoro,
    CustomCli,
    CustomHttp,
    Skill,
}

impl TtsProviderType {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "zerotts" | "zero_tts" | "zero-tts" => Self::Zerotts,
            "edge_tts" | "edge-tts" | "edgetts" => Self::EdgeTts,
            "piper" => Self::Piper,
            "kokoro" => Self::Kokoro,
            "custom_http" | "http" | "rest" => Self::CustomHttp,
            "skill" => Self::Skill,
            _ => Self::CustomCli,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Zerotts => "zerotts",
            Self::EdgeTts => "edge_tts",
            Self::Piper => "piper",
            Self::Kokoro => "kokoro",
            Self::CustomCli => "custom_cli",
            Self::CustomHttp => "custom_http",
            Self::Skill => "skill",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TimingMode {
    PreserveSubtitle,
    #[default]
    VoiceDriven,
    Hybrid,
}

impl TimingMode {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "preserve_subtitle" | "preserve" | "subtitle" => Self::PreserveSubtitle,
            "hybrid" => Self::Hybrid,
            _ => Self::VoiceDriven,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::PreserveSubtitle => "preserve_subtitle",
            Self::VoiceDriven => "voice_driven",
            Self::Hybrid => "hybrid",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsProviderConfig {
    pub id: String,
    pub name: String,
    pub provider_type: String,
    #[serde(default = "default_schema_version")]
    pub schema_version: String,
    #[serde(default)]
    pub endpoint_url: Option<String>,
    #[serde(default)]
    pub executable_path: Option<String>,
    #[serde(default)]
    pub working_dir: Option<String>,
    #[serde(default)]
    pub args_template: Vec<String>,
    #[serde(default)]
    pub voice_list_args: Vec<String>,
    #[serde(default)]
    pub model_path: Option<String>,
    #[serde(default)]
    pub start_command: Vec<String>,
    #[serde(default)]
    pub stop_command: Vec<String>,
    #[serde(default)]
    pub start_stop_approved: bool,
    #[serde(default)]
    pub external_transfer_approved: bool,
    #[serde(default)]
    pub voice_clone_consent: bool,
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,
    #[serde(default)]
    pub default_voice: Option<String>,
    #[serde(default = "default_lang")]
    pub default_language: String,
    #[serde(default = "default_format")]
    pub output_format: String,
    #[serde(default)]
    pub extra_headers: BTreeMap<String, String>,
    #[serde(default)]
    pub auth_header: Option<String>,
    #[serde(default)]
    pub secret_ref: Option<String>,
    #[serde(default)]
    pub has_secret: bool,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

fn default_schema_version() -> String {
    TTS_MANIFEST_SCHEMA_VERSION.into()
}
fn default_timeout_secs() -> u64 {
    120
}
fn default_lang() -> String {
    "vi-VN".into()
}
fn default_format() -> String {
    "wav".into()
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsProviderManifest {
    pub schema_version: String,
    pub id: Option<String>,
    pub name: String,
    pub provider_type: String,
    pub endpoint_url: Option<String>,
    pub executable_path: Option<String>,
    pub working_dir: Option<String>,
    #[serde(default)]
    pub args_template: Vec<String>,
    #[serde(default)]
    pub voice_list_args: Vec<String>,
    pub model_path: Option<String>,
    #[serde(default)]
    pub start_command: Vec<String>,
    #[serde(default)]
    pub stop_command: Vec<String>,
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,
    pub default_voice: Option<String>,
    #[serde(default = "default_lang")]
    pub default_language: String,
    #[serde(default = "default_format")]
    pub output_format: String,
    #[serde(default)]
    pub auth_header: Option<String>,
    #[serde(default)]
    pub extra_headers: BTreeMap<String, String>,
    #[serde(default)]
    pub capabilities: Option<TtsCapabilities>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TtsCapabilities {
    pub installed: bool,
    pub running: bool,
    pub supports_voice_discovery: bool,
    pub supports_language_discovery: bool,
    pub supports_model_discovery: bool,
    pub supports_vietnamese: bool,
    pub supports_speed: bool,
    pub supports_pitch: bool,
    pub supports_volume: bool,
    pub supports_timestamps: bool,
    pub timestamp_source: String, // "none" | "tts_native" | "vtt_cue" | "forced_alignment" | "asr_alignment"
    pub supports_streaming: bool,
    pub supports_cancellation: bool,
    pub supports_service_control: bool,
    pub requires_network: bool,
    pub output_formats: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsDiscoveredProvider {
    pub id: String,
    pub name: String,
    pub provider_type: String,
    pub status: String, // "ready" | "running" | "stopped" | "not_installed" | "missing_model" | "manifest"
    pub executable_path: Option<String>,
    pub endpoint_url: Option<String>,
    pub working_dir: Option<String>,
    pub model_path: Option<String>,
    pub detail: String,
    pub capabilities: TtsCapabilities,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsVoice {
    pub id: String,
    pub name: String,
    pub language: String,
    pub gender: Option<String>,
    pub style: Option<String>,
    pub local: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsConnectionTestResult {
    pub ok: bool,
    pub status: String,
    pub message: String,
    pub latency_ms: u64,
    pub capabilities: TtsCapabilities,
    pub voices_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsWordTiming {
    pub word: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub timing_source: String, // "tts_native" | "forced_alignment" | "asr_alignment" | "segment_only"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioQualityReport {
    pub path: String,
    pub exists: bool,
    pub size_bytes: u64,
    pub valid_format: bool,
    pub codec: Option<String>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u32>,
    pub duration_secs: f64,
    pub mean_volume_db: Option<f64>,
    pub max_volume_db: Option<f64>,
    pub is_silent: bool,
    pub is_clipped: bool,
    pub start_time_secs: f64,
    pub ok: bool,
    pub issues: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsSynthesisRequest {
    pub provider_id: String,
    pub text: String,
    pub voice_id: Option<String>,
    pub language: Option<String>,
    pub speed: Option<f64>,
    pub pitch: Option<f64>,
    pub volume: Option<f64>,
    pub output_format: Option<String>,
    pub output_path: Option<String>,
    #[serde(default)]
    pub bypass_cache: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsSynthesisResult {
    pub job_id: String,
    pub provider_id: String,
    pub provider_name: String,
    pub voice_id: String,
    pub audio_path: String,
    pub format: String,
    pub duration_ms: i64,
    pub cached: bool,
    pub timing_source: String,
    pub words: Vec<TtsWordTiming>,
    pub quality: AudioQualityReport,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsJobStatus {
    pub job_id: String,
    pub status: String, // "queued" | "running" | "completed" | "failed" | "cancelled"
    pub progress: f64,
    pub completed_segments: usize,
    pub total_segments: usize,
    pub message: String,
    pub error: Option<String>,
    pub output_path: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsProgressEvent {
    pub job_id: String,
    pub status: String,
    pub progress: f64,
    pub completed_segments: usize,
    pub total_segments: usize,
    pub message: String,
}
