use crate::db::models::RenderJobRecord;
use crate::engines::{CompositionInfo, EngineStatus, ValidationReport};
use crate::error::{AppError, AppResult};
use crate::paths::{resolve_executable, validate_existing_dir};
use crate::state::AppState;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub async fn list_engines(state: State<'_, AppState>) -> AppResult<Vec<EngineStatus>> {
    let engines = state.engines.clone();
    tokio::task::spawn_blocking(move || engines.list_statuses())
        .await
        .map_err(|error| AppError::Internal(format!("Engine discovery worker failed: {error}")))
}

#[tauri::command]
pub fn inspect_composition(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<CompositionInfo> {
    let proj = state
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let root = validate_existing_dir(Path::new(&proj.root_path))?;
    let adapter = state
        .engines
        .get(&proj.engine_id)
        .ok_or_else(|| AppError::Validation(format!("Unknown engine '{}'", proj.engine_id)))?;
    adapter.inspect_composition(&root)
}

#[tauri::command]
pub async fn validate_project(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<ValidationReport> {
    let proj = state
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let root = validate_existing_dir(Path::new(&proj.root_path))?;
    let adapter = state
        .engines
        .get(&proj.engine_id)
        .ok_or_else(|| AppError::Validation(format!("Unknown engine '{}'", proj.engine_id)))?;
    tokio::task::spawn_blocking(move || adapter.validate_project(&root))
        .await
        .map_err(|err| AppError::Internal(format!("Validation worker failed: {err}")))?
}

#[tauri::command]
pub async fn start_render(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    quality: String,
) -> AppResult<RenderJobRecord> {
    let proj = state
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let root = validate_existing_dir(Path::new(&proj.root_path))?;
    let adapter = state
        .engines
        .get(&proj.engine_id)
        .ok_or_else(|| AppError::Validation(format!("Unknown engine '{}'", proj.engine_id)))?;

    let db = Arc::clone(&state.db);
    let app_handle = app.clone();
    state
        .renders
        .start_render(adapter, db, proj.id, root, quality, move |ev| {
            let _ = app_handle.emit("render:event", &ev);
        })
        .await
}

#[tauri::command]
pub async fn cancel_render(state: State<'_, AppState>, job_id: String) -> AppResult<bool> {
    Ok(state.renders.cancel(&job_id).await)
}

#[tauri::command]
pub fn list_render_jobs(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<Vec<RenderJobRecord>> {
    state.db.list_render_jobs(&project_id)
}

#[tauri::command]
pub fn open_rendered_file(state: State<'_, AppState>, file_path: String) -> AppResult<()> {
    let p = PathBuf::from(&file_path);
    if !state.db.is_registered_project_path(&p)? {
        return Err(AppError::PermissionDenied(
            "File is outside registered projects".into(),
        ));
    }
    let opener = resolve_executable("xdg-open")
        .ok_or_else(|| AppError::Unavailable("xdg-open not available".into()))?;
    std::process::Command::new(opener)
        .arg(&p)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(())
}

#[tauri::command]
pub fn open_external_studio(engine_id: String, project_path: Option<String>) -> AppResult<()> {
    match engine_id.as_str() {
        "hyperframes" => {
            let bin = Path::new("/usr/bin/hyperframes");
            if !bin.exists() {
                return Err(AppError::Unavailable(
                    "HyperFrames Studio desktop binary not found at /usr/bin/hyperframes".into(),
                ));
            }
            let mut cmd = std::process::Command::new(bin);
            if let Some(p) = project_path {
                cmd.arg(p);
            }
            cmd.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            Ok(())
        }
        "raea" => {
            let bin = resolve_executable("raea")
                .ok_or_else(|| AppError::Unavailable("RAEA CLI not found".into()))?;
            let mut cmd = std::process::Command::new(bin);
            cmd.args(["show", "--open"]);
            if let Some(p) = project_path {
                cmd.current_dir(p);
            }
            cmd.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            Ok(())
        }
        other => Err(AppError::Validation(format!(
            "No external studio launcher configured for engine '{other}'"
        ))),
    }
}
