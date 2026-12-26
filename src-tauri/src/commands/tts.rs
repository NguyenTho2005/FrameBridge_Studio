//! Tauri IPC commands for Universal TTS Manager, provider manifests, voiceover settings,
//! audio validation, and subtitle-to-voice synthesis.
use crate::db::models::ProjectVoiceoverSettings;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::tts::audio_validate::{validate_audio_file, validate_narrated_video, NarratedVideoReport};
use crate::tts::discovery::{manifest_to_config, validate_provider_manifest};
use crate::tts::sub_to_voice::{generate_voice_from_subtitles, SubtitleToVoiceRequest, SubtitleToVoiceResult};
use crate::tts::types::{
    AudioQualityReport, TtsCapabilities, TtsConnectionTestResult, TtsDiscoveredProvider,
    TtsJobStatus, TtsProviderConfig, TtsProviderManifest, TtsSynthesisRequest, TtsSynthesisResult,
    TtsVoice, TTS_MANIFEST_SCHEMA_VERSION,
};
use chrono::Utc;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;
use tauri::State;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveTtsProviderInput {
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
    #[serde(default)]
    pub start_stop_approved: bool,
    #[serde(default)]
    pub external_transfer_approved: bool,
    #[serde(default)]
    pub voice_clone_consent: bool,
    pub timeout_secs: Option<u64>,
    pub default_voice: Option<String>,
    pub default_language: Option<String>,
    pub output_format: Option<String>,
    #[serde(default)]
    pub extra_headers: BTreeMap<String, String>,
    pub auth_header: Option<String>,
    pub api_key: Option<String>,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

fn resolve_saved_or_discovered(
    state: &AppState,
    provider_id: &str,
) -> AppResult<TtsProviderConfig> {
    if let Some(cfg) = state.db.get_tts_provider(provider_id, &state.secrets)? {
        return Ok(cfg);
    }
    if let Some(cfg) = crate::tts::discovery::load_manifest_config_by_id(&state.paths.config_dir, provider_id) {
        return Ok(cfg);
    }
    let discovered = state.tts.discover(&state.paths.config_dir);
    if let Some(d) = discovered
        .into_iter()
        .find(|d| d.id == provider_id || d.provider_type == provider_id)
    {
        let now = Utc::now().to_rfc3339();
        return Ok(TtsProviderConfig {
            id: d.id,
            name: d.name,
            provider_type: d.provider_type,
            schema_version: TTS_MANIFEST_SCHEMA_VERSION.into(),
            endpoint_url: d.endpoint_url,
            executable_path: d.executable_path,
            working_dir: d.working_dir,
            args_template: vec![],
            voice_list_args: vec![],
            model_path: d.model_path,
            start_command: vec![],
            stop_command: vec![],
            start_stop_approved: false,
            external_transfer_approved: false,
            voice_clone_consent: false,
            timeout_secs: 120,
            default_voice: None,
            default_language: "vi-VN".into(),
            output_format: "wav".into(),
            extra_headers: BTreeMap::new(),
            auth_header: None,
            secret_ref: None,
            has_secret: false,
            is_default: false,
            enabled: true,
            created_at: now.clone(),
            updated_at: now,
        });
    }
    Err(AppError::NotFound(format!("TTS provider '{provider_id}' not found")))
}

#[tauri::command]
pub async fn tts_discover_providers(
    state: State<'_, AppState>,
) -> AppResult<Vec<TtsDiscoveredProvider>> {
    let config_dir = state.paths.config_dir.clone();
    let tts = state.tts.clone();
    tokio::task::spawn_blocking(move || tts.discover(&config_dir))
        .await
        .map_err(|e| AppError::Internal(format!("TTS discovery failed: {e}")))
}

#[tauri::command]
pub fn tts_list_providers(state: State<'_, AppState>) -> AppResult<Vec<TtsProviderConfig>> {
    state.db.list_tts_providers(&state.secrets)
}

#[tauri::command]
pub async fn tts_save_provider(
    state: State<'_, AppState>,
    input: SaveTtsProviderInput,
) -> AppResult<TtsProviderConfig> {
    let trimmed = input.name.trim();
    if trimmed.is_empty() {
        return Err(AppError::Validation("Provider name is required".into()));
    }
    let manifest_check = TtsProviderManifest {
        schema_version: TTS_MANIFEST_SCHEMA_VERSION.into(),
        id: input.id.clone(),
        name: trimmed.into(),
        provider_type: input.provider_type.clone(),
        endpoint_url: input.endpoint_url.clone(),
        executable_path: input.executable_path.clone(),
        working_dir: input.working_dir.clone(),
        args_template: input.args_template.clone(),
        voice_list_args: input.voice_list_args.clone(),
        model_path: input.model_path.clone(),
        start_command: input.start_command.clone(),
        stop_command: input.stop_command.clone(),
        timeout_secs: input.timeout_secs.unwrap_or(120),
        default_voice: input.default_voice.clone(),
        default_language: input.default_language.clone().unwrap_or_else(|| "vi-VN".into()),
        output_format: input.output_format.clone().unwrap_or_else(|| "wav".into()),
        auth_header: input.auth_header.clone(),
        extra_headers: input.extra_headers.clone(),
        capabilities: None,
    };
    validate_provider_manifest(&manifest_check)?;

    let id = input
        .id
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let existing = state.db.get_tts_provider(&id, &state.secrets)?;
    let secret_ref = existing
        .as_ref()
        .and_then(|p| p.secret_ref.clone())
        .or_else(|| {
            input
                .api_key
                .as_deref()
                .is_some_and(|k| !k.trim().is_empty())
                .then(|| format!("tts_{}", uuid::Uuid::new_v4()))
        });
    if let (Some(ref sref), Some(ref key)) = (&secret_ref, &input.api_key) {
        if !key.trim().is_empty() {
            state.secrets.set(sref, key.trim())?;
        }
    }
    let now = Utc::now().to_rfc3339();
    let cfg = TtsProviderConfig {
        id,
        name: trimmed.into(),
        provider_type: input.provider_type.trim().to_ascii_lowercase(),
        schema_version: TTS_MANIFEST_SCHEMA_VERSION.into(),
        endpoint_url: input.endpoint_url.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        executable_path: input.executable_path.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        working_dir: input.working_dir.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        args_template: input.args_template,
        voice_list_args: input.voice_list_args,
        model_path: input.model_path.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        start_command: input.start_command,
        stop_command: input.stop_command,
        start_stop_approved: input.start_stop_approved,
        external_transfer_approved: input.external_transfer_approved,
        voice_clone_consent: input.voice_clone_consent,
        timeout_secs: input.timeout_secs.unwrap_or(120),
        default_voice: input.default_voice.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        default_language: input.default_language.unwrap_or_else(|| "vi-VN".into()),
        output_format: input.output_format.unwrap_or_else(|| "wav".into()),
        extra_headers: input.extra_headers,
        auth_header: input.auth_header.filter(|s| !s.trim().is_empty()),
        has_secret: secret_ref.as_deref().is_some_and(|k| state.secrets.has(k)),
        secret_ref,
        is_default: input.is_default,
        enabled: input.enabled,
        created_at: existing.as_ref().map(|e| e.created_at.clone()).unwrap_or_else(|| now.clone()),
        updated_at: now,
    };
    state.db.upsert_tts_provider(&cfg)?;
    state.tts.invalidate_voice_cache(Some(&cfg.id)).await;
    Ok(cfg)
}

#[tauri::command]
pub async fn tts_delete_provider(state: State<'_, AppState>, provider_id: String) -> AppResult<()> {
    state.db.delete_tts_provider(&provider_id, &state.secrets)?;
    state.tts.invalidate_voice_cache(Some(&provider_id)).await;
    Ok(())
}

#[tauri::command]
pub async fn tts_import_provider_manifest(
    state: State<'_, AppState>,
    manifest_json: String,
    save_to_config_dir: Option<bool>,
) -> AppResult<TtsProviderConfig> {
    let manifest: TtsProviderManifest = serde_json::from_str(&manifest_json)
        .map_err(|e| AppError::Validation(format!("Invalid TTS manifest JSON: {e}")))?;
    let cfg = manifest_to_config(&manifest)?;
    if save_to_config_dir.unwrap_or(true) {
        let dir = state.paths.config_dir.join("tts-providers");
        std::fs::create_dir_all(&dir)?;
        let file_name = format!("{}.json", cfg.id.replace(['/', '\\', ' '], "_"));
        std::fs::write(dir.join(file_name), serde_json::to_string_pretty(&manifest)?)?;
    }
    state.db.upsert_tts_provider(&cfg)?;
    state.tts.invalidate_voice_cache(Some(&cfg.id)).await;
    Ok(cfg)
}

#[tauri::command]
pub fn tts_export_provider_manifest(
    state: State<'_, AppState>,
    provider_id: String,
) -> AppResult<String> {
    let cfg = resolve_saved_or_discovered(&state, &provider_id)?;
    let manifest = TtsProviderManifest {
        schema_version: cfg.schema_version,
        id: Some(cfg.id),
        name: cfg.name,
        provider_type: cfg.provider_type,
        endpoint_url: cfg.endpoint_url,
        executable_path: cfg.executable_path,
        working_dir: cfg.working_dir,
        args_template: cfg.args_template,
        voice_list_args: cfg.voice_list_args,
        model_path: cfg.model_path,
        start_command: cfg.start_command,
        stop_command: cfg.stop_command,
        timeout_secs: cfg.timeout_secs,
        default_voice: cfg.default_voice,
        default_language: cfg.default_language,
        output_format: cfg.output_format,
        auth_header: cfg.auth_header,
        extra_headers: cfg.extra_headers,
        capabilities: None,
    };
    Ok(serde_json::to_string_pretty(&manifest)?)
}

#[tauri::command]
pub async fn tts_test_connection(
    state: State<'_, AppState>,
    provider_id: String,
) -> AppResult<TtsConnectionTestResult> {
    let cfg = resolve_saved_or_discovered(&state, &provider_id)?;
    Ok(state.tts.test_connection(&cfg, &state.secrets).await)
}

#[tauri::command]
pub async fn tts_get_capabilities(
    state: State<'_, AppState>,
    provider_id: String,
) -> AppResult<TtsCapabilities> {
    let cfg = resolve_saved_or_discovered(&state, &provider_id)?;
    Ok(state.tts.capabilities(&cfg, &state.secrets).await)
}

#[tauri::command]
pub async fn tts_list_voices(
    state: State<'_, AppState>,
    provider_id: String,
    force_refresh: Option<bool>,
) -> AppResult<Vec<TtsVoice>> {
    let cfg = resolve_saved_or_discovered(&state, &provider_id)?;
    state
        .tts
        .list_voices_with_options(&cfg, &state.secrets, force_refresh.unwrap_or(false))
        .await
}

#[tauri::command]
pub async fn tts_list_languages(
    state: State<'_, AppState>,
    provider_id: String,
) -> AppResult<Vec<String>> {
    let cfg = resolve_saved_or_discovered(&state, &provider_id)?;
    let voices = state.tts.list_voices(&cfg, &state.secrets).await?;
    let mut langs: Vec<String> = voices.into_iter().map(|v| v.language).collect();
    langs.sort();
    langs.dedup();
    Ok(langs)
}

#[tauri::command]
pub async fn tts_preview_voice(
    state: State<'_, AppState>,
    provider_id: String,
    voice_id: Option<String>,
    language: Option<String>,
    text: Option<String>,
    speed: Option<f64>,
    pitch: Option<f64>,
    volume: Option<f64>,
) -> AppResult<TtsSynthesisResult> {
    let cfg = resolve_saved_or_discovered(&state, &provider_id)?;
    let sample = text
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Xin chào, đây là giọng đọc thử nghiệm từ FrameBridge Studio.".into());
    let req = TtsSynthesisRequest {
        provider_id: cfg.id.clone(),
        text: sample,
        voice_id,
        language,
        speed,
        pitch,
        volume,
        output_format: Some("wav".into()),
        output_path: Some(
            state
                .paths
                .previews_dir
                .join(format!("tts_preview_{}.wav", uuid::Uuid::new_v4()))
                .to_string_lossy()
                .into_owned(),
        ),
        bypass_cache: false,
    };
    let res = state.tts.synthesize(&cfg, &state.secrets, &req, None, None).await;
    crate::engines::media_probe::prune_preview_files(
        &state.paths.previews_dir,
        "tts_preview_",
        ".wav",
        24,
        64 * 1024 * 1024,
    );
    res
}

#[tauri::command]
pub async fn tts_generate_audio(
    state: State<'_, AppState>,
    req: TtsSynthesisRequest,
) -> AppResult<TtsSynthesisResult> {
    let _permit = state.db.speech_permit("audio-studio").await?;
    let cfg = resolve_saved_or_discovered(&state, &req.provider_id)?;
    state.tts.synthesize(&cfg, &state.secrets, &req, None, None).await
}

#[tauri::command]
pub async fn tts_generate_from_subtitles(
    state: State<'_, AppState>,
    req: SubtitleToVoiceRequest,
) -> AppResult<SubtitleToVoiceResult> {
    let _permit = state.db.speech_permit("audio-studio").await?;
    let cfg = resolve_saved_or_discovered(&state, &req.provider_id)?;
    generate_voice_from_subtitles(&state.tts, &cfg, &state.secrets, &req).await
}

#[tauri::command]
pub async fn tts_get_job_status(
    state: State<'_, AppState>,
    job_id: String,
) -> AppResult<Option<TtsJobStatus>> {
    Ok(state.tts.get_job_status(&job_id).await)
}

#[tauri::command]
pub async fn tts_cancel_job(state: State<'_, AppState>, job_id: String) -> AppResult<bool> {
    Ok(state.tts.cancel_job(&job_id).await)
}

#[tauri::command]
pub async fn tts_validate_audio(path: String) -> AppResult<AudioQualityReport> {
    tokio::task::spawn_blocking(move || validate_audio_file(Path::new(&path)))
        .await
        .map_err(|e| AppError::Internal(format!("Audio validation worker failed: {e}")))
}

#[tauri::command]
pub async fn tts_validate_video_audio(
    path: String,
    intentional_silent: Option<bool>,
) -> AppResult<NarratedVideoReport> {
    tokio::task::spawn_blocking(move || {
        validate_narrated_video(Path::new(&path), intentional_silent.unwrap_or(false))
    })
    .await
    .map_err(|e| AppError::Internal(format!("Video audio validation worker failed: {e}")))?
}

#[tauri::command]
pub async fn tts_start_service(state: State<'_, AppState>, provider_id: String) -> AppResult<String> {
    let cfg = resolve_saved_or_discovered(&state, &provider_id)?;
    state.tts.start_service(&cfg).await
}

#[tauri::command]
pub async fn tts_stop_service(state: State<'_, AppState>, provider_id: String) -> AppResult<String> {
    let cfg = resolve_saved_or_discovered(&state, &provider_id)?;
    state.tts.stop_service(&cfg).await
}

#[tauri::command]
pub fn tts_get_project_settings(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<ProjectVoiceoverSettings> {
    if let Some(existing) = state.db.get_project_voiceover_settings(&project_id)? {
        return Ok(existing);
    }
    Ok(ProjectVoiceoverSettings {
        project_id,
        enabled: false,
        provider_id: None,
        voice_id: None,
        language: "vi-VN".into(),
        speed: 1.0,
        pitch: 0.0,
        volume: 1.0,
        target_duration_secs: None,
        auto_subtitles: true,
        sync_animations: true,
        timing_mode: "voice_driven".into(),
        output_format: "wav".into(),
        updated_at: Utc::now().to_rfc3339(),
    })
}

#[tauri::command]
pub fn tts_save_project_settings(
    state: State<'_, AppState>,
    mut settings: ProjectVoiceoverSettings,
) -> AppResult<ProjectVoiceoverSettings> {
    settings.speed = settings.speed.clamp(0.5, 2.0);
    settings.pitch = settings.pitch.clamp(-100.0, 100.0);
    settings.volume = settings.volume.clamp(0.0, 2.0);
    settings.updated_at = Utc::now().to_rfc3339();
    state.db.save_project_voiceover_settings(&settings)?;
    Ok(settings)
}

#[tauri::command]
pub async fn tts_generate_project_voiceover(
    state: State<'_, AppState>,
    project_id: String,
    provider_id: String,
    text: String,
    voice_id: Option<String>,
    language: Option<String>,
    speed: Option<f64>,
    pitch: Option<f64>,
    volume: Option<f64>,
    output_format: Option<String>,
) -> AppResult<TtsSynthesisResult> {
    let _permit = state.db.speech_permit(&project_id).await?;
    let proj = state
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let vo_dir = Path::new(&proj.root_path).join("assets/voiceover");
    std::fs::create_dir_all(&vo_dir)?;
    let fmt = output_format.unwrap_or_else(|| "wav".into());
    let dest = vo_dir.join(format!("narration_{}_{}.{}", Utc::now().format("%Y%m%d_%H%M%S"), uuid::Uuid::new_v4(), fmt));
    let cfg = resolve_saved_or_discovered(&state, &provider_id)?;
    let req = TtsSynthesisRequest {
        provider_id: cfg.id.clone(),
        text,
        voice_id,
        language,
        speed,
        pitch,
        volume,
        output_format: Some(fmt),
        output_path: Some(dest.to_string_lossy().into_owned()),
        bypass_cache: false,
    };
    state.tts.synthesize(&cfg, &state.secrets, &req, None, None).await
}
