//! Versioned types & contracts for FrameBridge Universal AI Audio Studio (`v1.5.0`).
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const AUDIO_STUDIO_SCHEMA_VERSION: &str = "1.0";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioEngineCapabilities {
    pub tts: bool,
    pub stt: bool,
    pub voice_cloning: bool,
    pub voice_design: bool,
    pub voice_conversion: bool,
    pub forced_alignment: bool,
    pub audio_enhancement: bool,
    pub dubbing: bool,
    pub music_generation: bool,
    pub vietnamese_tts: bool,
    pub english_tts: bool,
    pub multi_speaker: bool,
    pub timestamps: bool,
    pub streaming: bool,
    pub speed_control: bool,
    pub pitch_control: bool,
    pub emotion_control: bool,
    pub offline: bool,
    pub cpu: bool,
    pub cuda: bool,
    pub vulkan: bool,
    pub rocm: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioCatalogModel {
    pub id: String,
    pub engine_id: String,
    pub engine_name: String,
    pub name: String,
    pub version: String,
    pub revision: String,
    pub model_type: String, // "tts" | "stt" | "alignment" | "voice_cloning" | "voice_design" | "music" | "enhancement"
    pub description: String,
    pub supported_languages: Vec<String>,
    pub capabilities: AudioEngineCapabilities,
    pub download_size_bytes: u64,
    pub installed_size_bytes: u64,
    pub temp_disk_required_bytes: u64,
    pub runtime_dep_size_bytes: u64,
    pub estimated_ram_mb: Option<u64>,
    pub estimated_vram_mb: Option<u64>,
    pub min_vram_mb: Option<u64>,
    pub cpu_compatible: bool,
    pub gpu_compatible: bool,
    pub compatibility_note: String,
    pub license: String,
    pub commercial_ok: Option<bool>,
    pub source_repo: String,
    pub model_source: String, // "huggingface" | "direct" | "online_cli" | "local"
    pub hf_repo_id: Option<String>,
    pub hf_files: Vec<String>,
    pub direct_urls: Vec<String>,
    pub required_runtime: Option<String>, // "zerotts" | "faster_whisper" | "pytorch" | "whisper_cpp" | "edge_tts" | null
    pub status: String,
    pub available_update_version: Option<String>,
    pub last_used_at: Option<String>,
    pub storage_location: Option<String>,
    pub source_kind: Option<String>, // "managed" | "linked" | "copied" | "online"
    pub workspace_refs: Vec<String>,
    pub is_default: bool,
    pub runtime_installed: bool,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadPreflightReport {
    pub model_id: String,
    pub model_name: String,
    pub already_installed: bool,
    pub runtime_name: Option<String>,
    pub runtime_already_installed: bool,
    pub download_bytes: u64,
    pub installed_bytes: u64,
    pub temp_space_bytes: u64,
    pub runtime_bytes: u64,
    pub total_required_bytes: u64,
    pub available_disk_bytes: u64,
    pub disk_ok: bool,
    pub hardware_ok: bool,
    pub hardware_warnings: Vec<String>,
    pub license: String,
    pub commercial_ok: Option<bool>,
    pub source_repo: String,
    pub storage_dir: String,
    pub can_proceed: bool,
    pub block_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDownloadProgress {
    pub model_id: String,
    pub status: String, // "downloading" | "paused" | "installing" | "verifying" | "ready" | "cancelled" | "error"
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub speed_bytes_per_sec: f64,
    pub eta_secs: Option<u64>,
    pub current_file: String,
    pub progress: f64,
    pub message: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDeletePreview {
    pub model_id: String,
    pub name: String,
    pub install_path: String,
    pub source_kind: String,
    pub logical_size_bytes: u64,
    pub reclaimable_bytes: u64,
    pub active_jobs: usize,
    pub is_loaded: bool,
    pub workspace_refs: Vec<String>,
    pub shared_with_other_workspaces: bool,
    pub is_external_link: bool,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDeleteResult {
    pub model_id: String,
    pub deleted_files: bool,
    pub unlinked_only: bool,
    pub previous_bytes: u64,
    pub remaining_bytes: u64,
    pub reclaimed_bytes: u64,
    pub preserved_user_assets: bool,
    pub remaining_refs: Vec<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareStatus {
    pub cpu_model: String,
    pub cpu_cores: usize,
    pub cpu_usage_pct: Option<f64>,
    pub ram_total_bytes: u64,
    pub ram_available_bytes: u64,
    pub process_rss_bytes: u64,
    pub process_pss_bytes: u64,
    pub gpu_name: Option<String>,
    pub vram_total_mb: Option<u64>,
    pub vram_used_mb: Option<u64>,
    pub vram_free_mb: Option<u64>,
    pub gpu_utilization_pct: Option<f64>,
    pub cuda_detected: bool,
    pub cuda_runtime_ready: bool,
    pub vulkan_detected: bool,
    pub rocm_detected: bool,
    pub available_accelerators: Vec<String>,
    pub active_workers: Vec<ActiveWorkerInfo>,
    pub memory_policy: String, // "low_memory" | "balanced" | "keep_warm"
    pub idle_timeout_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveWorkerInfo {
    pub model_id: String,
    pub engine_id: String,
    pub pid: Option<u32>,
    pub state: String, // "loading" | "ready" | "running" | "idle" | "unloading"
    pub device: String,
    pub rss_mb: f64,
    pub pss_mb: f64,
    pub load_time_ms: u64,
    pub last_gen_ms: Option<u64>,
    pub idle_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageEntry {
    pub id: String,
    pub label: String,
    pub category: String, // "models" | "runtimes" | "voices" | "generated" | "cache" | "app" | "external"
    pub path: String,
    pub size_bytes: u64,
    pub reclaimable_bytes: u64,
    pub is_user_data: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageBreakdown {
    pub storage_root: String,
    pub cache_root: String,
    pub app_installed_bytes: u64,
    pub model_weights_bytes: u64,
    pub runtimes_bytes: u64,
    pub voices_bytes: u64,
    pub generated_audio_bytes: u64,
    pub download_cache_bytes: u64,
    pub partial_downloads_bytes: u64,
    pub old_revisions_bytes: u64,
    pub waveform_cache_bytes: u64,
    pub temporary_bytes: u64,
    pub logs_bytes: u64,
    pub total_managed_bytes: u64,
    pub total_reclaimable_bytes: u64,
    pub available_disk_bytes: u64,
    pub entries: Vec<StorageEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupReport {
    pub dry_run: bool,
    pub categories: Vec<String>,
    pub removed_items: usize,
    pub reclaimable_bytes: u64,
    pub reclaimed_bytes: u64,
    pub details: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioAnalysisReport {
    pub path: String,
    pub duration_secs: f64,
    pub codec: Option<String>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u32>,
    pub size_bytes: u64,
    pub mean_volume_db: Option<f64>,
    pub max_volume_db: Option<f64>,
    pub integrated_lufs: Option<f64>,
    pub loudness_range: Option<f64>,
    pub true_peak_db: Option<f64>,
    pub is_silent: bool,
    pub is_clipped: bool,
    pub silence_segments: Vec<SilenceSpan>,
    pub waveform_peaks: Vec<f32>,
    pub issues: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SilenceSpan {
    pub start_secs: f64,
    pub end_secs: f64,
    pub duration_secs: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SttWord {
    pub word: String,
    pub start_secs: f64,
    pub end_secs: f64,
    pub probability: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SttSegment {
    pub id: usize,
    pub start_secs: f64,
    pub end_secs: f64,
    pub text: String,
    pub words: Vec<SttWord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SttTranscriptionResult {
    pub source_path: String,
    pub model_id: String,
    pub language: String,
    pub duration_secs: f64,
    pub elapsed_ms: u64,
    pub timing_source: String, // "asr_alignment" | "segment_only"
    pub full_text: String,
    pub segments: Vec<SttSegment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomAudioEngineManifest {
    pub schema_version: String,
    pub id: String,
    pub name: String,
    pub version: String,
    pub engine_kind: String, // "tts" | "stt" | "alignment" | "enhancement" | "music" | "custom"
    pub transport: String,   // "cli" | "http" | "json_rpc" | "mcp"
    pub executable_path: Option<String>,
    pub endpoint_url: Option<String>,
    pub model_dir: Option<String>,
    #[serde(default)]
    pub args_template: Vec<String>,
    #[serde(default)]
    pub health_check_args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default = "default_timeout")]
    pub timeout_secs: u64,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub device_support: Vec<String>,
    #[serde(default)]
    pub cancellation_supported: bool,
    #[serde(default)]
    pub notes: String,
}

fn default_timeout() -> u64 {
    120
}
