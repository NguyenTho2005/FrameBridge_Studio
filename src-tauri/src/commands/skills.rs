use crate::db::models::SkillSource;
use crate::error::{AppError, AppResult};
use crate::skills::{discover_skills_with_disabled, SkillInfo};
use crate::state::AppState;
use chrono::Utc;
use std::path::Path;
use tauri::State;

pub fn read_disabled_skills(db: &crate::db::Database) -> Vec<String> {
    db.get_preference("disabled_skills")
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_value::<Vec<String>>(v).ok())
        .unwrap_or_default()
}

#[tauri::command]
pub async fn list_skills(state: State<'_, AppState>) -> AppResult<Vec<SkillInfo>> {
    let sources = state.db.list_skill_sources()?;
    let disabled = read_disabled_skills(&state.db);
    tokio::task::spawn_blocking(move || discover_skills_with_disabled(&sources, &disabled))
        .await
        .map_err(|error| AppError::Internal(format!("Skill discovery worker failed: {error}")))
}

#[tauri::command]
pub fn list_disabled_skills(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    Ok(read_disabled_skills(&state.db))
}

#[tauri::command]
pub fn set_skill_enabled(
    state: State<'_, AppState>,
    skill_id: String,
    enabled: bool,
) -> AppResult<Vec<String>> {
    let id = skill_id.trim();
    if id.is_empty() {
        return Err(AppError::Validation("Skill ID cannot be empty".into()));
    }
    let mut disabled = read_disabled_skills(&state.db);
    if enabled {
        disabled.retain(|entry| entry != id && !entry.eq_ignore_ascii_case(id));
    } else if !disabled.iter().any(|entry| entry == id) {
        disabled.push(id.to_string());
    }
    state
        .db
        .set_preference("disabled_skills", &serde_json::json!(disabled))?;
    Ok(disabled)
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
