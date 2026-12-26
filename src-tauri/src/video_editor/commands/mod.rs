use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::video_editor::ai::{apply_edit_operations, detect_scene_cuts, inspect_ai_models, plan_natural_language_edit};
use crate::video_editor::audio::{detect_beats, detect_silence, measure_loudness, LoudnessReport, SilenceSegment};
use crate::video_editor::color::validate_cube_lut;
use crate::video_editor::effects::{EffectSpec, EFFECT_CATALOG};
use crate::video_editor::export::{estimate_file_size_bytes, probe_capabilities};
use crate::video_editor::media::{
    collect_media_paths_recursive, extract_audio_to_file, extract_frame_to_file,
    probe_and_build_asset, read_waveform_peaks, transcode_media,
};
use crate::video_editor::playback::PlaybackEngineInfo;
use crate::video_editor::plugins::install_plugin_from_dir;
use crate::video_editor::project::resolution_for_aspect;
use crate::video_editor::proxy::{generate_proxy, generate_reverse_proxy};
use crate::video_editor::subtitles::{
    export_ass, export_srt, export_vtt, parse_ass, parse_srt, parse_subtitle_content,
    parse_subtitle_text, parse_vtt, SubtitleParseReport,
};
use crate::video_editor::transitions::{TransitionSpec, TRANSITION_CATALOG};
use crate::video_editor::types::{
    NleAgentEditPlan, NleAiModelStatus, NleCacheUsage, NleCapabilities, NleEditOperation,
    NleMediaAsset, NlePerformanceSettings, NlePluginRecord, NleProject, NleProjectSummary,
    NleRenderJob, NleRenderRequest, NleTemplate, NleTimeline, RationalFps, SubtitleCue, TimeUs,
};
use chrono::Utc;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, State};

#[tauri::command]
pub fn nle_get_capabilities(state: State<'_, AppState>) -> AppResult<NleCapabilities> {
    let _ = state.nle.get_or_init(&state.paths.data_dir)?;
    Ok(probe_capabilities())
}

#[tauri::command]
pub fn nle_get_playback_info(state: State<'_, AppState>) -> AppResult<PlaybackEngineInfo> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let perf = rt.db.get_performance_settings().unwrap_or_default();
    Ok(PlaybackEngineInfo::describe(&perf.preview_quality))
}

#[tauri::command]
pub fn nle_suspend_workspace(state: State<'_, AppState>) -> AppResult<bool> {
    if !state.nle.is_initialized() {
        return Ok(false);
    }
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let perf = rt.db.get_performance_settings().unwrap_or_default();
    let _ = rt.db.evict_lru_caches(perf.disk_cache_quota_mb);
    Ok(true)
}

#[tauri::command]
pub fn nle_get_catalogs(state: State<'_, AppState>) -> AppResult<(Vec<TransitionSpec>, Vec<EffectSpec>)> {
    let _ = state.nle.get_or_init(&state.paths.data_dir)?;
    Ok((TRANSITION_CATALOG.to_vec(), EFFECT_CATALOG.to_vec()))
}

// ---- Projects ----

#[tauri::command]
pub fn nle_list_projects(
    state: State<'_, AppState>,
    include_archived: Option<bool>,
) -> AppResult<Vec<NleProjectSummary>> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.list_projects(include_archived.unwrap_or(false))
}

#[tauri::command]
pub fn nle_create_project(
    state: State<'_, AppState>,
    name: String,
    aspect: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    fps_num: Option<u32>,
    fps_den: Option<u32>,
    template_id: Option<String>,
) -> AppResult<NleProject> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let aspect_str = aspect.unwrap_or_else(|| "16:9".into());
    let (def_w, def_h) = resolution_for_aspect(&aspect_str);
    let w = width.unwrap_or(def_w).clamp(240, 7680);
    let h = height.unwrap_or(def_h).clamp(240, 4320);
    let fps = RationalFps {
        num: fps_num.unwrap_or(30).max(1),
        den: fps_den.unwrap_or(1).max(1),
    };
    let timeline = if let Some(ref tid) = template_id {
        rt.db
            .list_templates()?
            .into_iter()
            .find(|t| &t.id == tid)
            .map(|t| t.timeline)
            .unwrap_or_else(|| NleTimeline::default_for_resolution(w, h, fps, &aspect_str))
    } else {
        NleTimeline::default_for_resolution(w, h, fps, &aspect_str)
    };
    rt.db.create_project(&name, timeline)
}

#[tauri::command]
pub fn nle_open_project(state: State<'_, AppState>, project_id: String) -> AppResult<NleProject> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let proj = rt
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    if let Ok(assets) = rt.db.list_assets(&project_id) {
        for a in assets {
            rt.allowlist.allow(Path::new(&a.source_path));
            if let Some(p) = a.proxy_path {
                rt.allowlist.allow(Path::new(&p));
            }
            if let Some(t) = a.thumbnail_path {
                rt.allowlist.allow(Path::new(&t));
            }
        }
    }
    Ok(proj)
}

#[tauri::command]
pub fn nle_save_project(
    state: State<'_, AppState>,
    project_id: String,
    name: Option<String>,
    timeline: NleTimeline,
    is_autosave: Option<bool>,
    expected_revision: Option<i64>,
) -> AppResult<NleProject> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db
        .save_at_revision(&project_id, name.as_deref(), timeline, is_autosave.unwrap_or(false), expected_revision)
}

#[tauri::command]
pub fn nle_recover_project(state: State<'_, AppState>, project_id: String) -> AppResult<NleProject> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.recover_project(&project_id)
}

#[tauri::command]
pub fn nle_duplicate_project(
    state: State<'_, AppState>,
    project_id: String,
    new_name: Option<String>,
) -> AppResult<NleProject> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.duplicate_project(&project_id, new_name.as_deref())
}

#[tauri::command]
pub fn nle_archive_project(
    state: State<'_, AppState>,
    project_id: String,
    archived: bool,
) -> AppResult<()> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.set_project_archived(&project_id, archived)
}

#[tauri::command]
pub fn nle_delete_project(state: State<'_, AppState>, project_id: String) -> AppResult<()> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.delete_project(&project_id)
}

#[tauri::command]
pub fn nle_export_project_bundle(
    state: State<'_, AppState>,
    project_id: String,
    dest_path: String,
) -> AppResult<String> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.export_project_bundle(&project_id, Path::new(&dest_path))
}

#[tauri::command]
pub fn nle_import_project_bundle(state: State<'_, AppState>, src_path: String) -> AppResult<NleProject> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.import_project_bundle(Path::new(&src_path))
}

// ---- Media ----

#[tauri::command]
pub fn nle_media_url(state: State<'_, AppState>, file_path: String) -> AppResult<String> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.transport.url_for(Path::new(&file_path))
}

#[tauri::command]
pub fn nle_list_assets(state: State<'_, AppState>, project_id: String) -> AppResult<Vec<NleMediaAsset>> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.list_assets(&project_id)
}

#[tauri::command]
pub async fn nle_import_media(
    state: State<'_, AppState>,
    project_id: String,
    source_paths: Vec<String>,
    copy_managed: Option<bool>,
    folder: Option<String>,
) -> AppResult<Vec<NleMediaAsset>> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let paths = rt.paths.clone();
    let copy = copy_managed.unwrap_or(false);
    let fld = folder.unwrap_or_default();
    let expanded: Vec<PathBuf> = tokio::task::spawn_blocking(move || {
        let mut all = Vec::new();
        for raw in source_paths {
            collect_media_paths_recursive(Path::new(&raw), &mut all);
        }
        all
    })
    .await
    .map_err(|e| AppError::Internal(format!("Scan failed: {e}")))?;

    let mut imported = Vec::new();
    for p in expanded {
        let pid = project_id.clone();
        let np = paths.clone();
        let fl = fld.clone();
        let asset_res = tokio::task::spawn_blocking(move || probe_and_build_asset(&pid, &p, copy, &fl, &np))
            .await
            .map_err(|e| AppError::Internal(format!("Probe worker failed: {e}")))?;
        if let Ok(asset) = asset_res {
            rt.allowlist.allow(Path::new(&asset.source_path));
            if let Some(ref tp) = asset.thumbnail_path {
                rt.allowlist.allow(Path::new(tp));
            }
            rt.db.upsert_asset(&asset)?;
            imported.push(asset);
        }
    }
    Ok(imported)
}

#[tauri::command]
pub fn nle_relink_asset(
    state: State<'_, AppState>,
    asset_id: String,
    new_path: String,
) -> AppResult<NleMediaAsset> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let asset = rt.db.relink_asset(&asset_id, &new_path)?;
    rt.allowlist.allow(Path::new(&asset.source_path));
    Ok(asset)
}

#[tauri::command]
pub fn nle_delete_asset(state: State<'_, AppState>, asset_id: String) -> AppResult<()> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.delete_asset(&asset_id)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleAssetLifecycleInfo {
    pub asset_id: String,
    pub reference_count: usize,
    pub reference_locations: Vec<String>,
    pub used_by_other_project: bool,
    pub is_unused: bool,
    pub is_missing: bool,
    pub duplicate_group: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleMediaLifecycleReport {
    pub items: std::collections::BTreeMap<String, NleAssetLifecycleInfo>,
    pub unused_asset_ids: Vec<String>,
    pub missing_asset_ids: Vec<String>,
    pub duplicate_groups: Vec<Vec<String>>,
    pub reclaimable_unused_bytes: u64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleMediaTrashUndoToken {
    pub asset: NleMediaAsset,
    pub trash_token: Option<crate::trash_util::TrashUndoToken>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleDeleteAssetsResult {
    pub deleted_ids: Vec<String>,
    pub freed_bytes: u64,
    pub undo_tokens: Vec<NleMediaTrashUndoToken>,
    pub updated_project: Option<NleProject>,
}

fn nle_sha256_streaming(path: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Some(hex::encode(hasher.finalize()))
}

fn compute_nle_media_lifecycle(
    nle_db: &crate::video_editor::storage::NleDatabase,
    studio_db: &crate::db::Database,
    project_id: &str,
) -> AppResult<NleMediaLifecycleReport> {
    let proj = nle_db
        .get_project(project_id)?
        .ok_or_else(|| AppError::NotFound(format!("NLE project '{project_id}' not found")))?;
    let assets = nle_db.list_assets(project_id)?;
    let other_nle_assets = nle_db.list_other_assets(project_id)?;

    let mut other_paths: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    for oa in &other_nle_assets {
        if let Ok(c) = std::fs::canonicalize(&oa.source_path) {
            other_paths.insert(c);
        } else {
            other_paths.insert(PathBuf::from(&oa.source_path));
        }
    }
    if let Ok(studio_projects) = studio_db.list_all_projects_including_removed() {
        for sp in studio_projects {
            if let Ok(recs) = studio_db.list_project_media_assets(&sp.id) {
                for r in recs {
                    if let Ok(c) = std::fs::canonicalize(&r.local_path) {
                        other_paths.insert(c);
                    }
                }
            }
        }
    }

    // Map timeline clip references per asset_id
    let mut refs_by_asset: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    for tr in &proj.timeline.tracks {
        for clip in &tr.clips {
            if let Some(ref aid) = clip.asset_id {
                refs_by_asset
                    .entry(aid.clone())
                    .or_default()
                    .push(format!("{}: {}", tr.name, clip.name));
            }
        }
    }

    let mut items = std::collections::BTreeMap::new();
    let mut unused_asset_ids = Vec::new();
    let mut missing_asset_ids = Vec::new();
    let mut reclaimable_unused_bytes = 0u64;
    let mut size_groups: std::collections::HashMap<u64, Vec<&NleMediaAsset>> =
        std::collections::HashMap::new();

    for a in &assets {
        let p = Path::new(&a.source_path);
        let is_missing = !p.is_file();
        if is_missing {
            missing_asset_ids.push(a.id.clone());
        } else if a.file_size > 0 && a.file_size <= 250 * 1024 * 1024 {
            size_groups.entry(a.file_size).or_default().push(a);
        }
        let canon = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let used_by_other_project = other_paths.contains(&canon);
        let locs = refs_by_asset.remove(&a.id).unwrap_or_default();
        let ref_count = locs.len();
        let is_unused = ref_count == 0 && !used_by_other_project;
        if is_unused && !is_missing && a.managed_copy {
            reclaimable_unused_bytes = reclaimable_unused_bytes.saturating_add(a.file_size);
        }
        if is_unused {
            unused_asset_ids.push(a.id.clone());
        }
        items.insert(
            a.id.clone(),
            NleAssetLifecycleInfo {
                asset_id: a.id.clone(),
                reference_count: ref_count,
                reference_locations: locs,
                used_by_other_project,
                is_unused,
                is_missing,
                duplicate_group: None,
            },
        );
    }

    let mut hash_groups: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    for group in size_groups.into_values() {
        if group.len() < 2 {
            continue;
        }
        for a in group {
            if let Some(h) = nle_sha256_streaming(Path::new(&a.source_path)) {
                hash_groups.entry(h).or_default().push(a.id.clone());
            }
        }
    }
    let mut duplicate_groups = Vec::new();
    for (hash, ids) in hash_groups {
        if ids.len() > 1 {
            for id in &ids {
                if let Some(info) = items.get_mut(id) {
                    info.duplicate_group = Some(hash.clone());
                }
            }
            duplicate_groups.push(ids);
        }
    }

    Ok(NleMediaLifecycleReport {
        items,
        unused_asset_ids,
        missing_asset_ids,
        duplicate_groups,
        reclaimable_unused_bytes,
    })
}

fn cleanup_nle_sidecar_if_unreferenced(
    all_remaining: &[String],
    candidate: Option<&str>,
    cache_root: &Path,
) {
    let Some(path_str) = candidate else { return };
    if all_remaining.iter().any(|p| p == path_str) {
        return;
    }
    let p = Path::new(path_str);
    if let (Ok(canon_root), Ok(canon_p)) = (std::fs::canonicalize(cache_root), std::fs::canonicalize(p)) {
        if canon_p.starts_with(&canon_root) && canon_p.is_file() {
            let _ = std::fs::remove_file(&canon_p);
        }
    }
}

#[tauri::command]
pub async fn nle_inspect_media_lifecycle(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<NleMediaLifecycleReport> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let nle_db = rt.db.clone();
    let studio_db = state.db.clone();
    tokio::task::spawn_blocking(move || compute_nle_media_lifecycle(&nle_db, &studio_db, &project_id))
        .await
        .map_err(|e| AppError::Internal(format!("NLE lifecycle inspect failed: {e}")))?
}

#[tauri::command]
pub fn nle_delete_assets(
    state: State<'_, AppState>,
    project_id: String,
    asset_ids: Vec<String>,
    mode: String,
    remove_timeline_clips: Option<bool>,
    allow_external_delete: Option<bool>,
) -> AppResult<NleDeleteAssetsResult> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    nle_delete_assets_impl(
        &rt.db,
        &state.db,
        &rt.paths,
        &state.paths.data_dir,
        &project_id,
        &asset_ids,
        &mode,
        remove_timeline_clips.unwrap_or(false),
        allow_external_delete.unwrap_or(false),
    )
}

#[tauri::command]
pub fn nle_restore_assets(
    state: State<'_, AppState>,
    project_id: String,
    tokens: Vec<NleMediaTrashUndoToken>,
) -> AppResult<usize> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let trash_root = crate::trash_util::resolve_trash_root(&state.paths.data_dir);
    let mut count = 0usize;
    for tok in tokens {
        if tok.asset.project_id != project_id {
            continue;
        }
        if let Some(ref tt) = tok.trash_token {
            let allowed_root = if tok.asset.managed_copy {
                rt.paths.projects_dir.clone()
            } else {
                let parent = Path::new(&tt.original_path)
                    .parent()
                    .ok_or_else(|| AppError::InvalidPath("Invalid external restore destination".into()))?;
                let canon_parent = crate::paths::validate_existing_dir(parent)?;
                if let Some(msg) = crate::commands::projects::is_protected_system_or_home_path(&canon_parent) {
                    return Err(AppError::PermissionDenied(msg));
                }
                canon_parent
            };
            crate::trash_util::restore_from_xdg_trash(&trash_root, tt, &allowed_root)?;
        }
        rt.db.upsert_asset(&tok.asset)?;
        rt.allowlist.allow(Path::new(&tok.asset.source_path));
        count += 1;
    }
    Ok(count)
}

#[tauri::command]
pub async fn nle_replace_asset(
    state: State<'_, AppState>,
    project_id: String,
    asset_id: String,
    new_path: String,
) -> AppResult<NleMediaAsset> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let existing = rt
        .db
        .get_asset(&asset_id)?
        .ok_or_else(|| AppError::NotFound(format!("Asset '{asset_id}' not found")))?;
    if existing.project_id != project_id {
        return Err(AppError::PermissionDenied("Asset belongs to another project".into()));
    }
    let paths = rt.paths.clone();
    let src = PathBuf::from(new_path.trim());
    let copy_managed = existing.managed_copy;
    let folder = existing.folder.clone();
    let mut probed = tokio::task::spawn_blocking(move || {
        probe_and_build_asset(&project_id, &src, copy_managed, &folder, &paths)
    })
    .await
    .map_err(|e| AppError::Internal(format!("Probe worker failed: {e}")))??;
    probed.id = existing.id;
    probed.tags = existing.tags;
    probed.proxy_path = None;
    rt.db.upsert_asset(&probed)?;
    rt.allowlist.allow(Path::new(&probed.source_path));
    if let Some(ref tp) = probed.thumbnail_path {
        rt.allowlist.allow(Path::new(tp));
    }
    Ok(probed)
}

#[tauri::command]
pub fn nle_get_waveform(state: State<'_, AppState>, waveform_path: String) -> AppResult<Vec<f32>> {
    let _ = state.nle.get_or_init(&state.paths.data_dir)?;
    Ok(read_waveform_peaks(Path::new(&waveform_path)))
}

#[tauri::command]
pub async fn nle_generate_proxy(
    state: State<'_, AppState>,
    asset_id: String,
    target_height: Option<u32>,
) -> AppResult<NleMediaAsset> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let mut asset = rt
        .db
        .get_asset(&asset_id)?
        .ok_or_else(|| AppError::NotFound(format!("Asset '{asset_id}' not found")))?;
    let paths = rt.paths.clone();
    let src = PathBuf::from(&asset.source_path);
    let h = target_height.unwrap_or(540);
    let proxy_path = tokio::task::spawn_blocking(move || generate_proxy(&src, h, &paths))
        .await
        .map_err(|e| AppError::Internal(format!("Proxy worker failed: {e}")))??;
    rt.allowlist.allow(Path::new(&proxy_path));
    rt.db.set_asset_proxy(&asset_id, Some(&proxy_path))?;
    asset.proxy_path = Some(proxy_path);
    Ok(asset)
}

#[tauri::command]
pub async fn nle_generate_reverse_clip(
    state: State<'_, AppState>,
    asset_id: String,
) -> AppResult<String> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let asset = rt
        .db
        .get_asset(&asset_id)?
        .ok_or_else(|| AppError::NotFound(format!("Asset '{asset_id}' not found")))?;
    let paths = rt.paths.clone();
    let src = PathBuf::from(&asset.source_path);
    let has_a = asset.has_audio_stream();
    let rev_path = tokio::task::spawn_blocking(move || generate_reverse_proxy(&src, has_a, &paths))
        .await
        .map_err(|e| AppError::Internal(format!("Reverse worker failed: {e}")))??;
    rt.allowlist.allow(Path::new(&rev_path));
    Ok(rev_path)
}

#[tauri::command]
pub async fn nle_extract_audio(
    state: State<'_, AppState>,
    asset_id: String,
    dest_path: String,
) -> AppResult<String> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let asset = rt
        .db
        .get_asset(&asset_id)?
        .ok_or_else(|| AppError::NotFound(format!("Asset '{asset_id}' not found")))?;
    let src = PathBuf::from(asset.source_path);
    let dst = PathBuf::from(dest_path);
    tokio::task::spawn_blocking(move || extract_audio_to_file(&src, &dst))
        .await
        .map_err(|e| AppError::Internal(format!("Extract audio failed: {e}")))?
}

#[tauri::command]
pub async fn nle_extract_frame(
    state: State<'_, AppState>,
    asset_id: String,
    time_us: TimeUs,
    dest_path: String,
) -> AppResult<String> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let asset = rt
        .db
        .get_asset(&asset_id)?
        .ok_or_else(|| AppError::NotFound(format!("Asset '{asset_id}' not found")))?;
    let src = PathBuf::from(asset.source_path);
    let dst = PathBuf::from(dest_path);
    tokio::task::spawn_blocking(move || extract_frame_to_file(&src, time_us, &dst))
        .await
        .map_err(|e| AppError::Internal(format!("Extract frame failed: {e}")))?
}

#[tauri::command]
pub async fn nle_transcode_media(
    state: State<'_, AppState>,
    asset_id: String,
    dest_path: String,
    max_height: Option<u32>,
) -> AppResult<String> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let asset = rt
        .db
        .get_asset(&asset_id)?
        .ok_or_else(|| AppError::NotFound(format!("Asset '{asset_id}' not found")))?;
    let src = PathBuf::from(asset.source_path);
    let dst = PathBuf::from(dest_path);
    tokio::task::spawn_blocking(move || transcode_media(&src, &dst, max_height))
        .await
        .map_err(|e| AppError::Internal(format!("Transcode failed: {e}")))?
}

// ---- Subtitles & LUT ----

#[tauri::command]
pub fn nle_parse_subtitle_file(state: State<'_, AppState>, file_path: String) -> AppResult<Vec<SubtitleCue>> {
    let _ = state.nle.get_or_init(&state.paths.data_dir)?;
    let p = Path::new(&file_path);
    let raw = std::fs::read_to_string(p)?;
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    Ok(match ext.as_str() {
        "vtt" => parse_vtt(&raw),
        "ass" | "ssa" => parse_ass(&raw),
        _ => parse_srt(&raw),
    })
}

#[tauri::command]
pub fn nle_export_subtitle_file(
    state: State<'_, AppState>,
    cues: Vec<SubtitleCue>,
    format: String,
    dest_path: String,
    ass_meta: Option<crate::video_editor::types::AssDocumentMeta>,
    width: Option<u32>,
    height: Option<u32>,
    use_verified_karaoke: Option<bool>,
) -> AppResult<String> {
    let _ = state.nle.get_or_init(&state.paths.data_dir)?;
    let content = match format.to_ascii_lowercase().as_str() {
        "vtt" => export_vtt(&cues),
        "ass" | "ssa" => export_ass(
            &cues,
            ass_meta.as_ref(),
            width.unwrap_or(1920),
            height.unwrap_or(1080),
            use_verified_karaoke.unwrap_or(false),
        ),
        _ => export_srt(&cues),
    };
    std::fs::write(&dest_path, content)?;
    Ok(dest_path)
}

#[tauri::command]
pub fn nle_import_subtitle_file(
    state: State<'_, AppState>,
    file_path: String,
) -> AppResult<SubtitleParseReport> {
    let _ = state.nle.get_or_init(&state.paths.data_dir)?;
    let p = Path::new(&file_path);
    if !p.is_file() {
        return Err(AppError::NotFound(format!("Subtitle file not found: {file_path}")));
    }
    let meta = std::fs::metadata(p)?;
    if meta.len() > 16 * 1024 * 1024 {
        return Err(AppError::Validation("Subtitle file exceeds 16 MiB limit.".into()));
    }
    let bytes = std::fs::read(p)?;
    parse_subtitle_content(&bytes, p.file_name().and_then(|n| n.to_str()))
}

#[tauri::command]
pub fn nle_import_subtitle_text(
    state: State<'_, AppState>,
    text: String,
    filename_hint: Option<String>,
) -> AppResult<SubtitleParseReport> {
    let _ = state.nle.get_or_init(&state.paths.data_dir)?;
    if text.len() > 8 * 1024 * 1024 {
        return Err(AppError::Validation("Subtitle text exceeds 8 MiB limit.".into()));
    }
    parse_subtitle_text(&text, filename_hint.as_deref())
}

#[tauri::command]
pub async fn nle_read_clipboard_subtitle(
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<serde_json::Value> {
    let _ = state.nle.get_or_init(&state.paths.data_dir)?;
    #[cfg(target_os = "linux")]
    {
        let offer = crate::attachments::read_clipboard_for_subtitle(&app).await?;
        match offer {
            crate::attachments::ClipboardAttachment::Paths { paths } => {
                let mut reports = Vec::new();
                let mut errors = Vec::new();
                for raw in paths {
                    let p = Path::new(&raw);
                    if !p.is_file() {
                        continue;
                    }
                    match std::fs::read(p).map_err(AppError::from).and_then(|b| {
                        parse_subtitle_content(&b, p.file_name().and_then(|n| n.to_str()))
                    }) {
                        Ok(rep) => reports.push(serde_json::json!({
                            "sourcePath": raw,
                            "filename": p.file_name().and_then(|n| n.to_str()).unwrap_or("subtitle"),
                            "report": rep,
                        })),
                        Err(e) => errors.push(format!("{}: {e}", raw)),
                    }
                }
                if reports.is_empty() && !errors.is_empty() {
                    return Err(AppError::Validation(errors.join("; ")));
                }
                return Ok(serde_json::json!({ "kind": "files", "items": reports, "errors": errors }));
            }
            crate::attachments::ClipboardAttachment::Text { text } => {
                let rep = parse_subtitle_text(&text, None)?;
                return Ok(serde_json::json!({ "kind": "text", "report": rep }));
            }
            _ => return Ok(serde_json::json!({ "kind": "empty" })),
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = app;
        Ok(serde_json::json!({ "kind": "empty" }))
    }
}

#[tauri::command]
pub async fn nle_generate_voice_from_subtitles(
    state: State<'_, AppState>,
    project_id: String,
    provider_id: String,
    voice_id: Option<String>,
    language: Option<String>,
    speed: Option<f64>,
    pitch: Option<f64>,
    volume: Option<f64>,
    timing_mode: String,
    min_gap_ms: Option<i64>,
    selected_cue_ids: Option<Vec<String>>,
    include_duplicate_layers: Option<bool>,
    output_format: Option<String>,
    cues: Vec<SubtitleCue>,
    ass_meta: Option<crate::video_editor::types::AssDocumentMeta>,
    bypass_cache: Option<bool>,
) -> AppResult<serde_json::Value> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let proj = rt
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let cfg = state
        .db
        .get_tts_provider(&provider_id, &state.secrets)?
        .or_else(|| crate::tts::discovery::load_manifest_config_by_id(&state.paths.config_dir, &provider_id))
        .or_else(|| {
            state.tts.discover(&state.paths.config_dir).into_iter()
                .find(|d| d.id == provider_id || d.provider_type == provider_id)
                .map(|d| crate::tts::types::TtsProviderConfig {
                    id: d.id, name: d.name, provider_type: d.provider_type,
                    schema_version: crate::tts::types::TTS_MANIFEST_SCHEMA_VERSION.into(),
                    endpoint_url: d.endpoint_url, executable_path: d.executable_path,
                    working_dir: d.working_dir, args_template: vec![], voice_list_args: vec![],
                    model_path: d.model_path, start_command: vec![], stop_command: vec![],
                    start_stop_approved: false, external_transfer_approved: false,
                    voice_clone_consent: false, timeout_secs: 120, default_voice: None,
                    default_language: "vi-VN".into(), output_format: "wav".into(),
                    extra_headers: Default::default(), auth_header: None, secret_ref: None,
                    has_secret: false, is_default: false, enabled: true,
                    created_at: Utc::now().to_rfc3339(), updated_at: Utc::now().to_rfc3339(),
                })
        })
        .ok_or_else(|| AppError::NotFound(format!("TTS provider '{provider_id}' not found")))?;

    let proj_dir = rt.paths.project_dir(&project_id)?;
    let out_dir = proj_dir
        .join("voiceover")
        .join(format!("run_{}", Utc::now().format("%Y%m%d_%H%M%S")));
    let req = crate::tts::sub_to_voice::SubtitleToVoiceRequest {
        provider_id: cfg.id.clone(),
        voice_id,
        language,
        speed,
        pitch,
        volume,
        timing_mode,
        min_gap_ms: min_gap_ms.unwrap_or(200),
        selected_cue_ids: selected_cue_ids.unwrap_or_default(),
        include_duplicate_layers: include_duplicate_layers.unwrap_or(false),
        output_dir: out_dir.to_string_lossy().into_owned(),
        output_format,
        cues,
        ass_meta,
        width: Some(proj.width),
        height: Some(proj.height),
        bypass_cache: bypass_cache.unwrap_or(false),
    };
    let result = crate::tts::sub_to_voice::generate_voice_from_subtitles(
        &state.tts,
        &cfg,
        &state.secrets,
        &req,
    )
    .await?;

    // Register combined & per-segment audio files as real editable NLE assets with waveforms
    let combined_asset = probe_and_build_asset(
        &project_id,
        Path::new(&result.combined_audio_path),
        false,
        "voiceover",
        &rt.paths,
    )?;
    rt.db.upsert_asset(&combined_asset)?;
    rt.allowlist.allow(Path::new(&combined_asset.source_path));
    if let Some(ref wf) = combined_asset.waveform_path {
        rt.allowlist.allow(Path::new(wf));
    }

    let mut seg_assets = Vec::new();
    for seg in &result.segments {
        if let Ok(a) = probe_and_build_asset(&project_id, Path::new(&seg.audio_path), false, "voiceover-segments", &rt.paths) {
            let _ = rt.db.upsert_asset(&a);
            rt.allowlist.allow(Path::new(&a.source_path));
            if let Some(ref wf) = a.waveform_path {
                rt.allowlist.allow(Path::new(wf));
            }
            seg_assets.push(a);
        }
    }

    Ok(serde_json::json!({
        "result": result,
        "combinedAsset": combined_asset,
        "segmentAssets": seg_assets,
    }))
}

#[tauri::command]
pub async fn nle_burn_subtitles_and_voice(
    state: State<'_, AppState>,
    project_id: String,
    output_path: String,
    burn_subtitles: Option<bool>,
) -> AppResult<serde_json::Value> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let proj = rt
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let req = NleRenderRequest {
        project_id: project_id.clone(),
        output_path: output_path.clone(),
        format: "mp4".into(),
        video_codec: "h264".into(),
        audio_codec: Some("aac".into()),
        width: proj.width,
        height: proj.height,
        fps: proj.fps,
        video_bitrate_kbps: None,
        crf: Some(20),
        audio_bitrate_kbps: Some(192),
        preset: "medium".into(),
        use_hardware: false,
        transparent_alpha: false,
        burn_subtitles: burn_subtitles.unwrap_or(true),
        range_start_us: None,
        range_end_us: None,
    };
    let job = rt
        .render_queue
        .start_export(None, rt.db.clone(), rt.paths.clone(), req)
        .await?;
    // Wait boundedly for burn-in render completion so UI/tools receive verified MP4 report.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(300);
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        if let Ok(jobs) = rt.db.list_render_jobs(Some(&project_id)) {
            if let Some(j) = jobs.into_iter().find(|x| x.id == job.id) {
                if j.status == "completed" {
                    let report = crate::tts::audio_validate::validate_narrated_video(
                        Path::new(&output_path),
                        false,
                    )?;
                    return Ok(serde_json::json!({ "job": j, "validation": report }));
                }
                if j.status == "failed" || j.status == "cancelled" {
                    return Err(AppError::Process(
                        j.error.unwrap_or_else(|| format!("Render {}", j.status)),
                    ));
                }
            }
        }
        if std::time::Instant::now() >= deadline {
            return Err(AppError::Process("Burn-in export timed out after 300s.".into()));
        }
    }
}

#[tauri::command]
pub fn nle_validate_lut(state: State<'_, AppState>, file_path: String) -> AppResult<(Option<String>, u32)> {
    let _ = state.nle.get_or_init(&state.paths.data_dir)?;
    validate_cube_lut(Path::new(&file_path)).map_err(AppError::Internal)
}

// ---- Audio Analysis & Smart Tools ----

#[tauri::command]
pub async fn nle_detect_silence(
    state: State<'_, AppState>,
    asset_id: String,
    noise_db: Option<f64>,
    min_duration_secs: Option<f64>,
) -> AppResult<Vec<SilenceSegment>> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let asset = rt.db.get_asset(&asset_id)?.ok_or_else(|| AppError::NotFound("Asset not found".into()))?;
    let src = PathBuf::from(asset.source_path);
    tokio::task::spawn_blocking(move || detect_silence(&src, noise_db.unwrap_or(-32.0), min_duration_secs.unwrap_or(0.5)))
        .await
        .map_err(|e| AppError::Internal(format!("Silence detection failed: {e}")))?
}

#[tauri::command]
pub async fn nle_measure_loudness(state: State<'_, AppState>, asset_id: String) -> AppResult<LoudnessReport> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let asset = rt.db.get_asset(&asset_id)?.ok_or_else(|| AppError::NotFound("Asset not found".into()))?;
    let src = PathBuf::from(asset.source_path);
    tokio::task::spawn_blocking(move || measure_loudness(&src))
        .await
        .map_err(|e| AppError::Internal(format!("Loudness check failed: {e}")))?
}

#[tauri::command]
pub async fn nle_detect_beats(
    state: State<'_, AppState>,
    asset_id: String,
    sensitivity: Option<f64>,
) -> AppResult<Vec<TimeUs>> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let asset = rt.db.get_asset(&asset_id)?.ok_or_else(|| AppError::NotFound("Asset not found".into()))?;
    let src = PathBuf::from(asset.source_path);
    tokio::task::spawn_blocking(move || detect_beats(&src, sensitivity.unwrap_or(0.5)))
        .await
        .map_err(|e| AppError::Internal(format!("Beat detection failed: {e}")))?
}

#[tauri::command]
pub async fn nle_detect_scenes(
    state: State<'_, AppState>,
    asset_id: String,
    threshold: Option<f64>,
) -> AppResult<Vec<TimeUs>> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let asset = rt.db.get_asset(&asset_id)?.ok_or_else(|| AppError::NotFound("Asset not found".into()))?;
    let src = PathBuf::from(asset.source_path);
    tokio::task::spawn_blocking(move || detect_scene_cuts(&src, threshold.unwrap_or(0.35)))
        .await
        .map_err(|e| AppError::Internal(format!("Scene detection failed: {e}")))?
}

// ---- Export & Render Queue ----

#[tauri::command]
pub fn nle_estimate_export_size(
    state: State<'_, AppState>,
    req: NleRenderRequest,
    duration_us: i64,
) -> AppResult<u64> {
    let _ = state.nle.get_or_init(&state.paths.data_dir)?;
    Ok(estimate_file_size_bytes(&req, duration_us))
}

#[tauri::command]
pub async fn nle_start_export(
    app: AppHandle,
    state: State<'_, AppState>,
    req: NleRenderRequest,
) -> AppResult<NleRenderJob> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.render_queue
        .start_export(Some(app), rt.db.clone(), rt.paths.clone(), req)
        .await
}

#[tauri::command]
pub async fn nle_cancel_export(state: State<'_, AppState>, job_id: String) -> AppResult<bool> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    Ok(rt.render_queue.cancel(&job_id).await)
}

#[tauri::command]
pub fn nle_list_render_jobs(
    state: State<'_, AppState>,
    project_id: Option<String>,
) -> AppResult<Vec<NleRenderJob>> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.list_render_jobs(project_id.as_deref())
}

// ---- Templates ----

#[tauri::command]
pub fn nle_list_templates(state: State<'_, AppState>) -> AppResult<Vec<NleTemplate>> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.list_templates()
}

#[tauri::command]
pub fn nle_save_template(
    state: State<'_, AppState>,
    name: String,
    category: String,
    description: String,
    timeline: NleTimeline,
) -> AppResult<NleTemplate> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let tpl = NleTemplate {
        id: uuid::Uuid::new_v4().to_string(),
        name,
        category,
        description,
        aspect: timeline.aspect_preset.clone(),
        built_in: false,
        timeline,
        created_at: Utc::now().to_rfc3339(),
    };
    rt.db.save_template(&tpl)?;
    Ok(tpl)
}

#[tauri::command]
pub fn nle_delete_template(state: State<'_, AppState>, template_id: String) -> AppResult<()> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.delete_template(&template_id)
}

// ---- Performance, Cache & Settings ----

#[tauri::command]
pub fn nle_get_performance_settings(state: State<'_, AppState>) -> AppResult<NlePerformanceSettings> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.get_performance_settings()
}

#[tauri::command]
pub fn nle_set_performance_settings(
    state: State<'_, AppState>,
    settings: NlePerformanceSettings,
) -> AppResult<()> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.set_performance_settings(&settings)
}

#[tauri::command]
pub fn nle_get_cache_usage(state: State<'_, AppState>) -> AppResult<NleCacheUsage> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    Ok(rt.db.cache_usage())
}

#[tauri::command]
pub fn nle_clear_cache(state: State<'_, AppState>, bucket: String) -> AppResult<u64> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.clear_cache_bucket(&bucket)
}

// ---- AI Model Manager & Narrow Agent Bridge ----

#[tauri::command]
pub fn nle_list_ai_models(state: State<'_, AppState>) -> AppResult<Vec<NleAiModelStatus>> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    Ok(inspect_ai_models(&rt.paths))
}

#[tauri::command]
pub fn nle_plan_agent_edit(
    state: State<'_, AppState>,
    project_id: String,
    instruction: String,
    timeline: NleTimeline,
) -> AppResult<NleAgentEditPlan> {
    let _ = state.nle.get_or_init(&state.paths.data_dir)?;
    Ok(plan_natural_language_edit(&project_id, &instruction, &timeline))
}

#[tauri::command]
pub fn nle_apply_agent_operations(
    state: State<'_, AppState>,
    timeline: NleTimeline,
    operations: Vec<NleEditOperation>,
    confirmed_destructive: bool,
) -> AppResult<NleTimeline> {
    let _ = state.nle.get_or_init(&state.paths.data_dir)?;
    apply_edit_operations(&timeline, &operations, confirmed_destructive)
}

// ---- Plugins ----

#[tauri::command]
pub fn nle_list_plugins(state: State<'_, AppState>) -> AppResult<Vec<NlePluginRecord>> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.list_plugins()
}

#[tauri::command]
pub fn nle_install_plugin(state: State<'_, AppState>, source_dir: String) -> AppResult<NlePluginRecord> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let rec = install_plugin_from_dir(Path::new(&source_dir), &rt.paths)?;
    rt.db.upsert_plugin(&rec)?;
    Ok(rec)
}

#[tauri::command]
pub fn nle_set_plugin_enabled(state: State<'_, AppState>, plugin_id: String, enabled: bool) -> AppResult<()> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.set_plugin_enabled(&plugin_id, enabled)
}

#[tauri::command]
pub fn nle_remove_plugin(state: State<'_, AppState>, plugin_id: String) -> AppResult<()> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let dir = rt.paths.plugins_dir.join(&plugin_id);
    if dir.is_dir() {
        let _ = std::fs::remove_dir_all(dir);
    }
    rt.db.delete_plugin(&plugin_id)
}

// ---- Universal Editor Tool API, Transactions, Checkpoints & AI Agent Editing ----

#[tauri::command]
pub fn nle_list_tools(state: State<'_, AppState>) -> AppResult<Vec<crate::video_editor::tools::ToolDefinition>> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    Ok(crate::video_editor::tools::list_tool_definitions(&rt.db))
}

#[tauri::command]
pub fn nle_invoke_tool(
    state: State<'_, AppState>,
    tool_name: String,
    args: serde_json::Value,
) -> AppResult<serde_json::Value> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    crate::video_editor::tools::invoke_tool(&rt.db, &tool_name, &args)
}

#[tauri::command]
pub fn nle_validate_transaction(
    state: State<'_, AppState>,
    transaction: crate::video_editor::transactions::EditorTransaction,
) -> AppResult<crate::video_editor::transactions::TransactionPreview> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    crate::video_editor::transactions::preview_transaction(
        &rt.db,
        &transaction,
        crate::video_editor::types::NlePermissionPolicy::ConfirmBeforeApply,
    )
}

#[tauri::command]
pub fn nle_preview_transaction(
    state: State<'_, AppState>,
    transaction: crate::video_editor::transactions::EditorTransaction,
    policy: Option<crate::video_editor::types::NlePermissionPolicy>,
) -> AppResult<crate::video_editor::transactions::TransactionPreview> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    crate::video_editor::transactions::preview_transaction(
        &rt.db,
        &transaction,
        policy.unwrap_or_default(),
    )
}

#[tauri::command]
pub fn nle_apply_transaction(
    state: State<'_, AppState>,
    transaction: crate::video_editor::transactions::EditorTransaction,
    policy: Option<crate::video_editor::types::NlePermissionPolicy>,
    confirmed: bool,
) -> AppResult<crate::video_editor::transactions::TransactionCommitResult> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    crate::video_editor::transactions::commit_transaction(
        &rt.db,
        &transaction,
        policy.unwrap_or_default(),
        confirmed,
    )
}

#[tauri::command]
pub fn nle_list_checkpoints(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<Vec<crate::video_editor::types::NleCheckpoint>> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.list_checkpoints(&project_id)
}

#[tauri::command]
pub fn nle_create_checkpoint(
    state: State<'_, AppState>,
    project_id: String,
    label: String,
) -> AppResult<crate::video_editor::types::NleCheckpoint> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.create_checkpoint(&project_id, &label, "manual")
}

#[tauri::command]
pub fn nle_restore_checkpoint(
    state: State<'_, AppState>,
    project_id: String,
    checkpoint_id: String,
) -> AppResult<NleProject> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.restore_checkpoint(&project_id, &checkpoint_id)
}

#[tauri::command]
pub fn nle_list_agent_sessions(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<Vec<crate::video_editor::types::NleAgentSession>> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.list_agent_sessions(&project_id)
}

#[tauri::command]
pub fn nle_list_agent_messages(
    state: State<'_, AppState>,
    session_id: String,
) -> AppResult<Vec<crate::video_editor::types::NleAgentMessage>> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.list_agent_messages(&session_id)
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn nle_run_agent_edit(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    session_id: Option<String>,
    agent_profile_id: Option<String>,
    model_id: Option<String>,
    mode: crate::video_editor::types::NleAgentMode,
    policy: crate::video_editor::types::NlePermissionPolicy,
    prompt: String,
    include_timeline: bool,
    selected_clip_ids: Vec<String>,
    include_media: bool,
    include_markers: bool,
    attachments: Vec<String>,
    attachment_names: Option<std::collections::HashMap<String, String>>,
) -> AppResult<(String, String)> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let proj = rt
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound("Project not found".into()))?;
    let profile = match agent_profile_id.as_deref() {
        Some("local-planner") | None => None,
        Some(pid) => Some(state.db.get_agent_profile(pid, &state.secrets)?
            .ok_or_else(|| AppError::NotFound("Agent profile not found".into()))?),
    };
    if profile.is_none() && !attachments.is_empty() {
        return Err(AppError::Validation("Select a configured agent to send attachments. The local planner works with the timeline only.".into()));
    }
    let lease = state.agent_runs.claim_project(&format!("nle:{project_id}"))?;
    let delivery = crate::attachments::prepare_delivery(
        &state, crate::attachments::AttachmentWorkspace::Editor, &project_id, attachments,
        attachment_names.unwrap_or_default(), profile.as_ref(), model_id.as_deref(),
    ).await?;
    let sid = match session_id {
        Some(s) if rt.db.list_agent_sessions(&project_id)?.iter().any(|session| session.id == s) => s,
        _ => {
            let title: String = prompt.chars().take(40).collect();
            rt.db.create_agent_session(&project_id, agent_profile_id.as_deref(), &title)?.id
        }
    };
    let compat = crate::video_editor::ai::onboarding::detect_agent_editing_protocols(
        profile.as_ref(),
        None,
    );
    let media_summary: Vec<serde_json::Value> = if include_media {
        rt.db
            .list_assets(&project_id)
            .unwrap_or_default()
            .into_iter()
            .map(|a| serde_json::json!({ "id": a.id, "name": a.name, "kind": a.kind, "duration_us": a.duration_us }))
            .collect()
    } else {
        Vec::new()
    };
    let mut full_prompt = crate::video_editor::ai::agent_orchestrator::build_auto_skill_nle_prompt(
        &rt.db,
        &proj,
        mode,
        policy,
        compat.selected_protocol,
        &prompt,
        include_timeline,
        &selected_clip_ids,
        include_media,
        include_markers,
        &media_summary,
    );
    full_prompt.push_str(&delivery.context);
    let run_id = crate::video_editor::ai::agent_orchestrator::run_agent_edit_job(
        app,
        rt.db.clone(),
        std::sync::Arc::clone(&state.secrets),
        rt.agent_runs.clone(),
        proj,
        sid.clone(),
        profile,
        model_id,
        mode,
        policy,
        prompt,
        full_prompt,
        delivery,
        lease,
    )
    .await?;
    Ok((run_id, sid))
}

#[tauri::command]
pub fn nle_get_editor_skill(
    state: State<'_, AppState>,
    tier: Option<String>,
    mode: Option<crate::video_editor::types::NleAgentMode>,
    prompt_hint: Option<String>,
    policy: Option<crate::video_editor::types::NlePermissionPolicy>,
) -> AppResult<crate::video_editor::ai::skill_generator::GeneratedEditorSkill> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let parsed_tier = crate::video_editor::ai::skill_generator::SkillTier::parse(
        tier.as_deref().unwrap_or("minimal"),
    );
    Ok(
        crate::video_editor::ai::skill_generator::generate_editor_skill(
            &rt.db,
            parsed_tier,
            mode,
            prompt_hint.as_deref(),
            policy.unwrap_or_default(),
        ),
    )
}

#[tauri::command]
pub fn nle_get_capability_registry(
    state: State<'_, AppState>,
    policy: Option<crate::video_editor::types::NlePermissionPolicy>,
) -> AppResult<crate::video_editor::ai::capability_registry::UniversalCapabilityRegistry> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    Ok(
        crate::video_editor::ai::capability_registry::build_capability_registry(
            &rt.db,
            policy.unwrap_or_default(),
        ),
    )
}

#[tauri::command]
pub async fn nle_detect_agent_protocols(
    state: State<'_, AppState>,
    profile_id: String,
) -> AppResult<crate::video_editor::ai::onboarding::AgentEditingCompatibility> {
    let _ = state.nle.get_or_init(&state.paths.data_dir)?;
    let profile = if profile_id == "local-planner" || profile_id.trim().is_empty() {
        None
    } else {
        state.db.get_agent_profile(&profile_id, &state.secrets)?
    };
    let kind_opt = profile.as_ref().map(|p| p.adapter_kind.clone());
    let discovered = if let Some(kind) = kind_opt {
        tokio::task::spawn_blocking(move || {
            crate::agents::discovery::discover_installed_agents()
                .into_iter()
                .find(|d| d.adapter_kind == kind)
        })
        .await
        .ok()
        .flatten()
    } else {
        None
    };
    Ok(crate::video_editor::ai::onboarding::detect_agent_editing_protocols(
        profile.as_ref(),
        discovered.as_ref(),
    ))
}

#[tauri::command]
pub async fn nle_run_agent_onboarding_test(
    state: State<'_, AppState>,
    profile_id: String,
    model_id: Option<String>,
) -> AppResult<crate::video_editor::ai::onboarding::AgentOnboardingTestReport> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let profile = if profile_id == "local-planner" || profile_id.trim().is_empty() {
        None
    } else {
        state.db.get_agent_profile(&profile_id, &state.secrets)?
    };
    let kind_opt = profile.as_ref().map(|p| p.adapter_kind.clone());
    let discovered = if let Some(kind) = kind_opt {
        tokio::task::spawn_blocking(move || {
            crate::agents::discovery::discover_installed_agents()
                .into_iter()
                .find(|d| d.adapter_kind == kind)
        })
        .await
        .ok()
        .flatten()
    } else {
        None
    };
    crate::video_editor::ai::onboarding::run_agent_onboarding_test(
        &rt.db,
        &state.secrets,
        profile.as_ref(),
        discovered.as_ref(),
        model_id,
    )
    .await
}

#[tauri::command]
pub async fn nle_cancel_agent_edit(state: State<'_, AppState>, run_id: String) -> AppResult<bool> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    Ok(rt.agent_runs.cancel(&run_id).await)
}

#[tauri::command]
pub fn nle_get_shortcuts(
    state: State<'_, AppState>,
) -> AppResult<std::collections::BTreeMap<String, String>> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.get_shortcuts()
}

#[tauri::command]
pub fn nle_set_shortcuts(
    state: State<'_, AppState>,
    shortcuts: std::collections::BTreeMap<String, String>,
) -> AppResult<()> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    rt.db.set_shortcuts(&shortcuts)
}

#[tauri::command]
pub fn nle_get_collaboration_status(
    state: State<'_, AppState>,
) -> AppResult<crate::video_editor::types::CollaborationConfig> {
    let _ = state.nle.get_or_init(&state.paths.data_dir)?;
    Ok(crate::video_editor::collaboration::get_collaboration_status())
}

// ---- AI Visual Review, QA & Self-Refinement ----

#[tauri::command]
pub fn nle_review_capabilities(
    state: State<'_, AppState>,
    profile_id: Option<String>,
    model_id: Option<String>,
) -> AppResult<serde_json::Value> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let profile = match profile_id.as_deref() {
        Some(pid) if !pid.trim().is_empty() && pid != "local-planner" => {
            state.db.get_agent_profile(pid, &state.secrets)?
        }
        _ => None,
    };
    let caps = crate::video_editor::review::build_capabilities(&rt.db, profile.as_ref(), model_id.as_deref());
    let model_cap = profile.as_ref().map(|p| {
        crate::modality::detect_model_capabilities(
            p,
            model_id.as_deref().unwrap_or(""),
            crate::modality::load_capability_overrides(&state.paths.data_dir).as_ref(),
        )
    });
    Ok(serde_json::json!({ "review": caps, "model": model_cap }))
}

#[tauri::command]
pub fn nle_review_artifact_data_url(
    state: State<'_, AppState>,
    project_id: String,
    artifact_path: String,
) -> AppResult<String> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    crate::video_editor::review::observe::artifact_data_url(&rt.db, &project_id, &artifact_path)
}

#[tauri::command]
pub async fn nle_review_invoke_tool(
    state: State<'_, AppState>,
    tool_name: String,
    args: serde_json::Value,
) -> AppResult<serde_json::Value> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let db = std::sync::Arc::clone(&rt.db);
    tokio::task::spawn_blocking(move || {
        crate::video_editor::review::invoke_review_tool(&db, &tool_name, &args)
    })
    .await
    .map_err(|e| AppError::Internal(format!("Review tool task failed: {e}")))?
}

#[tauri::command]
pub async fn nle_review_run_technical(
    state: State<'_, AppState>,
    project_id: String,
    mode: Option<String>,
    budget: Option<serde_json::Value>,
) -> AppResult<crate::video_editor::review::QualityReport> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let db = std::sync::Arc::clone(&rt.db);
    let flag = crate::video_editor::review::begin_review(&project_id);
    let budget = crate::video_editor::review::ReviewBudget::from_value(budget.as_ref());
    tokio::task::spawn_blocking(move || {
        crate::video_editor::review::inspect::run_technical_review(
            &db,
            &project_id,
            &budget,
            Some(flag.as_ref()),
            mode.as_deref(),
        )
    })
    .await
    .map_err(|e| AppError::Internal(format!("Review worker failed: {e}")))?
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn nle_review_run_agent(
    state: State<'_, AppState>,
    project_id: String,
    agent_profile_id: String,
    model_id: Option<String>,
    mode: Option<String>,
    budget: Option<serde_json::Value>,
    prompt: Option<String>,
    focus_timestamp_us: Option<i64>,
    allow_text_only: Option<bool>,
    attachments: Option<Vec<String>>,
    attachment_names: Option<std::collections::HashMap<String, String>>,
) -> AppResult<crate::video_editor::review::QualityReport> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let profile = state
        .db
        .get_agent_profile(&agent_profile_id, &state.secrets)?
        .ok_or_else(|| AppError::NotFound("Agent profile not found".into()))?;
    let delivery = crate::attachments::prepare_delivery(
        &state, crate::attachments::AttachmentWorkspace::Editor, &project_id,
        attachments.unwrap_or_default(), attachment_names.unwrap_or_default(),
        Some(&profile), model_id.as_deref(),
    ).await?;
    let flag = crate::video_editor::review::begin_review(&project_id);
    let budget = crate::video_editor::review::ReviewBudget::from_value(budget.as_ref());
    crate::video_editor::review::agent_review::run_agent_review_with_attachments(
        std::sync::Arc::clone(&rt.db),
        std::sync::Arc::clone(&state.secrets),
        profile,
        model_id,
        project_id,
        state.paths.data_dir.clone(),
        budget,
        mode.unwrap_or_else(|| "review_only".into()),
        prompt,
        focus_timestamp_us,
        allow_text_only.unwrap_or(false),
        flag,
        Some(delivery),
    )
    .await
}

#[tauri::command]
pub fn nle_review_list_reports(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<Vec<crate::video_editor::review::refine::ReportSummary>> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let project = crate::video_editor::review::project_or_not_found(&rt.db, &project_id)?;
    crate::video_editor::review::refine::list_reports(&rt.db, &project)
}

#[tauri::command]
pub fn nle_review_get_report(
    state: State<'_, AppState>,
    project_id: String,
    report_id: Option<String>,
) -> AppResult<crate::video_editor::review::QualityReport> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    crate::video_editor::review::refine::report_for_project(&rt.db, &project_id, report_id.as_deref())
}

#[tauri::command]
pub fn nle_review_create_plan(
    state: State<'_, AppState>,
    project_id: String,
    report_id: Option<String>,
    finding_ids: Option<Vec<String>>,
) -> AppResult<crate::video_editor::review::RefinementPlan> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let project = crate::video_editor::review::project_or_not_found(&rt.db, &project_id)?;
    crate::video_editor::review::refine::create_refinement_plan(
        &rt.db,
        &project,
        report_id.as_deref(),
        finding_ids,
        None,
    )
}

#[tauri::command]
pub fn nle_review_validate_plan(
    state: State<'_, AppState>,
    project_id: String,
    plan_id: String,
) -> AppResult<crate::video_editor::review::refine::PlanValidationResult> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let project = crate::video_editor::review::project_or_not_found(&rt.db, &project_id)?;
    crate::video_editor::review::refine::validate_plan(&rt.db, &project, &plan_id)
}

#[tauri::command]
pub fn nle_review_apply_plan(
    state: State<'_, AppState>,
    project_id: String,
    plan_id: String,
    mode: String,
    confirmed: Option<bool>,
    automatic: Option<bool>,
) -> AppResult<crate::video_editor::review::RefinementRecord> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let project = crate::video_editor::review::project_or_not_found(&rt.db, &project_id)?;
    crate::video_editor::review::refine::apply_plan(
        &rt.db,
        &project,
        &plan_id,
        &mode,
        confirmed.unwrap_or(false),
        automatic.unwrap_or(true),
    )
}

#[tauri::command]
pub async fn nle_review_verify_refinement(
    state: State<'_, AppState>,
    project_id: String,
    refinement_id: String,
    budget: Option<serde_json::Value>,
) -> AppResult<crate::video_editor::review::RefinementRecord> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let db = std::sync::Arc::clone(&rt.db);
    let flag = crate::video_editor::review::begin_review(&project_id);
    let budget = crate::video_editor::review::ReviewBudget::from_value(budget.as_ref());
    tokio::task::spawn_blocking(move || {
        let project = crate::video_editor::review::project_or_not_found(&db, &project_id)?;
        crate::video_editor::review::refine::verify_refinement(
            &db,
            &project,
            &refinement_id,
            &budget,
            Some(flag.as_ref()),
        )
    })
    .await
    .map_err(|e| AppError::Internal(format!("Verification worker failed: {e}")))?
}

#[tauri::command]
pub fn nle_review_revert_refinement(
    state: State<'_, AppState>,
    project_id: String,
    refinement_id: String,
) -> AppResult<crate::video_editor::review::RefinementRecord> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let project = crate::video_editor::review::project_or_not_found(&rt.db, &project_id)?;
    crate::video_editor::review::refine::revert_refinement(&rt.db, &project, &refinement_id)
}

#[tauri::command]
pub fn nle_review_accept_revision(
    state: State<'_, AppState>,
    project_id: String,
    refinement_id: String,
) -> AppResult<crate::video_editor::review::RefinementRecord> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let project = crate::video_editor::review::project_or_not_found(&rt.db, &project_id)?;
    crate::video_editor::review::refine::accept_revision(&rt.db, &project, &refinement_id)
}

#[tauri::command]
pub fn nle_review_list_history(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<Vec<crate::video_editor::review::RefinementRecord>> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let project = crate::video_editor::review::project_or_not_found(&rt.db, &project_id)?;
    crate::video_editor::review::refine::list_refinements(&rt.db, &project)
}

#[tauri::command]
pub async fn nle_review_run_controller(
    state: State<'_, AppState>,
    project_id: String,
    mode: String,
    confirmed: Option<bool>,
    budget: Option<serde_json::Value>,
) -> AppResult<crate::video_editor::review::refine::RefinementOutcome> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let db = std::sync::Arc::clone(&rt.db);
    let flag = crate::video_editor::review::begin_review(&project_id);
    let budget = crate::video_editor::review::ReviewBudget::from_value(budget.as_ref());
    tokio::task::spawn_blocking(move || {
        crate::video_editor::review::refine::run_refinement_controller(
            &db,
            &project_id,
            &mode,
            confirmed.unwrap_or(false),
            &budget,
            Some(flag.as_ref()),
        )
    })
    .await
    .map_err(|e| AppError::Internal(format!("Refinement controller worker failed: {e}")))?
}

#[tauri::command]
pub fn nle_review_cancel(state: State<'_, AppState>, project_id: String) -> AppResult<bool> {
    let _ = state.nle.get_or_init(&state.paths.data_dir)?;
    Ok(crate::video_editor::review::request_cancel(&project_id))
}

#[tauri::command]
pub fn nle_review_compare_revisions(
    state: State<'_, AppState>,
    project_id: String,
    before_revision: Option<i64>,
    after_revision: Option<i64>,
    time_us: Option<i64>,
    refinement_id: Option<String>,
) -> AppResult<serde_json::Value> {
    let rt = state.nle.get_or_init(&state.paths.data_dir)?;
    let project = crate::video_editor::review::project_or_not_found(&rt.db, &project_id)?;
    let assets = rt.db.list_assets(&project_id)?;
    let mut args = serde_json::Map::new();
    if let Some(v) = before_revision { args.insert("before_revision".into(), serde_json::json!(v)); }
    if let Some(v) = after_revision { args.insert("after_revision".into(), serde_json::json!(v)); }
    if let Some(v) = time_us { args.insert("time_us".into(), serde_json::json!(v)); }
    if let Some(v) = refinement_id { args.insert("refinement_id".into(), serde_json::json!(v)); }
    crate::video_editor::review::refine::compare_revisions(
        &rt.db,
        &project,
        &assets,
        &serde_json::Value::Object(args),
        &crate::video_editor::review::ReviewBudget::default(),
    )
}

pub(crate) fn nle_delete_assets_impl(
    nle_db: &crate::video_editor::storage::NleDatabase,
    studio_db: &crate::db::Database,
    nle_paths: &crate::video_editor::security::NlePaths,
    data_dir: &Path,
    project_id: &str,
    asset_ids: &[String],
    mode: &str,
    remove_clips: bool,
    allow_external_delete: bool,
) -> AppResult<NleDeleteAssetsResult> {
    if nle_db.has_active_render_job(project_id)? {
        return Err(AppError::Conflict(
            "Stop the active NLE export before deleting media assets".into(),
        ));
    }
    if mode != "remove_library" && mode != "move_to_trash" && mode != "permanent_delete" {
        return Err(AppError::Validation(format!(
            "Unsupported NLE media delete mode: '{mode}'"
        )));
    }
    let report = compute_nle_media_lifecycle(nle_db, studio_db, project_id)?;
    let mut proj = nle_db
        .get_project(project_id)?
        .ok_or_else(|| AppError::NotFound(format!("NLE project '{project_id}' not found")))?;
    let trash_root = crate::trash_util::resolve_trash_root(data_dir);

    let mut targets = Vec::new();
    for aid in asset_ids {
        let Some(asset) = nle_db.get_asset(aid)? else {
            continue;
        };
        if asset.project_id != project_id {
            return Err(AppError::PermissionDenied("Asset belongs to another project".into()));
        }
        if let Some(inf) = report.items.get(aid) {
            if inf.reference_count > 0 && !remove_clips {
                return Err(AppError::Conflict(format!(
                    "'{}' is used by {} timeline clip(s): {}",
                    asset.name,
                    inf.reference_count,
                    inf.reference_locations.join(", ")
                )));
            }
            if mode != "remove_library" && inf.used_by_other_project {
                return Err(AppError::PermissionDenied(format!(
                    "Cannot delete '{}' physically: referenced by another project",
                    asset.name
                )));
            }
        }
        if mode != "remove_library" {
            let p = Path::new(&asset.source_path);
            let managed_root = std::fs::canonicalize(&nle_paths.projects_dir).ok();
            let link_meta = std::fs::symlink_metadata(p).map_err(|_| {
                AppError::NotFound(format!("Source file '{}' does not exist on disk.", asset.name))
            })?;
            if link_meta.file_type().is_symlink() || !link_meta.is_file() {
                return Err(AppError::PermissionDenied(format!(
                    "Refusing to delete non-regular or symlinked file '{}'.",
                    asset.name
                )));
            }
            let canon_p = std::fs::canonicalize(p)?;
            let in_managed = managed_root.is_some_and(|mr| canon_p.starts_with(&mr));
            if !asset.managed_copy || !in_managed {
                if !allow_external_delete {
                    return Err(AppError::PermissionDenied(format!(
                        "External source file '{}' requires explicit authorization before physical deletion.",
                        asset.name
                    )));
                }
                crate::commands::projects::validate_external_file_delete(data_dir, &canon_p, mode)?;
            }
        }
        targets.push(asset);
    }

    let mut deleted_ids = Vec::new();
    let mut freed_bytes = 0u64;
    let mut undo_tokens = Vec::new();
    let target_set: std::collections::HashSet<String> =
        targets.iter().map(|a| a.id.clone()).collect();

    let mut updated_project = None;
    if remove_clips && !target_set.is_empty() {
        let mut changed = false;
        for tr in &mut proj.timeline.tracks {
            let before = tr.clips.len();
            tr.clips
                .retain(|c| !c.asset_id.as_ref().is_some_and(|id| target_set.contains(id)));
            if tr.clips.len() != before {
                changed = true;
            }
        }
        if changed {
            proj.timeline.duration_us = proj
                .timeline
                .tracks
                .iter()
                .flat_map(|t| t.clips.iter())
                .map(|c| c.start_us + c.duration_us)
                .max()
                .unwrap_or(0);
            updated_project = Some(nle_db.save_project_timeline(
                project_id,
                Some(&proj.name),
                proj.timeline,
                false,
            )?);
        }
    }

    for asset in targets {
        let trash_token = if mode == "move_to_trash" {
            Some(crate::trash_util::move_to_xdg_trash(
                &trash_root,
                Path::new(&asset.source_path),
            )?)
        } else if mode == "permanent_delete" {
            std::fs::remove_file(&asset.source_path)?;
            None
        } else {
            None
        };
        if mode != "remove_library" {
            freed_bytes = freed_bytes.saturating_add(asset.file_size);
        }
        nle_db.delete_asset(&asset.id)?;
        deleted_ids.push(asset.id.clone());
        undo_tokens.push(NleMediaTrashUndoToken {
            asset,
            trash_token,
        });
    }

    let remaining_paths = nle_db.all_asset_paths().unwrap_or_default();
    for tok in &undo_tokens {
        cleanup_nle_sidecar_if_unreferenced(
            &remaining_paths,
            tok.asset.proxy_path.as_deref(),
            &nle_paths.cache_root,
        );
        cleanup_nle_sidecar_if_unreferenced(
            &remaining_paths,
            tok.asset.thumbnail_path.as_deref(),
            &nle_paths.cache_root,
        );
        cleanup_nle_sidecar_if_unreferenced(
            &remaining_paths,
            tok.asset.waveform_path.as_deref(),
            &nle_paths.cache_root,
        );
    }

    Ok(NleDeleteAssetsResult {
        deleted_ids,
        freed_bytes,
        undo_tokens,
        updated_project,
    })
}

#[cfg(test)]
mod nle_lifecycle_tests {
    use super::*;

    fn mk_asset(id: &str, pid: &str, name: &str, path: &Path, managed: bool, size: u64) -> NleMediaAsset {
        NleMediaAsset {
            id: id.into(),
            project_id: pid.into(),
            name: name.into(),
            source_path: path.to_string_lossy().into_owned(),
            managed_copy: managed,
            kind: "image".into(),
            duration_us: 5_000_000,
            width: Some(64),
            height: Some(64),
            fps_num: Some(30),
            fps_den: Some(1),
            video_codec: None,
            audio_codec: None,
            sample_rate: None,
            channels: None,
            file_size: size,
            proxy_path: None,
            thumbnail_path: None,
            waveform_path: None,
            folder: String::new(),
            tags: vec![],
            missing: false,
            created_at: Utc::now().to_rfc3339(),
        }
    }

    #[test]
    fn nle_media_lifecycle_guards_refs_external_shared_active_and_restores_trash() {
        let base = std::env::temp_dir().join(format!("fb_nle_lc_{}", uuid::Uuid::new_v4()));
        let app_paths = crate::paths::AppPaths::from_roots(base.join("data"), base.join("config")).unwrap();
        let studio_db = crate::db::Database::open(&app_paths).unwrap();
        let nle_paths = crate::video_editor::security::NlePaths::from_roots(
            app_paths.data_dir.join("video-editor"),
            app_paths.cache_dir.join("video-editor"),
        ).unwrap();
        let nle_db = crate::video_editor::storage::NleDatabase::open(nle_paths.clone()).unwrap();

        let tl = NleTimeline::default_for_resolution(1920, 1080, RationalFps { num: 30, den: 1 }, "16:9");
        let p1 = nle_db.create_project("NLE One", tl.clone()).unwrap();
        let p2 = nle_db.create_project("NLE Two", tl).unwrap();

        let p1_media = nle_paths.project_dir(&p1.id).unwrap().join("media");
        std::fs::create_dir_all(&p1_media).unwrap();
        let ref_file = p1_media.join("used.png");
        let unused_file = p1_media.join("unused.png");
        let dup_file = p1_media.join("dup.png");
        let shared_file = p1_media.join("shared.png");
        let ext_file = base.join("external.png");
        let proxy_file = nle_paths.proxies_dir.join("unused_proxy.mp4");
        for (f, bytes) in [
            (&ref_file, b"REF_BYTES_1234"),
            (&unused_file, b"SAME_DUP_DATA!"),
            (&dup_file, b"SAME_DUP_DATA!"),
            (&shared_file, b"SHARED_BYTES!!"),
            (&ext_file, b"EXTERNAL_KEEP!"),
            (&proxy_file, b"PROXY_SIDECAR!"),
        ] {
            std::fs::write(f, bytes).unwrap();
        }

        let mut a_ref = mk_asset("a-ref", &p1.id, "used.png", &ref_file, true, 14);
        a_ref.proxy_path = None;
        let mut a_unused = mk_asset("a-unused", &p1.id, "unused.png", &unused_file, true, 14);
        a_unused.proxy_path = Some(proxy_file.to_string_lossy().into_owned());
        let a_dup = mk_asset("a-dup", &p1.id, "dup.png", &dup_file, true, 14);
        let a_shared = mk_asset("a-shared", &p1.id, "shared.png", &shared_file, true, 14);
        let a_shared_p2 = mk_asset("a-shared-p2", &p2.id, "shared.png", &shared_file, false, 14);
        let a_ext = mk_asset("a-ext", &p1.id, "external.png", &ext_file, false, 14);
        let a_miss = mk_asset("a-miss", &p1.id, "gone.png", &p1_media.join("gone.png"), true, 10);
        for a in [&a_ref, &a_unused, &a_dup, &a_shared, &a_shared_p2, &a_ext, &a_miss] {
            nle_db.upsert_asset(a).unwrap();
        }

        // Attach a-ref to timeline
        let mut tl1 = p1.timeline.clone();
        tl1.tracks[0].clips.push(crate::video_editor::types::NleClip {
            id: "c1".into(),
            name: "Used Clip".into(),
            kind: crate::video_editor::types::ClipKind::Image,
            asset_id: Some("a-ref".into()),
            start_us: 0,
            duration_us: 2_000_000,
            source_in_us: 0,
            source_out_us: 2_000_000,
            speed: 1.0,
            speed_ramp: vec![],
            reverse: false,
            freeze_frame_us: None,
            transform: Default::default(),
            crop: Default::default(),
            flip_h: false,
            flip_v: false,
            opacity: 1.0,
            blend_mode: crate::video_editor::types::BlendMode::Normal,
            color: Default::default(),
            masks: vec![],
            chroma_key: Default::default(),
            luma_key: Default::default(),
            track_matte_clip_id: None,
            effects: vec![],
            transition_in: None,
            transition_out: None,
            keyframes: vec![],
            audio: Default::default(),
            text: None,
            subtitles: vec![],
            ass_meta: None,
            graphic: None,
            linked_clip_id: None,
            group_id: None,
            compound_id: None,
            color_tag: None,
            enabled: true,
        });
        nle_db.save_project_timeline(&p1.id, Some(&p1.name), tl1, false).unwrap();

        let report = compute_nle_media_lifecycle(&nle_db, &studio_db, &p1.id).unwrap();
        assert_eq!(report.items["a-ref"].reference_count, 1);
        assert!(!report.items["a-ref"].is_unused);
        assert!(report.items["a-unused"].is_unused);
        assert!(report.items["a-shared"].used_by_other_project);
        assert!(report.missing_asset_ids.contains(&"a-miss".to_string()));
        assert_eq!(report.duplicate_groups.len(), 1);

        // Referenced delete blocked without remove_clips
        assert!(matches!(
            nle_delete_assets_impl(&nle_db, &studio_db, &nle_paths, &app_paths.data_dir, &p1.id, &["a-ref".into()], "move_to_trash", false, false),
            Err(AppError::Conflict(_))
        ));
        // Shared cross-project delete blocked physically
        assert!(matches!(
            nle_delete_assets_impl(&nle_db, &studio_db, &nle_paths, &app_paths.data_dir, &p1.id, &["a-shared".into()], "move_to_trash", true, true),
            Err(AppError::PermissionDenied(_))
        ));
        // External source delete blocked without explicit opt-in, allowed with opt-in & restorable
        assert!(matches!(
            nle_delete_assets_impl(&nle_db, &studio_db, &nle_paths, &app_paths.data_dir, &p1.id, &["a-ext".into()], "move_to_trash", true, false),
            Err(AppError::PermissionDenied(_))
        ));
        let del_ext = nle_delete_assets_impl(&nle_db, &studio_db, &nle_paths, &app_paths.data_dir, &p1.id, &["a-ext".into()], "move_to_trash", true, true).unwrap();
        assert!(!ext_file.exists());
        let trash_root = crate::trash_util::resolve_trash_root(&app_paths.data_dir);
        crate::trash_util::restore_from_xdg_trash(&trash_root, del_ext.undo_tokens[0].trash_token.as_ref().unwrap(), ext_file.parent().unwrap()).unwrap();
        assert!(ext_file.is_file());
        // Trash managed unused asset -> cleans unreferenced proxy sidecar -> restore brings asset back
        let del_unused = nle_delete_assets_impl(&nle_db, &studio_db, &nle_paths, &app_paths.data_dir, &p1.id, &["a-unused".into()], "move_to_trash", false, false).unwrap();
        assert!(!unused_file.exists());
        assert!(!proxy_file.exists());
        crate::trash_util::restore_from_xdg_trash(&trash_root, del_unused.undo_tokens[0].trash_token.as_ref().unwrap(), &nle_paths.projects_dir).unwrap();
        assert!(unused_file.is_file());

        // Remove referenced asset with remove_clips=true clears timeline clip cleanly
        let del_ref = nle_delete_assets_impl(&nle_db, &studio_db, &nle_paths, &app_paths.data_dir, &p1.id, &["a-ref".into()], "remove_library", true, false).unwrap();
        assert!(del_ref.updated_project.unwrap().timeline.tracks[0].clips.is_empty());

        // Active NLE render job blocks project & asset deletion
        nle_db.upsert_render_job(&NleRenderJob {
            id: "job-1".into(),
            project_id: p1.id.clone(),
            output_path: "/tmp/out.mp4".into(),
            format: "mp4".into(),
            video_codec: "libx264".into(),
            audio_codec: Some("aac".into()),
            width: 1920,
            height: 1080,
            fps: RationalFps { num: 30, den: 1 },
            status: "running".into(),
            progress: 0.2,
            eta_secs: None,
            error: None,
            hardware_encoder: false,
            encoder_used: Some("libx264".into()),
            file_size_bytes: Some(0),
            started_at: Utc::now().to_rfc3339(),
            finished_at: None,
        }).unwrap();
        assert!(matches!(nle_db.delete_project(&p1.id), Err(AppError::Conflict(_))));
        assert!(matches!(
            nle_delete_assets_impl(&nle_db, &studio_db, &nle_paths, &app_paths.data_dir, &p1.id, &["a-dup".into()], "move_to_trash", false, false),
            Err(AppError::Conflict(_))
        ));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn lifecycle_stress_50_projects_and_100_media_cycles_keeps_sqlite_healthy() {
        let base = std::env::temp_dir().join(format!("fb_lc_stress_{}", uuid::Uuid::new_v4()));
        let paths = crate::paths::AppPaths::from_roots(base.join("data"), base.join("config")).unwrap();
        let db = crate::db::Database::open(&paths).unwrap();
        let runs = crate::agents::runner::AgentRunManager::default();

        let fd_before = std::fs::read_dir("/proc/self/fd").map(|d| d.count()).unwrap_or(0);
        let t0 = std::time::Instant::now();
        for i in 0..50 {
            let pid = format!("stress-p-{i}");
            let pdir = paths.projects_dir.join(&pid);
            std::fs::create_dir_all(pdir.join("assets/media")).unwrap();
            std::fs::write(pdir.join("index.html"), b"<html></html>").unwrap();
            let now = Utc::now().to_rfc3339();
            db.insert_project(&crate::db::models::Project {
                id: pid.clone(),
                name: format!("Stress {i}"),
                root_path: pdir.to_string_lossy().into_owned(),
                engine_id: "hyperframes".into(),
                agent_profile_id: None,
                model_id: None,
                selected_skills: vec![],
                archived: false,
                template_id: None,
                created_at: now.clone(),
                updated_at: now.clone(),
                last_opened_at: now,
            }).unwrap();
            crate::commands::projects::delete_project_impl(
                &db, &paths, &runs, false, None, &pid, "permanent_delete", Some(&format!("Stress {i}")), false,
            ).unwrap();
        }
        let media_pid = "stress-media";
        let mdir = paths.projects_dir.join(media_pid);
        std::fs::create_dir_all(mdir.join("assets/media")).unwrap();
        let now = Utc::now().to_rfc3339();
        db.insert_project(&crate::db::models::Project {
            id: media_pid.into(),
            name: "Stress Media".into(),
            root_path: mdir.to_string_lossy().into_owned(),
            engine_id: "hyperframes".into(),
            agent_profile_id: None,
            model_id: None,
            selected_skills: vec![],
            archived: false,
            template_id: None,
            created_at: now.clone(),
            updated_at: now.clone(),
            last_opened_at: now,
        }).unwrap();
        for j in 0..100 {
            let rel = format!("assets/media/item-{j}.png");
            std::fs::write(mdir.join(&rel), format!("IMG-{j}").as_bytes()).unwrap();
            crate::commands::media::delete_project_media_impl(
                &db, &paths, media_pid, &[rel], "permanent_delete", false, false, false,
            ).unwrap();
        }
        let elapsed_ms = t0.elapsed().as_millis() as u64;
        let fd_after = std::fs::read_dir("/proc/self/fd").map(|d| d.count()).unwrap_or(0);
        let conn = rusqlite::Connection::open_with_flags(
            &paths.db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        ).unwrap();
        let integrity: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
        drop(conn);
        assert_eq!(integrity, "ok");
        assert!(std::fs::read_dir(mdir.join("assets/media")).unwrap().count() == 0);
        let _ = std::fs::remove_dir_all(&base);
        eprintln!("LIFECYCLE_STRESS_JSON={}", serde_json::json!({
            "projectCycles": 50,
            "mediaCycles": 100,
            "elapsedMs": elapsed_ms,
            "fdBefore": fd_before,
            "fdAfter": fd_after,
            "sqliteIntegrity": integrity,
            "pass": true
        }));
    }
}
