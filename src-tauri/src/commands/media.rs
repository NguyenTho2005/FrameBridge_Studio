use crate::engines::media_probe::{
    ensure_video_thumbnail, extract_waveform_peaks, probe_media, MediaMetadata, WaveformData,
};
use crate::error::{AppError, AppResult};
use crate::paths::{ensure_within_root, resolve_executable, validate_existing_dir};
use crate::state::AppState;
use serde::Serialize;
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
    tokio::task::spawn_blocking(move || {
        let root = validate_existing_dir(Path::new(&proj.root_path))?;
        let mut items = Vec::new();
        collect_media_items(&root, &root, &mut items);
        items.sort_by(|a, b| b.modified_ms.cmp(&a.modified_ms));
        Ok(items)
    })
    .await
    .map_err(media_worker_error)?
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
