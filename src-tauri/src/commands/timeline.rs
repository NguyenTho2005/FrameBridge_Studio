use crate::error::{AppError, AppResult};
use crate::paths::validate_existing_dir;
use crate::state::AppState;
use crate::timeline::{build_project_timeline, update_clip_timing_in_source, TimelineData};
use serde::Deserialize;
use std::path::Path;
use tauri::State;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateTimelineClipInput {
    pub project_id: String,
    pub source_file: String,
    pub source_line: usize,
    pub new_start_secs: f64,
    pub new_duration_secs: f64,
    pub fps: f64,
}

#[tauri::command]
pub async fn get_project_timeline(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<TimelineData> {
    let proj = state
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    tokio::task::spawn_blocking(move || {
        let root = validate_existing_dir(Path::new(&proj.root_path))?;
        build_project_timeline(&root, &proj.engine_id)
    })
    .await
    .map_err(|error| AppError::Internal(format!("Timeline worker failed: {error}")))?
}

#[tauri::command]
pub fn update_timeline_clip(
    state: State<'_, AppState>,
    input: UpdateTimelineClipInput,
) -> AppResult<TimelineData> {
    let proj = state
        .db
        .get_project(&input.project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{}' not found", input.project_id)))?;
    let root = validate_existing_dir(Path::new(&proj.root_path))?;
    update_clip_timing_in_source(
        &state.db,
        &state.paths.snapshots_dir,
        &proj.id,
        &root,
        Path::new(&input.source_file),
        input.source_line,
        input.new_start_secs,
        input.new_duration_secs,
        input.fps,
    )?;
    build_project_timeline(&root, &proj.engine_id)
}
