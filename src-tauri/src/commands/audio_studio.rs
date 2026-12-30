//! Tauri IPC commands for FrameBridge Studio v1.5.0 Audio Studio.
use crate::audio_studio::agent_bridge::{audio_tool_definitions, invoke_audio_tool, AudioToolContext};
use crate::audio_studio::custom_engines::{
    delete_custom_engine, import_custom_engine, list_custom_engines,
};
use crate::audio_studio::editor::{
    analyze_audio_file, extract_audio_from_media, mix_audio_tracks, process_audio_edit,
    AudioEditRequest, AudioEditResult, AudioMixTrack,
};
use crate::audio_studio::model_manager::{
    build_preflight, import_local_model, preview_delete_model, verify_installed_model,
};
use crate::audio_studio::storage::{
    cleanup_audio_storage, dir_size_bytes, migrate_storage_location, resolve_audio_storage_root,
};
use crate::audio_studio::stt::{export_stt_subtitles, parse_whisper_json};
use crate::audio_studio::types::{
    AudioAnalysisReport, AudioCatalogModel, CleanupReport, CustomAudioEngineManifest,
    DownloadPreflightReport, HardwareStatus, ModelDeletePreview, ModelDeleteResult,
    StorageBreakdown, SttTranscriptionResult,
};
use crate::db::models::{AudioAssetRecord, AudioModelRecord, AudioVoiceProfile};
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

// ---------- Catalog & Model Lifecycle ----------

#[tauri::command]
pub async fn audio_list_catalog(state: State<'_, AppState>) -> AppResult<Vec<AudioCatalogModel>> {
    Ok(state.audio.list_catalog(&state.paths, &state.db).await)
}

#[tauri::command]
pub fn audio_model_download_preflight(
    state: State<'_, AppState>,
    model_id: String,
    install_runtime: Option<bool>,
) -> AppResult<DownloadPreflightReport> {
    build_preflight(
        &state.paths,
        &state.db,
        &model_id,
        install_runtime.unwrap_or(true),
    )
}

#[tauri::command]
pub async fn audio_model_download_start(
    app: AppHandle,
    state: State<'_, AppState>,
    model_id: String,
    install_runtime: Option<bool>,
    workspace_id: Option<String>,
) -> AppResult<AudioModelRecord> {
    let paths = Arc::clone(&state.paths);
    let db = Arc::clone(&state.db);
    let ws = workspace_id.unwrap_or_else(|| "audio-studio".into());
    state
        .audio
        .start_download(
            paths,
            db,
            model_id,
            install_runtime.unwrap_or(true),
            ws,
            move |progress| {
                let _ = app.emit("audio:model-download-progress", &progress);
            },
        )
        .await
}

#[tauri::command]
pub async fn audio_model_download_pause(
    state: State<'_, AppState>,
    model_id: String,
) -> AppResult<bool> {
    Ok(state.audio.pause_download(&model_id).await)
}

#[tauri::command]
pub async fn audio_model_download_resume(
    state: State<'_, AppState>,
    model_id: String,
) -> AppResult<bool> {
    Ok(state.audio.resume_download(&model_id).await)
}

#[tauri::command]
pub async fn audio_model_download_cancel(
    state: State<'_, AppState>,
    model_id: String,
) -> AppResult<bool> {
    Ok(state.audio.cancel_download(&model_id).await)
}

#[tauri::command]
pub async fn audio_model_delete_preview(
    state: State<'_, AppState>,
    model_id: String,
    workspace_id: Option<String>,
) -> AppResult<ModelDeletePreview> {
    let is_loaded = state.audio.workers.is_loaded(&model_id).await;
    let active_jobs = state.audio.workers.active_job_count(&model_id).await;
    preview_delete_model(
        &state.paths,
        &state.db,
        &model_id,
        workspace_id.as_deref(),
        is_loaded,
        active_jobs,
    )
}

#[tauri::command]
pub async fn audio_model_delete(
    state: State<'_, AppState>,
    model_id: String,
    workspace_id: Option<String>,
    delete_external_files: Option<bool>,
    cancel_active_jobs: Option<bool>,
) -> AppResult<ModelDeleteResult> {
    state
        .audio
        .delete_model_safe(
            &state.paths,
            &state.db,
            &model_id,
            workspace_id.as_deref(),
            delete_external_files.unwrap_or(false),
            cancel_active_jobs.unwrap_or(false),
        )
        .await
}

#[tauri::command]
pub fn audio_model_verify(state: State<'_, AppState>, model_id: String) -> AppResult<Value> {
    verify_installed_model(&state.db, &model_id)
}

#[tauri::command]
pub fn audio_model_import_local(
    state: State<'_, AppState>,
    source_path: String,
    model_id: String,
    name: String,
    engine_id: String,
    model_type: String,
    copy_into_managed: Option<bool>,
    workspace_id: Option<String>,
) -> AppResult<AudioModelRecord> {
    import_local_model(
        &state.paths,
        &state.db,
        Path::new(&source_path),
        &model_id,
        &name,
        &engine_id,
        &model_type,
        copy_into_managed.unwrap_or(false),
        workspace_id.as_deref().unwrap_or("audio-studio"),
    )
}

#[tauri::command]
pub async fn audio_model_load(
    state: State<'_, AppState>,
    model_id: String,
    device: Option<String>,
) -> AppResult<Value> {
    state
        .audio
        .load_model(&state.paths, &state.db, &model_id, device.as_deref())
        .await
}

#[tauri::command]
pub async fn audio_model_unload(state: State<'_, AppState>, model_id: String) -> AppResult<bool> {
    Ok(state.audio.unload_model(&model_id).await)
}

// ---------- Hardware, Storage & Settings ----------

#[tauri::command]
pub async fn audio_hardware_status(
    state: State<'_, AppState>,
    force_refresh: Option<bool>,
) -> AppResult<HardwareStatus> {
    Ok(state
        .audio
        .hardware_status_with_refresh(&state.paths, &state.db, force_refresh.unwrap_or(false))
        .await)
}

#[tauri::command]
pub fn audio_storage_breakdown(state: State<'_, AppState>) -> AppResult<StorageBreakdown> {
    Ok(state.audio.storage_breakdown(&state.paths, &state.db))
}

#[tauri::command]
pub fn audio_storage_cleanup(
    state: State<'_, AppState>,
    categories: Vec<String>,
    dry_run: bool,
) -> AppResult<CleanupReport> {
    cleanup_audio_storage(&state.paths, &state.db, &categories, dry_run)
}

#[tauri::command]
pub fn audio_storage_migrate(state: State<'_, AppState>, target_dir: String) -> AppResult<Value> {
    migrate_storage_location(&state.paths, &state.db, Path::new(&target_dir))
}

#[tauri::command]
pub fn audio_get_settings(state: State<'_, AppState>) -> AppResult<BTreeMap<String, Value>> {
    state.db.list_audio_settings()
}

#[tauri::command]
pub fn audio_set_setting(state: State<'_, AppState>, key: String, value: Value) -> AppResult<()> {
    state.db.set_audio_setting(&key, &value)
}

// ---------- Voice Library, Cloning & Design ----------

#[tauri::command]
pub fn audio_list_voices(state: State<'_, AppState>) -> AppResult<Vec<AudioVoiceProfile>> {
    crate::audio_studio::storage::list_merged_audio_voices(&state.db)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveAudioVoiceInput {
    pub id: Option<String>,
    pub name: String,
    pub engine_id: String,
    #[serde(default)]
    pub compatible_models: Vec<String>,
    #[serde(default = "default_vi")]
    pub language: String,
    #[serde(default = "default_preset")]
    pub voice_type: String,
    pub reference_audio_path: Option<String>,
    #[serde(default)]
    pub copy_reference_managed: bool,
    pub preview_audio_path: Option<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub preset_params: Value,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub is_default: bool,
}
fn default_vi() -> String { "vi-VN".into() }
fn default_preset() -> String { "preset".into() }

#[tauri::command]
pub fn audio_save_voice(
    state: State<'_, AppState>,
    input: SaveAudioVoiceInput,
) -> AppResult<AudioVoiceProfile> {
    if input.name.trim().is_empty() {
        return Err(AppError::Validation("Voice name is required.".into()));
    }
    let id = input
        .id
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let existing = state.db.get_audio_voice(&id)?;
    let (ref_path, managed, storage_bytes) = if let Some(raw_ref) = input.reference_audio_path.filter(|s| !s.trim().is_empty()) {
        let src = PathBuf::from(&raw_ref);
        if input.copy_reference_managed && src.is_file() {
            let vdir = resolve_audio_storage_root(&state.paths, &state.db).join("voices").join(&id);
            fs::create_dir_all(&vdir)?;
            let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("wav");
            let dst = vdir.join(format!("reference.{ext}"));
            fs::copy(&src, &dst)?;
            let b = dir_size_bytes(&vdir);
            (Some(dst.to_string_lossy().into_owned()), true, b)
        } else {
            (Some(raw_ref), existing.as_ref().is_some_and(|e| e.managed_reference), existing.as_ref().map(|e| e.storage_bytes).unwrap_or(0))
        }
    } else {
        (None, false, 0)
    };
    let voice = AudioVoiceProfile {
        id,
        name: input.name.trim().into(),
        engine_id: input.engine_id.trim().into(),
        compatible_models: input.compatible_models,
        language: input.language,
        voice_type: input.voice_type,
        reference_audio_path: ref_path,
        managed_reference: managed,
        preview_audio_path: input.preview_audio_path,
        description: input.description,
        tags: input.tags,
        preset_params: if input.preset_params.is_null() { json!({}) } else { input.preset_params },
        favorite: input.favorite,
        is_default: input.is_default,
        storage_bytes,
        created_at: existing.map(|e| e.created_at).unwrap_or_else(|| Utc::now().to_rfc3339()),
        last_used_at: None,
    };
    state.db.upsert_audio_voice(&voice)?;
    Ok(voice)
}

#[tauri::command]
pub fn audio_delete_voice(state: State<'_, AppState>, voice_id: String) -> AppResult<u64> {
    let existing = match state.db.get_audio_voice(&voice_id)? {
        Some(v) => v,
        None => {
            let is_builtin = crate::audio_studio::storage::list_merged_audio_voices(&state.db)?
                .into_iter()
                .any(|v| {
                    (v.id == voice_id || v.name.eq_ignore_ascii_case(&voice_id))
                        && v.tags.iter().any(|t| t == "builtin")
                });
            if is_builtin {
                return Err(AppError::Validation(
                    "Built-in model voices cannot be deleted.".into(),
                ));
            }
            return Err(AppError::NotFound(format!("Voice '{voice_id}' not found")));
        }
    };
    let mut reclaimed = 0u64;
    if existing.managed_reference {
        let vdir = resolve_audio_storage_root(&state.paths, &state.db).join("voices").join(&voice_id);
        if vdir.is_dir() {
            reclaimed = dir_size_bytes(&vdir);
            let _ = fs::remove_dir_all(&vdir);
        }
    }
    state.db.delete_audio_voice_row(&voice_id)?;
    Ok(reclaimed)
}

#[tauri::command]
pub async fn audio_clone_synthesize(
    state: State<'_, AppState>,
    model_id: String,
    text: String,
    reference_audio: String,
    consent_confirmed: bool,
    speed: Option<f64>,
) -> AppResult<AudioAssetRecord> {
    if !consent_confirmed {
        return Err(AppError::PermissionDenied(
            "Please confirm you own or have permission to use this reference voice.".into(),
        ));
    }
    let _permit = state.db.speech_permit("audio-studio").await?;
    let dir = resolve_audio_storage_root(&state.paths, &state.db).join("generated");
    fs::create_dir_all(&dir)?;
    let out_path = dir.join(format!("clone_{}.wav", uuid::Uuid::new_v4()));
    state.audio.load_model(&state.paths, &state.db, &model_id, None).await?;
    let _ = state
        .audio
        .workers
        .call_model(
            &model_id,
            json!({
                "cmd": "clone_synthesize",
                "text": text,
                "reference_audio": reference_audio,
                "speed": speed.unwrap_or(1.0),
                "output_path": out_path.to_string_lossy(),
            }),
        )
        .await?;
    register_generated_asset(&state.db, &out_path, "generated", Some(&model_id), None, "Cloned Voice Output")
}

#[tauri::command]
pub async fn audio_zerotts_synthesize(
    state: State<'_, AppState>,
    model_id: String,
    text: String,
    voice: String,
    speed: Option<f64>,
) -> AppResult<AudioAssetRecord> {
    let _permit = state.db.speech_permit("audio-studio").await?;
    let dir = resolve_audio_storage_root(&state.paths, &state.db).join("generated");
    fs::create_dir_all(&dir)?;
    let out_path = dir.join(format!("zerotts_{}.wav", uuid::Uuid::new_v4()));
    state.audio.load_model(&state.paths, &state.db, &model_id, None).await?;
    let _ = state
        .audio
        .workers
        .call_model(
            &model_id,
            json!({
                "cmd": "synthesize",
                "text": text,
                "voice": voice,
                "speed": speed.unwrap_or(1.0),
                "output_path": out_path.to_string_lossy(),
            }),
        )
        .await?;
    register_generated_asset(&state.db, &out_path, "generated", Some(&model_id), Some(&voice), &format!("ZeroTTS · {voice}"))
}

#[tauri::command]
pub fn audio_zerotts_list_voices(
    state: State<'_, AppState>,
    model_id: String,
) -> AppResult<Vec<String>> {
    let Some(m) = state.db.get_audio_model(&model_id)? else {
        return Ok(vec![]);
    };
    let vdir = PathBuf::from(&m.install_path).join("voices");
    if !vdir.is_dir() {
        return Ok(vec![]);
    }
    let mut voices = Vec::new();
    for entry in fs::read_dir(vdir)?.flatten() {
        let p = entry.path();
        if p.is_dir() && (p.join("voice.npz").is_file() || p.join("voice.bin").is_file() || p.join("meta.json").is_file()) {
            if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                voices.push(name.to_string());
            }
        } else if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
            if matches!(ext, "npz" | "npy" | "pt" | "bin" | "wav") {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    voices.push(stem.to_string());
                }
            }
        }
    }
    voices.sort();
    voices.dedup();
    Ok(voices)
}

// ---------- STT & Subtitles ----------

#[tauri::command]
pub async fn audio_transcribe(
    state: State<'_, AppState>,
    source_path: String,
    model_id: String,
    language: Option<String>,
    word_timestamps: Option<bool>,
) -> AppResult<SttTranscriptionResult> {
    let _permit = state.db.speech_permit("audio-studio").await?;
    let src = PathBuf::from(&source_path);
    let tmp_dir = state.paths.audio_cache_dir.join("temporary");
    fs::create_dir_all(&tmp_dir)?;
    let tmp_wav = tmp_dir.join(format!("stt_{}.wav", uuid::Uuid::new_v4()));
    let src_clone = src.clone();
    let wav_clone = tmp_wav.clone();
    tokio::task::spawn_blocking(move || extract_audio_from_media(&src_clone, &wav_clone, 16000, 1))
        .await
        .map_err(|e| AppError::Internal(e.to_string()))??;
    state.audio.load_model(&state.paths, &state.db, &model_id, None).await?;
    let resp = state
        .audio
        .workers
        .call_model(
            &model_id,
            json!({
                "cmd": "transcribe",
                "audio_path": tmp_wav.to_string_lossy(),
                "language": language,
                "word_timestamps": word_timestamps.unwrap_or(true),
            }),
        )
        .await;
    let _ = fs::remove_file(&tmp_wav);
    Ok(parse_whisper_json(&source_path, &model_id, &resp?))
}

#[tauri::command]
pub fn audio_export_subtitles(
    result: SttTranscriptionResult,
    format: String,
    dest_path: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
) -> AppResult<String> {
    export_stt_subtitles(
        &result,
        &format,
        dest_path.as_deref().map(Path::new),
        width.unwrap_or(1920),
        height.unwrap_or(1080),
    )
}

// ---------- Audio Editor, Assets & Cross-Workspace Handoffs ----------

#[tauri::command]
pub async fn audio_analyze(path: String, peaks: Option<usize>) -> AppResult<AudioAnalysisReport> {
    tokio::task::spawn_blocking(move || analyze_audio_file(Path::new(&path), peaks.unwrap_or(160)))
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?
}

#[tauri::command]
pub async fn audio_process_edit(
    state: State<'_, AppState>,
    req: AudioEditRequest,
) -> AppResult<AudioEditResult> {
    let res = tokio::task::spawn_blocking(move || process_audio_edit(&req))
        .await
        .map_err(|e| AppError::Internal(e.to_string()))??;
    let _ = register_generated_asset(
        &state.db,
        Path::new(&res.output_path),
        "edited",
        None,
        None,
        "Edited Audio",
    );
    Ok(res)
}

#[tauri::command]
pub async fn audio_mix_tracks(
    state: State<'_, AppState>,
    tracks: Vec<AudioMixTrack>,
    output_path: Option<String>,
    duck_music: Option<bool>,
    duck_ratio: Option<f64>,
) -> AppResult<AudioEditResult> {
    let out = output_path.map(PathBuf::from).unwrap_or_else(|| {
        let dir = resolve_audio_storage_root(&state.paths, &state.db).join("generated");
        let _ = fs::create_dir_all(&dir);
        dir.join(format!("mix_{}.wav", uuid::Uuid::new_v4()))
    });
    let out_c = out.clone();
    let res = tokio::task::spawn_blocking(move || {
        mix_audio_tracks(&tracks, &out_c, duck_music.unwrap_or(false), duck_ratio.unwrap_or(8.0))
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()))??;
    let _ = register_generated_asset(&state.db, &out, "edited", None, None, "Mixed Audio");
    Ok(res)
}

#[tauri::command]
pub fn audio_list_assets(
    state: State<'_, AppState>,
    project_id: Option<String>,
) -> AppResult<Vec<AudioAssetRecord>> {
    state.db.list_audio_assets(project_id.as_deref())
}

#[tauri::command]
pub fn audio_register_asset(
    state: State<'_, AppState>,
    file_path: String,
    name: Option<String>,
    kind: Option<String>,
    engine_id: Option<String>,
    model_id: Option<String>,
    voice_id: Option<String>,
) -> AppResult<AudioAssetRecord> {
    let p = Path::new(&file_path);
    if !p.is_file() {
        return Err(AppError::NotFound(format!("Audio file not found: {file_path}")));
    }
    let label = name
        .filter(|s| !s.trim().is_empty())
        .or_else(|| p.file_name().and_then(|s| s.to_str()).map(String::from))
        .unwrap_or_else(|| "Audio".into());
    register_generated_asset(
        &state.db,
        p,
        kind.as_deref().unwrap_or("imported"),
        model_id.as_deref().or(engine_id.as_deref()),
        voice_id.as_deref(),
        &label,
    )
}

#[tauri::command]
pub fn audio_delete_asset(state: State<'_, AppState>, asset_id: String) -> AppResult<()> {
    state.db.delete_audio_asset_row(&asset_id)
}

#[tauri::command]
pub fn audio_send_to_project(
    state: State<'_, AppState>,
    project_id: String,
    source_path: String,
) -> AppResult<Value> {
    let proj = state
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let src = Path::new(&source_path);
    if !src.is_file() {
        return Err(AppError::NotFound(format!("Audio file not found: {source_path}")));
    }
    let dst_dir = Path::new(&proj.root_path).join("assets/audio");
    fs::create_dir_all(&dst_dir)?;
    let fname = src.file_name().and_then(|s| s.to_str()).unwrap_or("audio.wav");
    let dst = dst_dir.join(fname);
    if fs::canonicalize(src).ok() != fs::canonicalize(&dst).ok() {
        fs::copy(src, &dst)?;
    }
    Ok(json!({
        "projectId": project_id,
        "assetPath": dst.to_string_lossy(),
        "relPath": format!("assets/audio/{fname}"),
    }))
}

// ---------- Custom Audio Engines ----------

#[tauri::command]
pub fn audio_list_custom_engines(
    state: State<'_, AppState>,
) -> AppResult<Vec<CustomAudioEngineManifest>> {
    Ok(list_custom_engines(&state.paths.config_dir))
}

#[tauri::command]
pub fn audio_import_custom_engine(
    state: State<'_, AppState>,
    manifest_json: String,
) -> AppResult<CustomAudioEngineManifest> {
    import_custom_engine(&state.paths.config_dir, &manifest_json)
}

#[tauri::command]
pub fn audio_delete_custom_engine(state: State<'_, AppState>, engine_id: String) -> AppResult<bool> {
    delete_custom_engine(&state.paths.config_dir, &engine_id)
}

// ---------- Universal Agent Audio Bridge ----------

#[tauri::command]
pub fn audio_list_agent_tools() -> Vec<Value> {
    audio_tool_definitions()
}

#[tauri::command]
pub async fn audio_invoke_agent_tool(
    state: State<'_, AppState>,
    tool_name: String,
    args: Value,
) -> AppResult<Value> {
    let ctx = AudioToolContext {
        db: Arc::clone(&state.db),
        paths: Arc::clone(&state.paths),
        secrets: Arc::clone(&state.secrets),
        tts: Arc::clone(&state.tts),
        audio: Arc::clone(&state.audio),
    };
    tokio::task::spawn_blocking(move || invoke_audio_tool(&ctx, &tool_name, &args))
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?
}

fn register_generated_asset(
    db: &crate::db::Database,
    path: &Path,
    kind: &str,
    model_id: Option<&str>,
    voice_id: Option<&str>,
    name: &str,
) -> AppResult<AudioAssetRecord> {
    let meta = fs::metadata(path)?;
    let probe = crate::engines::media_probe::probe_media(path).ok();
    let dur_ms = (probe.as_ref().map(|p| p.duration_secs).unwrap_or(0.0) * 1000.0).round() as i64;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("wav").to_ascii_lowercase();
    let rec = AudioAssetRecord {
        id: uuid::Uuid::new_v4().to_string(),
        project_id: None,
        name: name.to_string(),
        kind: kind.to_string(),
        file_path: path.to_string_lossy().into_owned(),
        engine_id: None,
        model_id: model_id.map(String::from),
        voice_id: voice_id.map(String::from),
        duration_ms: dur_ms,
        format: ext,
        size_bytes: meta.len(),
        metadata: json!({}),
        created_at: Utc::now().to_rfc3339(),
    };
    db.upsert_audio_asset(&rec)?;
    Ok(rec)
}
