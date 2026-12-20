use crate::db::models::SkillSource;
use crate::error::{AppError, AppResult};
use crate::skills::{discover_skills, SkillInfo};
use crate::state::AppState;
use chrono::Utc;
use std::path::Path;
use tauri::State;

#[tauri::command]
pub async fn list_skills(state: State<'_, AppState>) -> AppResult<Vec<SkillInfo>> {
    let sources = state.db.list_skill_sources()?;
    tokio::task::spawn_blocking(move || discover_skills(&sources))
        .await
        .map_err(|error| AppError::Internal(format!("Skill discovery worker failed: {error}")))
}

#[tauri::command]
pub fn list_skill_sources(state: State<'_, AppState>) -> AppResult<Vec<SkillSource>> {
    state.db.list_skill_sources()
}

#[tauri::command]
pub fn add_skill_source(state: State<'_, AppState>, path: String) -> AppResult<SkillSource> {
    let p = Path::new(path.trim());
    if !p.exists() {
        return Err(AppError::NotFound(format!(
            "Skill directory or SKILL.md not found: {}",
            p.display()
        )));
    }
    let canon = std::fs::canonicalize(p)?;
    let kind = if canon.is_file() {
        "file".to_string()
    } else {
        "directory".to_string()
    };
    let src = SkillSource {
        id: uuid::Uuid::new_v4().to_string(),
        path: canon.to_string_lossy().into_owned(),
        kind,
        enabled: true,
        created_at: Utc::now().to_rfc3339(),
    };
    state.db.add_skill_source(&src)?;
    Ok(src)
}

#[tauri::command]
pub fn remove_skill_source(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.db.remove_skill_source(&id)
}
