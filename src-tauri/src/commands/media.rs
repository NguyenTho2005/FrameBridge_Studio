use crate::engines::media_probe::{
    ensure_video_thumbnail, extract_waveform_peaks, probe_media, MediaMetadata, WaveformData,
};
use crate::error::{AppError, AppResult};
use crate::paths::{ensure_within_root, resolve_executable, validate_existing_dir};
use crate::state::AppState;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tauri::State;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMediaItem {
    pub id: String,
    pub name: String,
    pub rel_path: String,
    pub abs_path: String,
    pub category: String, // "video" | "image" | "audio" | "output" | "source"
    pub size_bytes: u64,
    pub modified_ms: u128,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attribution: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license_verified: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commercial_use: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

#[tauri::command]
pub async fn list_project_media(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<Vec<ProjectMediaItem>> {
    let proj = state
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let meta_by_rel: std::collections::HashMap<String, crate::db::models::ProjectMediaAssetRecord> =
        state
            .db
            .list_project_media_assets(&project_id)
            .unwrap_or_default()
            .into_iter()
            .map(|r| (r.relative_path.clone(), r))
            .collect();
    tokio::task::spawn_blocking(move || {
        let root = validate_existing_dir(Path::new(&proj.root_path))?;
        let mut items = Vec::new();
        collect_media_items(&root, &root, &mut items);
        for item in &mut items {
            if let Some(meta) = meta_by_rel.get(&item.rel_path) {
                item.license = meta.license.clone();
                item.license_url = meta.license_url.clone();
                item.author = meta.author.clone();
                item.attribution = meta.attribution.clone();
                item.source_url = (!meta.source_url.is_empty()).then(|| meta.source_url.clone());
                item.license_verified = Some(meta.license_verified);
                item.commercial_use = Some(meta.commercial_use.clone());
                item.width = meta.width;
                item.height = meta.height;
            }
        }
        items.sort_by(|a, b| b.modified_ms.cmp(&a.modified_ms));
        Ok(items)
    })
    .await
    .map_err(media_worker_error)?
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveMediaSearchSettingsInput {
    pub settings: crate::db::models::MediaSearchSettings,
    #[serde(default)]
    pub openverse_api_key: Option<String>,
    #[serde(default)]
    pub clear_openverse_key: bool,
    #[serde(default)]
    pub github_token: Option<String>,
    #[serde(default)]
    pub clear_github_token: bool,
    #[serde(default)]
    pub searxng_api_key: Option<String>,
    #[serde(default)]
    pub clear_searxng_key: bool,
    #[serde(default)]
    pub custom_api_keys: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub clear_custom_keys: Vec<String>,
}

#[tauri::command]
pub fn get_media_search_settings(
    state: State<'_, AppState>,
) -> AppResult<crate::db::models::MediaSearchSettings> {
    state.db.get_media_search_settings(&state.secrets)
}

#[tauri::command]
pub fn save_media_search_settings(
    state: State<'_, AppState>,
    input: SaveMediaSearchSettingsInput,
) -> AppResult<crate::db::models::MediaSearchSettings> {
    if input.clear_openverse_key {
        let _ = state.secrets.delete("media_search:openverse");
    } else if let Some(val) = input.openverse_api_key.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        state.secrets.set("media_search:openverse", val)?;
    }
    if input.clear_github_token {
        let _ = state.secrets.delete("media_search:github");
    } else if let Some(val) = input.github_token.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        state.secrets.set("media_search:github", val)?;
    }
    if input.clear_searxng_key {
        let _ = state.secrets.delete("media_search:searxng");
    } else if let Some(val) = input.searxng_api_key.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        state.secrets.set("media_search:searxng", val)?;
    }
    for id in &input.clear_custom_keys {
        let _ = state.secrets.delete(&format!("media_search:custom:{id}"));
    }
    for (id, val) in &input.custom_api_keys {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            state.secrets.set(&format!("media_search:custom:{id}"), trimmed)?;
        }
    }
    state.db.save_media_search_settings(&input.settings)?;
    state.db.get_media_search_settings(&state.secrets)
}

#[tauri::command]
pub fn list_project_media_assets(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<Vec<crate::db::models::ProjectMediaAssetRecord>> {
    state.db.list_project_media_assets(&project_id)
}

fn collect_media_items(root: &Path, dir: &Path, out: &mut Vec<ProjectMediaItem>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_symlink() { continue; }
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if dir.ends_with("assets/attachments") && name.starts_with('.') { continue; }
        if kind.is_dir() {
            if (dir == root.join("out") && name.starts_with(".render-")) || matches!(
                name.as_str(),
                ".git" | "node_modules" | "target" | ".cache" | ".next"
            ) {
                continue;
            }
            collect_media_items(root, &p, out);
        } else if kind.is_file() {
            let Ok(meta) = fs::metadata(&p) else {
                continue;
            };
            let rel = p
                .strip_prefix(root)
                .map(|r| r.to_string_lossy().into_owned())
                .unwrap_or_else(|_| name.clone());
            let category = classify_file(&rel, &name);
            let modified_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis())
                .unwrap_or(0);
            let display_name = if dir.ends_with("assets/attachments") {
                crate::attachments::asset_display_name(&name).to_owned()
            } else {
                name
            };
            out.push(ProjectMediaItem {
                id: rel.clone(),
                name: display_name,
                rel_path: rel,
                abs_path: p.to_string_lossy().into_owned(),
                category,
                size_bytes: meta.len(),
                modified_ms,
                license: None,
                license_url: None,
                author: None,
                attribution: None,
                source_url: None,
                license_verified: None,
                commercial_use: None,
                width: None,
                height: None,
            });
        }
    }
}

fn classify_file(rel: &str, name: &str) -> String {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let in_output_dir =
        rel.starts_with("out/") || rel.starts_with("dist/") || rel.starts_with("renders/");
    match ext.as_str() {
        "mp4" | "webm" | "mov" | "mkv" => {
            if in_output_dir {
                "output".into()
            } else {
                "video".into()
            }
        }
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" => "image".into(),
        "wav" | "mp3" | "ogg" | "flac" | "m4a" | "aac" => "audio".into(),
        _ => "source".into(),
    }
}

#[tauri::command]
pub fn import_project_media(
    state: State<'_, AppState>,
    project_id: String,
    source_paths: Vec<String>,
) -> AppResult<Vec<ProjectMediaItem>> {
    let proj = state
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let root = validate_existing_dir(Path::new(&proj.root_path))?;
    let assets_dir = root.join("assets");
    fs::create_dir_all(&assets_dir)?;

    let mut imported = Vec::new();
    for raw in source_paths {
        let src = PathBuf::from(raw.trim());
        if !src.is_file() {
            continue;
        }
        let file_name = src
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| AppError::InvalidPath("Invalid source file name".into()))?;
        let mut dst = assets_dir.join(file_name);
        if dst.exists() {
            let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("asset");
            let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("");
            let suffix = &uuid::Uuid::new_v4().to_string()[..6];
            let new_name = if ext.is_empty() {
                format!("{stem}_{suffix}")
            } else {
                format!("{stem}_{suffix}.{ext}")
            };
            dst = assets_dir.join(new_name);
        }
        fs::copy(&src, &dst)?;
        let meta = fs::metadata(&dst)?;
        let rel = dst
            .strip_prefix(&root)
            .map(|r| r.to_string_lossy().into_owned())
            .unwrap_or_else(|_| file_name.to_string());
        imported.push(ProjectMediaItem {
            id: rel.clone(),
            name: dst
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(file_name)
                .to_string(),
            rel_path: rel.clone(),
            abs_path: dst.to_string_lossy().into_owned(),
            category: classify_file(&rel, file_name),
            size_bytes: meta.len(),
            modified_ms: 0,
            license: None,
            license_url: None,
            author: None,
            attribution: None,
            source_url: None,
            license_verified: None,
            commercial_use: None,
            width: None,
            height: None,
        });
    }
    Ok(imported)
}

#[tauri::command]
pub async fn probe_media_file(
    state: State<'_, AppState>,
    file_path: String,
) -> AppResult<MediaMetadata> {
    let p = PathBuf::from(&file_path);
    if !state.db.is_registered_project_path(&p)? {
        return Err(AppError::PermissionDenied(
            "Media file outside registered projects".into(),
        ));
    }
    tokio::task::spawn_blocking(move || probe_media(&p))
        .await
        .map_err(media_worker_error)?
}

#[tauri::command]
pub async fn get_waveform_peaks(
    state: State<'_, AppState>,
    file_path: String,
    buckets: Option<usize>,
) -> AppResult<WaveformData> {
    let p = PathBuf::from(&file_path);
    if !state.db.is_registered_project_path(&p)? {
        return Err(AppError::PermissionDenied(
            "Media file outside registered projects".into(),
        ));
    }
    tokio::task::spawn_blocking(move || extract_waveform_peaks(&p, buckets.unwrap_or(400)))
        .await
        .map_err(media_worker_error)?
}

#[tauri::command]
pub async fn get_video_thumbnail(
    state: State<'_, AppState>,
    file_path: String,
) -> AppResult<String> {
    let p = PathBuf::from(&file_path);
    if !state.db.is_registered_project_path(&p)? {
        return Err(AppError::PermissionDenied(
            "Media file outside registered projects".into(),
        ));
    }
    let previews = state.paths.previews_dir.clone();
    tokio::task::spawn_blocking(move || ensure_video_thumbnail(&p, &previews))
        .await
        .map_err(media_worker_error)?
}

fn media_worker_error(error: tokio::task::JoinError) -> AppError {
    AppError::Internal(format!("Media worker failed: {error}"))
}

// ---------- Studio Media Lifecycle, Dependency Tracking, Cleanup & Trash/Undo ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMediaUsageInfo {
    pub rel_path: String,
    pub content_hash: Option<String>,
    pub reference_count: usize,
    pub reference_locations: Vec<String>,
    pub used_by_other_project: bool,
    pub active_render: bool,
    pub is_unused: bool,
    pub duplicate_group: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaDuplicateGroup {
    pub content_hash: String,
    pub rel_paths: Vec<String>,
    pub file_size: u64,
    pub reclaimable_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMediaLifecycleReport {
    pub items: std::collections::BTreeMap<String, ProjectMediaUsageInfo>,
    pub unused_rel_paths: Vec<String>,
    pub duplicate_groups: Vec<MediaDuplicateGroup>,
    pub missing_assets: Vec<crate::db::models::ProjectMediaAssetRecord>,
    pub reclaimable_unused_bytes: u64,
    pub reclaimable_duplicate_bytes: u64,
    pub project_is_managed: bool,
    pub active_tts: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaTrashUndoToken {
    pub relative_path: String,
    pub trash_token: Option<crate::trash_util::TrashUndoToken>,
    pub saved_record: Option<crate::db::models::ProjectMediaAssetRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaDeleteResult {
    pub deleted_rel_paths: Vec<String>,
    pub freed_bytes: u64,
    pub undo_tokens: Vec<MediaTrashUndoToken>,
}

fn sha256_file_streaming(path: &Path) -> AppResult<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn collect_source_texts(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if ft.is_dir() {
            if matches!(
                name.as_str(),
                ".git" | "node_modules" | "target" | ".cache" | ".next" | "out"
            ) || name.starts_with(".render-")
            {
                continue;
            }
            if out.len() < 400 {
                collect_source_texts(root, &p, out);
            }
        } else if ft.is_file() {
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !matches!(
                ext.as_str(),
                "html" | "htm" | "tsx" | "ts" | "jsx" | "js" | "css" | "json" | "srt" | "ass" | "vtt" | "md" | "txt"
            ) {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.len() > 4 * 1024 * 1024 {
                continue;
            }
            if let Ok(content) = fs::read_to_string(&p) {
                let rel = p
                    .strip_prefix(root)
                    .map(|r| r.to_string_lossy().into_owned())
                    .unwrap_or(name);
                out.push((rel, content));
            }
        }
    }
}

pub(crate) fn scan_project_media_lifecycle(
    db: &crate::db::Database,
    data_dir: &Path,
    project_id: &str,
    root: &Path,
    active_render: bool,
) -> AppResult<ProjectMediaLifecycleReport> {
    let mut media_items = Vec::new();
    collect_media_items(root, root, &mut media_items);
    let db_assets = db.list_project_media_assets(project_id).unwrap_or_default();
    let db_by_rel: std::collections::HashMap<String, crate::db::models::ProjectMediaAssetRecord> =
        db_assets
            .iter()
            .map(|r| (r.relative_path.clone(), r.clone()))
            .collect();

    let mut missing_assets = Vec::new();
    for rec in &db_assets {
        let abs = root.join(&rec.relative_path);
        if !abs.is_file() {
            missing_assets.push(rec.clone());
        }
    }

    let mut source_texts = Vec::new();
    collect_source_texts(root, root, &mut source_texts);
    let script_blob = db
        .get_script_doc(project_id)
        .ok()
        .flatten()
        .map(|s| {
            format!(
                "{}\n{}\n{}",
                s.script_text,
                serde_json::to_string(&s.scenes).unwrap_or_default(),
                serde_json::to_string(&s.storyboard).unwrap_or_default()
            )
        })
        .unwrap_or_default();
    let attachments = db
        .list_project_message_attachments(project_id)
        .unwrap_or_default();
    let render_outputs = db
        .list_project_render_outputs(project_id)
        .unwrap_or_default();
    let other_assets = db
        .list_other_projects_media_assets(project_id)
        .unwrap_or_default();
    let nle_paths = crate::commands::projects::scan_nle_asset_paths_readonly(data_dir);

    let mut other_canon_set: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    for oa in &other_assets {
        if let Ok(c) = fs::canonicalize(&oa.local_path) {
            other_canon_set.insert(c);
        }
    }
    for (_, sp) in &nle_paths {
        if let Ok(c) = fs::canonicalize(sp) {
            other_canon_set.insert(c);
        }
    }

    // Stream-hash media files (reuse DB hash when size matches)
    let mut hash_groups: std::collections::BTreeMap<String, Vec<(String, u64)>> =
        std::collections::BTreeMap::new();
    let mut items_map: std::collections::BTreeMap<String, ProjectMediaUsageInfo> =
        std::collections::BTreeMap::new();

    for item in &media_items {
        let is_media = item.category != "source";
        let content_hash = if is_media {
            if let Some(rec) = db_by_rel.get(&item.rel_path) {
                if rec.file_size == item.size_bytes && !rec.content_hash.is_empty() {
                    Some(rec.content_hash.clone())
                } else {
                    sha256_file_streaming(Path::new(&item.abs_path)).ok()
                }
            } else if item.size_bytes > 0 && item.size_bytes <= 250 * 1024 * 1024 {
                sha256_file_streaming(Path::new(&item.abs_path)).ok()
            } else {
                None
            }
        } else {
            None
        };
        if let Some(ref h) = content_hash {
            hash_groups
                .entry(h.clone())
                .or_default()
                .push((item.rel_path.clone(), item.size_bytes));
        }

        let mut ref_locations = Vec::new();
        let file_name = Path::new(&item.rel_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&item.name);
        let encoded_rel = percent_encoding::utf8_percent_encode(
            &item.rel_path,
            percent_encoding::CONTROLS,
        )
        .to_string()
        .replace(' ', "%20");

        if is_media {
            for (src_rel, text) in &source_texts {
                if text.contains(&item.rel_path)
                    || (!encoded_rel.is_empty() && text.contains(&encoded_rel))
                    || (file_name.len() >= 5 && text.contains(file_name))
                {
                    ref_locations.push(src_rel.clone());
                }
            }
            if !script_blob.is_empty()
                && (script_blob.contains(&item.rel_path)
                    || (file_name.len() >= 5 && script_blob.contains(file_name)))
            {
                ref_locations.push("script_studio".into());
            }
            if attachments.iter().any(|a| {
                a == &item.abs_path || a.ends_with(&item.rel_path) || a.contains(file_name)
            }) {
                ref_locations.push("chat_attachment".into());
            }
            for (status, out_opt) in &render_outputs {
                if status == "running" {
                    continue;
                }
                if let Some(out) = out_opt {
                    if out == &item.abs_path || out.ends_with(&item.rel_path) {
                        ref_locations.push("render_artifact".into());
                        break;
                    }
                }
            }
        }
        ref_locations.sort();
        ref_locations.dedup();

        let used_by_other_project = fs::canonicalize(&item.abs_path)
            .map(|c| other_canon_set.contains(&c))
            .unwrap_or(false);
        let ref_count = ref_locations.len();
        let is_unused =
            is_media && ref_count == 0 && !used_by_other_project && !active_render;

        items_map.insert(
            item.rel_path.clone(),
            ProjectMediaUsageInfo {
                rel_path: item.rel_path.clone(),
                content_hash,
                reference_count: ref_count,
                reference_locations: ref_locations,
                used_by_other_project,
                active_render,
                is_unused,
                duplicate_group: None,
            },
        );
    }

    let mut duplicate_groups = Vec::new();
    let mut reclaimable_duplicate_bytes = 0u64;
    for (hash, entries) in hash_groups {
        if entries.len() > 1 {
            let file_size = entries[0].1;
            let reclaimable = file_size.saturating_mul((entries.len() - 1) as u64);
            reclaimable_duplicate_bytes = reclaimable_duplicate_bytes.saturating_add(reclaimable);
            let rel_paths: Vec<String> = entries.into_iter().map(|(r, _)| r).collect();
            for r in &rel_paths {
                if let Some(info) = items_map.get_mut(r) {
                    info.duplicate_group = Some(hash.clone());
                }
            }
            duplicate_groups.push(MediaDuplicateGroup {
                content_hash: hash,
                rel_paths,
                file_size,
                reclaimable_bytes: reclaimable,
            });
        }
    }

    let mut unused_rel_paths = Vec::new();
    let mut reclaimable_unused_bytes = 0u64;
    for item in &media_items {
        if let Some(info) = items_map.get(&item.rel_path) {
            if info.is_unused {
                unused_rel_paths.push(item.rel_path.clone());
                reclaimable_unused_bytes = reclaimable_unused_bytes.saturating_add(item.size_bytes);
            }
        }
    }
    unused_rel_paths.sort();

    let project_is_managed = crate::commands::projects::classify_project_path(
        &data_dir.join("projects"),
        &root.to_string_lossy(),
    )
    .is_managed;
    let active_tts = db.has_active_production(project_id, crate::db::production::Kind::Speech);

    Ok(ProjectMediaLifecycleReport {
        items: items_map,
        unused_rel_paths,
        duplicate_groups,
        missing_assets,
        reclaimable_unused_bytes,
        reclaimable_duplicate_bytes,
        project_is_managed,
        active_tts,
    })
}

fn cleanup_preview_thumbnail(previews_dir: &Path, abs_path: &Path) {
    let Ok(entries) = fs::read_dir(previews_dir) else {
        return;
    };
    let stem_key = format!("{:x}", {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(abs_path.to_string_lossy().as_bytes());
        let dig = h.finalize();
        u64::from_le_bytes(dig[..8].try_into().unwrap_or([0; 8]))
    });
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.contains(&stem_key) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

pub(crate) fn delete_project_media_impl(
    db: &crate::db::Database,
    paths: &crate::paths::AppPaths,
    project_id: &str,
    rel_paths: &[String],
    mode: &str,
    force_referenced: bool,
    active_render: bool,
    allow_external_delete: bool,
) -> AppResult<MediaDeleteResult> {
    if active_render || db.has_active_render_job(project_id)? {
        return Err(AppError::Conflict(
            "Stop the active render before deleting media files".into(),
        ));
    }
    if db.has_active_production(project_id, crate::db::production::Kind::Speech) {
        return Err(AppError::Conflict(
            "Wait for the active TTS/voiceover job to finish before deleting media files".into(),
        ));
    }
    let proj = db
        .get_project(project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let class = crate::commands::projects::classify_project_path(&paths.projects_dir, &proj.root_path);
    let root = validate_existing_dir(Path::new(&proj.root_path))?;
    let report = scan_project_media_lifecycle(db, &paths.data_dir, project_id, &root, active_render)?;
    let trash_root = crate::trash_util::resolve_trash_root(&paths.data_dir);

    let mut deleted_rel_paths = Vec::new();
    let mut freed_bytes = 0u64;
    let mut undo_tokens = Vec::new();

    for raw_rel in rel_paths {
        let clean = crate::paths::validate_clean_subpath(raw_rel)?;
        let rel = clean.to_string_lossy().into_owned();
        let candidate = root.join(&clean);

        if mode == "remove_library" {
            let saved_record = db.delete_project_media_asset_by_rel(project_id, &rel)?;
            deleted_rel_paths.push(rel.clone());
            undo_tokens.push(MediaTrashUndoToken {
                relative_path: rel,
                trash_token: None,
                saved_record,
            });
            continue;
        }

        if mode != "move_to_trash" && mode != "permanent_delete" {
            return Err(AppError::Validation(format!(
                "Unsupported media delete mode: '{mode}'"
            )));
        }
        if !class.is_managed && !allow_external_delete {
            return Err(AppError::PermissionDenied(
                "Explicit authorization is required to delete files inside an external project.".into(),
            ));
        }

        let link_meta = fs::symlink_metadata(&candidate).map_err(|_| {
            AppError::NotFound(format!("Media file not found: {rel}"))
        })?;
        if link_meta.file_type().is_symlink() || !link_meta.is_file() {
            return Err(AppError::PermissionDenied(format!(
                "Refusing to delete non-regular or symlinked path: {rel}"
            )));
        }
        let canon = ensure_within_root(&root, &candidate)?;
        let (can_trash, can_perm, trash_reason, perm_reason) =
            crate::commands::projects::validate_physical_delete_safety(paths, &canon, false);
        if mode == "move_to_trash" && !can_trash {
            return Err(AppError::PermissionDenied(
                trash_reason.unwrap_or_else(|| "Move to Trash is not permitted for this file.".into()),
            ));
        }
        if mode == "permanent_delete" && !can_perm {
            return Err(AppError::PermissionDenied(
                perm_reason.unwrap_or_else(|| "Permanent deletion is not permitted for this file.".into()),
            ));
        }
        let usage = report.items.get(&rel);
        if usage.is_some_and(|u| u.used_by_other_project) {
            return Err(AppError::PermissionDenied(format!(
                "Cannot delete '{rel}': referenced by another project"
            )));
        }
        if let Some(u) = usage {
            if u.reference_count > 0 && !force_referenced {
                return Err(AppError::Conflict(format!(
                    "'{rel}' is still referenced ({} ref(s): {})",
                    u.reference_count,
                    u.reference_locations.join(", ")
                )));
            }
        }
        let file_size = link_meta.len();
        let trash_token = if mode == "move_to_trash" {
            Some(crate::trash_util::move_to_xdg_trash(&trash_root, &canon)?)
        } else {
            fs::remove_file(&canon)?;
            None
        };
        let saved_record = db.delete_project_media_asset_by_rel(project_id, &rel)?;
        cleanup_preview_thumbnail(&paths.previews_dir, &canon);
        freed_bytes = freed_bytes.saturating_add(file_size);
        deleted_rel_paths.push(rel.clone());
        undo_tokens.push(MediaTrashUndoToken {
            relative_path: rel,
            trash_token,
            saved_record,
        });
    }

    Ok(MediaDeleteResult {
        deleted_rel_paths,
        freed_bytes,
        undo_tokens,
    })
}

#[tauri::command]
pub async fn inspect_project_media_lifecycle(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<ProjectMediaLifecycleReport> {
    let proj = state
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let active_render = state.renders.has_active_project(&project_id).await
        || state.db.has_active_render_job(&project_id)?;
    let db = state.db.clone();
    let data_dir = state.paths.data_dir.clone();
    tokio::task::spawn_blocking(move || {
        let root = validate_existing_dir(Path::new(&proj.root_path))?;
        scan_project_media_lifecycle(&db, &data_dir, &project_id, &root, active_render)
    })
    .await
    .map_err(media_worker_error)?
}

#[tauri::command]
pub async fn delete_project_media(
    state: State<'_, AppState>,
    project_id: String,
    rel_paths: Vec<String>,
    mode: String,
    force_referenced: Option<bool>,
    allow_external_delete: Option<bool>,
) -> AppResult<MediaDeleteResult> {
    let _lease = state.agent_runs.claim_project(&project_id)?;
    let active_render = state.renders.has_active_project(&project_id).await;
    delete_project_media_impl(
        &state.db,
        &state.paths,
        &project_id,
        &rel_paths,
        &mode,
        force_referenced.unwrap_or(false),
        active_render,
        allow_external_delete.unwrap_or(false),
    )
}

#[tauri::command]
pub fn restore_project_media(
    state: State<'_, AppState>,
    project_id: String,
    tokens: Vec<MediaTrashUndoToken>,
) -> AppResult<usize> {
    let proj = state
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let root = validate_existing_dir(Path::new(&proj.root_path))?;
    let trash_root = crate::trash_util::resolve_trash_root(&state.paths.data_dir);
    let mut restored = 0usize;
    for item in tokens {
        if let Some(ref tt) = item.trash_token {
            crate::trash_util::restore_from_xdg_trash(&trash_root, tt, &root)?;
        }
        if let Some(rec) = item.saved_record {
            state.db.upsert_project_media_asset(&rec)?;
        }
        restored += 1;
    }
    Ok(restored)
}

#[tauri::command]
pub fn replace_project_media(
    state: State<'_, AppState>,
    project_id: String,
    rel_path: String,
    replacement_path: String,
) -> AppResult<ProjectMediaItem> {
    let _lease = state.agent_runs.claim_project(&project_id)?;
    let proj = state
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let root = validate_existing_dir(Path::new(&proj.root_path))?;
    let clean = crate::paths::validate_clean_subpath(&rel_path)?;
    let target = ensure_within_root(&root, &root.join(&clean))?;
    if fs::symlink_metadata(&root.join(&clean))?.file_type().is_symlink() || !target.is_file() {
        return Err(AppError::PermissionDenied("Cannot replace symlink or non-file".into()));
    }
    let src = PathBuf::from(replacement_path.trim());
    if !src.is_file() || fs::symlink_metadata(&src)?.file_type().is_symlink() {
        return Err(AppError::NotFound("Replacement file not found or invalid".into()));
    }
    let tmp = target.with_extension(format!("replace-{}.tmp", uuid::Uuid::new_v4()));
    fs::copy(&src, &tmp)?;
    fs::rename(&tmp, &target)?;
    let meta = fs::metadata(&target)?;
    let new_hash = sha256_file_streaming(&target)?;
    let probed = probe_media(&target).ok();
    let rel_str = clean.to_string_lossy().into_owned();
    if let Some(mut rec) = state.db.get_project_media_asset_by_rel(&project_id, &rel_str)? {
        rec.file_size = meta.len();
        rec.content_hash = new_hash;
        if let Some(ref p) = probed {
            rec.width = p.width;
            rec.height = p.height;
            if p.duration_secs > 0.0 {
                rec.duration_secs = Some(p.duration_secs);
            }
        }
        state.db.upsert_project_media_asset(&rec)?;
    }
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&rel_str)
        .to_string();
    Ok(ProjectMediaItem {
        id: rel_str.clone(),
        name: name.clone(),
        rel_path: rel_str.clone(),
        abs_path: target.to_string_lossy().into_owned(),
        category: classify_file(&rel_str, &name),
        size_bytes: meta.len(),
        modified_ms: meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis())
            .unwrap_or(0),
        license: None,
        license_url: None,
        author: None,
        attribution: None,
        source_url: None,
        license_verified: None,
        commercial_use: None,
        width: probed.as_ref().and_then(|p| p.width),
        height: probed.as_ref().and_then(|p| p.height),
    })
}

#[tauri::command]
pub fn relink_missing_project_media(
    state: State<'_, AppState>,
    project_id: String,
    asset_id: String,
    new_source_path: String,
) -> AppResult<crate::db::models::ProjectMediaAssetRecord> {
    let proj = state
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let mut rec = state
        .db
        .get_project_media_asset_by_id(&project_id, &asset_id)?
        .ok_or_else(|| AppError::NotFound("Media asset record not found".into()))?;
    let src = PathBuf::from(new_source_path.trim());
    if !src.is_file() || fs::symlink_metadata(&src)?.file_type().is_symlink() {
        return Err(AppError::NotFound("Relink source file not found or invalid".into()));
    }
    let root = validate_existing_dir(Path::new(&proj.root_path))?;
    let target_dir = root.join("assets/media");
    fs::create_dir_all(&target_dir)?;
    let fname = src
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| AppError::InvalidPath("Invalid relink filename".into()))?;
    let dst = target_dir.join(fname);
    if fs::canonicalize(&src).ok() != fs::canonicalize(&dst).ok() {
        fs::copy(&src, &dst)?;
    }
    let meta = fs::metadata(&dst)?;
    let rel = dst
        .strip_prefix(&root)
        .map(|r| r.to_string_lossy().into_owned())
        .unwrap_or_else(|_| format!("assets/media/{fname}"));
    rec.local_path = dst.to_string_lossy().into_owned();
    rec.relative_path = rel;
    rec.file_size = meta.len();
    rec.content_hash = sha256_file_streaming(&dst)?;
    if let Ok(p) = probe_media(&dst) {
        rec.width = p.width;
        rec.height = p.height;
        if p.duration_secs > 0.0 {
            rec.duration_secs = Some(p.duration_secs);
        }
    }
    state.db.upsert_project_media_asset(&rec)?;
    Ok(rec)
}

#[tauri::command]
pub fn remove_missing_project_media(
    state: State<'_, AppState>,
    project_id: String,
    asset_ids: Vec<String>,
) -> AppResult<usize> {
    let mut removed = 0usize;
    for id in asset_ids {
        if state
            .db
            .delete_project_media_asset_by_id(&project_id, &id)?
            .is_some()
        {
            removed += 1;
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;

    #[test]
    fn media_lifecycle_tracks_refs_duplicates_cross_project_and_trash_restore() {
        let base = std::env::temp_dir().join(format!("fb_media_lc_{}", uuid::Uuid::new_v4()));
        let paths = crate::paths::AppPaths::from_roots(base.join("data"), base.join("config")).unwrap();
        let db = crate::db::Database::open(&paths).unwrap();
        let p_dir = paths.projects_dir.join("p1");
        let p2_dir = paths.projects_dir.join("p2");
        fs::create_dir_all(p_dir.join("assets/media")).unwrap();
        fs::create_dir_all(p2_dir.join("assets/media")).unwrap();
        let now = chrono::Utc::now().to_rfc3339();
        for (id, name, dir) in [("p1", "P1", &p_dir), ("p2", "P2", &p2_dir)] {
            db.insert_project(&crate::db::models::Project {
                id: id.into(),
                name: name.into(),
                root_path: dir.to_string_lossy().into_owned(),
                engine_id: "hyperframes".into(),
                agent_profile_id: None,
                model_id: None,
                selected_skills: vec![],
                archived: false,
                template_id: None,
                created_at: now.clone(),
                updated_at: now.clone(),
                last_opened_at: now.clone(),
            }).unwrap();
        }

        let used_img = p_dir.join("assets/media/used.png");
        let unused_a = p_dir.join("assets/media/dup-a.png");
        let unused_b = p_dir.join("assets/media/dup-b.png");
        let shared_img = p_dir.join("assets/media/shared.png");
        fs::write(&used_img, b"USED_IMAGE_BYTES").unwrap();
        fs::write(&unused_a, b"SAME_DUP_CONTENT").unwrap();
        fs::write(&unused_b, b"SAME_DUP_CONTENT").unwrap();
        fs::write(&shared_img, b"SHARED_CROSS_PROJECT").unwrap();
        fs::write(p_dir.join("index.html"), r#"<img src="assets/media/used.png" />"#).unwrap();

        // Record shared reference from project 2 pointing at p1's shared.png
        db.upsert_project_media_asset(&crate::db::models::ProjectMediaAssetRecord {
            id: "cross-1".into(),
            project_id: "p2".into(),
            source_url: "local".into(),
            provider_id: "local".into(),
            original_filename: "shared.png".into(),
            local_path: shared_img.to_string_lossy().into_owned(),
            relative_path: "assets/media/shared.png".into(),
            mime_type: "image/png".into(),
            file_size: 20,
            width: None,
            height: None,
            duration_secs: None,
            content_hash: "sharedhash".into(),
            author: None,
            license: None,
            license_url: None,
            attribution: None,
            license_verified: false,
            commercial_use: "unknown".into(),
            downloaded_at: now.clone(),
        }).unwrap();
        // Record missing asset in p1
        db.upsert_project_media_asset(&crate::db::models::ProjectMediaAssetRecord {
            id: "miss-1".into(),
            project_id: "p1".into(),
            source_url: "https://example.org/gone.png".into(),
            provider_id: "openverse".into(),
            original_filename: "gone.png".into(),
            local_path: p_dir.join("assets/media/gone.png").to_string_lossy().into_owned(),
            relative_path: "assets/media/gone.png".into(),
            mime_type: "image/png".into(),
            file_size: 100,
            width: None,
            height: None,
            duration_secs: None,
            content_hash: "gonehash".into(),
            author: None,
            license: None,
            license_url: None,
            attribution: None,
            license_verified: false,
            commercial_use: "unknown".into(),
            downloaded_at: now,
        }).unwrap();

        let report = scan_project_media_lifecycle(&db, &paths.data_dir, "p1", &p_dir, false).unwrap();
        assert!(!report.items["assets/media/used.png"].is_unused);
        assert_eq!(report.items["assets/media/used.png"].reference_count, 1);
        assert!(report.items["assets/media/dup-a.png"].is_unused);
        assert!(report.items["assets/media/dup-b.png"].is_unused);
        assert_eq!(report.duplicate_groups.len(), 1);
        assert_eq!(report.duplicate_groups[0].reclaimable_bytes, 16);
        assert!(report.items["assets/media/shared.png"].used_by_other_project);
        assert!(!report.items["assets/media/shared.png"].is_unused);
        assert_eq!(report.missing_assets.len(), 1);

        // Referenced delete blocked without force
        assert!(matches!(
            delete_project_media_impl(&db, &paths, "p1", &["assets/media/used.png".into()], "move_to_trash", false, false, false),
            Err(AppError::Conflict(_))
        ));
        // Cross-project shared delete blocked even with force
        assert!(matches!(
            delete_project_media_impl(&db, &paths, "p1", &["assets/media/shared.png".into()], "move_to_trash", true, false, false),
            Err(AppError::PermissionDenied(_))
        ));
        // Active TTS blocks delete
        let _speech = db.try_production("p1", crate::db::production::Kind::Speech).unwrap();
        assert!(matches!(
            delete_project_media_impl(&db, &paths, "p1", &["assets/media/dup-b.png".into()], "move_to_trash", false, false, false),
            Err(AppError::Conflict(_))
        ));
        drop(_speech);
        // Trash unused duplicate + restore
        let res = delete_project_media_impl(&db, &paths, "p1", &["assets/media/dup-b.png".into()], "move_to_trash", false, false, false).unwrap();
        assert!(!unused_b.exists());
        assert_eq!(res.freed_bytes, 16);
        let trash_root = crate::trash_util::resolve_trash_root(&paths.data_dir);
        crate::trash_util::restore_from_xdg_trash(&trash_root, res.undo_tokens[0].trash_token.as_ref().unwrap(), &p_dir).unwrap();
        assert!(unused_b.is_file());

        let _ = fs::remove_dir_all(&base);
    }
}

#[tauri::command]
pub fn reveal_in_file_manager(
    state: State<'_, AppState>,
    project_id: String,
    rel_or_abs_path: String,
) -> AppResult<()> {
    let proj = state
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let root = validate_existing_dir(Path::new(&proj.root_path))?;
    let candidate = if Path::new(&rel_or_abs_path).is_absolute() {
        PathBuf::from(&rel_or_abs_path)
    } else {
        root.join(&rel_or_abs_path)
    };
    let canon = ensure_within_root(&root, &candidate)?;
    let target_dir = if canon.is_dir() {
        canon
    } else {
        canon.parent().unwrap_or(&root).to_path_buf()
    };

    let opener = resolve_executable("xdg-open")
        .ok_or_else(|| AppError::Unavailable("xdg-open not available".into()))?;
    std::process::Command::new(opener)
        .arg(target_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(())
}

#[tauri::command]
pub fn pick_local_paths(directory_only: bool) -> AppResult<Vec<String>> {
    if let Some(zenity) = resolve_executable("zenity") {
        let mut cmd = std::process::Command::new(zenity);
        cmd.arg("--file-selection");
        if directory_only {
            cmd.arg("--directory");
        } else {
            cmd.arg("--multiple").arg("--separator=\n");
        }
        let out = cmd.output()?;
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            return Ok(text
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .collect());
        }
        return Ok(vec![]);
    }

    if let Some(kdialog) = resolve_executable("kdialog") {
        let flag = if directory_only {
            "--getexistingdirectory"
        } else {
            "--getopenfilename"
        };
        let out = std::process::Command::new(kdialog).arg(flag).output()?;
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            return Ok(text
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .collect());
        }
        return Ok(vec![]);
    }

    Err(AppError::Unavailable(
        "No system file dialog (zenity/kdialog) installed; enter path directly.".into(),
    ))
}
