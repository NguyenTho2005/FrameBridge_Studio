use crate::db::models::{ScriptDoc, ScriptScene, StoryboardCard};
use crate::error::{AppError, AppResult};
use crate::paths::{slugify_name, validate_existing_dir};
use crate::state::AppState;
use chrono::Utc;
use serde::Deserialize;
use std::fs;
use std::path::Path;
use tauri::State;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveScriptDocInput {
    pub project_id: String,
    pub title: String,
    pub language: String,
    pub idea: String,
    pub script_text: String,
    pub scenes: Vec<ScriptScene>,
    pub storyboard: Vec<StoryboardCard>,
    pub notes: String,
}

#[tauri::command]
pub fn get_script_doc(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<Option<ScriptDoc>> {
    state.db.get_script_doc(&project_id)
}

#[tauri::command]
pub fn save_script_doc(
    state: State<'_, AppState>,
    input: SaveScriptDocInput,
) -> AppResult<ScriptDoc> {
    let existing = state.db.get_script_doc(&input.project_id)?;
    let doc = ScriptDoc {
        id: existing
            .map(|d| d.id)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
        project_id: input.project_id,
        title: input.title,
        language: input.language,
        idea: input.idea,
        script_text: input.script_text,
        scenes: input.scenes,
        storyboard: input.storyboard,
        notes: input.notes,
        updated_at: Utc::now().to_rfc3339(),
    };
    state.db.upsert_script_doc(&doc)?;
    Ok(doc)
}

#[tauri::command]
pub fn export_production_package(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<String> {
    let proj = state
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let doc = state
        .db
        .get_script_doc(&project_id)?
        .ok_or_else(|| AppError::NotFound("No script document saved for this project".into()))?;
    let root = validate_existing_dir(Path::new(&proj.root_path))?;
    let scripts_dir = root.join("scripts");
    fs::create_dir_all(&scripts_dir)?;

    let slug = slugify_name(if doc.title.trim().is_empty() {
        &proj.name
    } else {
        &doc.title
    });
    let md_path = scripts_dir.join(format!("{slug}_production_package.md"));
    let json_path = scripts_dir.join(format!("{slug}_production_package.json"));

    let mut md = format!(
        "# Production Package: {}\n\n- Language: `{}`\n- Engine: `{}`\n- Updated: `{}`\n\n## Idea\n{}\n\n## Script\n{}\n\n## Structured Scenes\n",
        doc.title, doc.language, proj.engine_id, doc.updated_at, doc.idea, doc.script_text
    );
    for s in &doc.scenes {
        md.push_str(&format!(
            "\n### Scene {}: {} ({:.1}s)\n- Visual Cue: {}\n- Camera/Motion: {}\n- Narration: {}\n",
            s.index, s.title, s.duration_secs, s.visual_cue, s.camera_motion, s.narration
        ));
    }
    if !doc.notes.trim().is_empty() {
        md.push_str(&format!("\n## Production Notes\n{}\n", doc.notes));
    }

    fs::write(&md_path, md)?;
    fs::write(&json_path, serde_json::to_string_pretty(&doc)?)?;
    Ok(md_path.to_string_lossy().into_owned())
}
