use crate::db::models::{Project, ProjectSnapshot};
use crate::error::{AppError, AppResult};
use crate::paths::{slugify_name, validate_existing_dir};
use crate::snapshots::{copy_project_tree, create_project_snapshot, restore_project_snapshot};
use crate::state::AppState;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use tauri::State;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTemplateInfo {
    pub id: String,
    pub name: String,
    pub engine_id: String,
    pub aspect: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReviewReport {
    pub path: String,
    pub detected_engine: String,
    pub file_count: usize,
    pub has_index_html: bool,
    pub has_raea_files: bool,
    pub has_legacy_framebridge_meta: bool,
    pub media_files: Vec<String>,
    pub notes: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateProjectInput {
    pub name: String,
    pub engine_id: String,
    pub template_id: Option<String>,
    pub custom_parent_dir: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProjectInput {
    pub id: String,
    pub name: Option<String>,
    pub engine_id: Option<String>,
    pub agent_profile_id: Option<Option<String>>,
    pub model_id: Option<Option<String>>,
    pub selected_skills: Option<Vec<String>>,
    pub archived: Option<bool>,
}

#[tauri::command]
pub fn list_templates() -> Vec<ProjectTemplateInfo> {
    vec![
        ProjectTemplateInfo {
            id: "blank-hyperframes".into(),
            name: "HyperFrames 16:9 Blank".into(),
            engine_id: "hyperframes".into(),
            aspect: "1920x1080".into(),
            description: "Landscape 16:9 HTML/CSS/GSAP composition starter.".into(),
        },
        ProjectTemplateInfo {
            id: "vertical-short-hyperframes".into(),
            name: "HyperFrames 9:16 Short".into(),
            engine_id: "hyperframes".into(),
            aspect: "1080x1920".into(),
            description: "Vertical 9:16 short-form video composition starter.".into(),
        },
        ProjectTemplateInfo {
            id: "square-hyperframes".into(),
            name: "HyperFrames 1:1 Square".into(),
            engine_id: "hyperframes".into(),
            aspect: "1080x1080".into(),
            description: "Square 1:1 social card composition starter.".into(),
        },
        ProjectTemplateInfo {
            id: "blank-raea".into(),
            name: "RAEA 16:9 Composition".into(),
            engine_id: "raea".into(),
            aspect: "1920x1080".into(),
            description: "React/TypeScript RAEA starter with brief.ts and compositions/main.tsx.".into(),
        },
        ProjectTemplateInfo {
            id: "vertical-short-raea".into(),
            name: "RAEA 9:16 Short".into(),
            engine_id: "raea".into(),
            aspect: "1080x1920".into(),
            description: "Vertical 9:16 RAEA composition starter.".into(),
        },
        ProjectTemplateInfo {
            id: "mech-pixel-short".into(),
            name: "Mech Pixel 9:16 Workflow".into(),
            engine_id: "hyperframes".into(),
            aspect: "1080x1920".into(),
            description: "Pre-configured 9:16 project ready for Mech Pixel skill workflows.".into(),
        },
    ]
}

#[tauri::command]
pub fn list_projects(
    state: State<'_, AppState>,
    include_archived: bool,
    query: Option<String>,
) -> AppResult<Vec<Project>> {
    state
        .db
        .list_projects(include_archived, query.as_deref())
}

#[tauri::command]
pub fn create_project(
    state: State<'_, AppState>,
    input: CreateProjectInput,
) -> AppResult<Project> {
    let trimmed_name = input.name.trim();
    if trimmed_name.is_empty() {
        return Err(AppError::Validation("Project name cannot be empty".into()));
    }

    let parent = match input.custom_parent_dir.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(dir) => validate_existing_dir(std::path::Path::new(dir))?,
        None => state.paths.projects_dir.clone(),
    };

    let base_slug = slugify_name(trimmed_name);
    let mut target_dir = parent.join(&base_slug);
    if target_dir.exists() {
        let short_id = &uuid::Uuid::new_v4().to_string()[..6];
        target_dir = parent.join(format!("{base_slug}-{short_id}"));
    }
    fs::create_dir_all(&target_dir)?;
    let canon_root = validate_existing_dir(&target_dir)?;

    let template_id = input
        .template_id
        .unwrap_or_else(|| format!("blank-{}", input.engine_id));

    let adapter = state
        .engines
        .get(&input.engine_id)
        .ok_or_else(|| AppError::Validation(format!("Unknown engine '{}'", input.engine_id)))?;
    adapter.init_project(&canon_root, &template_id)?;

    let now = Utc::now().to_rfc3339();
    let default_skills = if template_id == "mech-pixel-short" {
        vec!["mech-pixel".into()]
    } else {
        vec![]
    };

    let project = Project {
        id: uuid::Uuid::new_v4().to_string(),
        name: trimmed_name.to_string(),
        root_path: canon_root.to_string_lossy().into_owned(),
        engine_id: input.engine_id,
        agent_profile_id: None,
        model_id: None,
        selected_skills: default_skills,
        archived: false,
        template_id: Some(template_id),
        created_at: now.clone(),
        updated_at: now.clone(),
        last_opened_at: now,
    };

    state.db.insert_project(&project)?;
    let _ = create_project_snapshot(
        &state.db,
        &state.paths.snapshots_dir,
        &project.id,
        &canon_root,
        "initial-creation",
    );

    Ok(project)
}

#[tauri::command]
pub fn inspect_import_directory(dir_path: String) -> AppResult<ImportReviewReport> {
    let canon = validate_existing_dir(std::path::Path::new(&dir_path))?;
    let has_index_html = canon.join("index.html").is_file() || canon.join("composition.html").is_file();
    let has_raea_files = canon.join("brief.ts").is_file() || canon.join("compositions").is_dir();
    let has_legacy_framebridge_meta =
        canon.join(".framebridge").exists() || canon.join("framebridge.json").is_file();

    let detected_engine = if has_raea_files && !has_index_html {
        "raea".to_string()
    } else {
        "hyperframes".to_string()
    };

    let mut file_count = 0usize;
    let mut media_files = Vec::new();
    for entry in fs::read_dir(&canon)?.flatten() {
        let p = entry.path();
        file_count += 1;
        if p.is_file() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_media_ext(&name) {
                media_files.push(name);
            }
        } else if p.is_dir() && matches!(p.file_name().and_then(|n| n.to_str()), Some("out" | "assets")) {
            if let Ok(sub) = fs::read_dir(&p) {
                for se in sub.flatten() {
                    file_count += 1;
                    let name = se.file_name().to_string_lossy().into_owned();
                    if is_media_ext(&name) {
                        media_files.push(format!("{}/{}", p.file_name().unwrap().to_string_lossy(), name));
                    }
                }
            }
        }
    }

    let notes = if has_legacy_framebridge_meta {
        "Legacy FrameBridge project metadata detected. Importing as a copy preserves the original directory untouched; opening in-place leaves existing source files unmodified.".into()
    } else {
        "Original files will not be overwritten during import review.".into()
    };

    Ok(ImportReviewReport {
        path: canon.to_string_lossy().into_owned(),
        detected_engine,
        file_count,
        has_index_html,
        has_raea_files,
        has_legacy_framebridge_meta,
        media_files,
        notes,
    })
}

#[tauri::command]
pub fn import_project(
    state: State<'_, AppState>,
    source_dir: String,
    name: Option<String>,
    engine_id: Option<String>,
    copy_into_workspace: bool,
) -> AppResult<Project> {
    let canon_src = validate_existing_dir(std::path::Path::new(&source_dir))?;
    let report = inspect_import_directory(canon_src.to_string_lossy().into_owned())?;

    let proj_name = name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            canon_src
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Imported Project")
                .to_string()
        });

    let chosen_engine = engine_id.unwrap_or(report.detected_engine);

    let target_dir = if copy_into_workspace {
        let slug = slugify_name(&proj_name);
        let mut dst = state.paths.projects_dir.join(&slug);
        if dst.exists() {
            let short = &uuid::Uuid::new_v4().to_string()[..6];
            dst = state.paths.projects_dir.join(format!("{slug}-{short}"));
        }
        copy_project_tree(&canon_src, &dst)?;
        validate_existing_dir(&dst)?
    } else {
        if let Some(existing) = state
            .db
            .get_project_by_root(&canon_src.to_string_lossy())?
        {
            let mut updated = existing;
            updated.last_opened_at = Utc::now().to_rfc3339();
            state.db.update_project(&updated)?;
            return Ok(updated);
        }
        canon_src
    };

    let now = Utc::now().to_rfc3339();
    let project = Project {
        id: uuid::Uuid::new_v4().to_string(),
        name: proj_name,
        root_path: target_dir.to_string_lossy().into_owned(),
        engine_id: chosen_engine,
        agent_profile_id: None,
        model_id: None,
        selected_skills: vec![],
        archived: false,
        template_id: Some("imported".into()),
        created_at: now.clone(),
        updated_at: now.clone(),
        last_opened_at: now,
    };

    state.db.insert_project(&project)?;
    let _ = create_project_snapshot(
        &state.db,
        &state.paths.snapshots_dir,
        &project.id,
        &target_dir,
        "import",
    );
    Ok(project)
}

#[tauri::command]
pub fn open_project(state: State<'_, AppState>, project_id: String) -> AppResult<Project> {
    let mut proj = state
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let _ = validate_existing_dir(std::path::Path::new(&proj.root_path))?;
    proj.last_opened_at = Utc::now().to_rfc3339();
    state.db.update_project(&proj)?;
    Ok(proj)
}

#[tauri::command]
pub fn update_project(state: State<'_, AppState>, input: UpdateProjectInput) -> AppResult<Project> {
    let mut proj = state
        .db
        .get_project(&input.id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{}' not found", input.id)))?;

    if let Some(name) = input.name {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(AppError::Validation("Project name cannot be empty".into()));
        }
        proj.name = trimmed.to_string();
    }
    if let Some(engine_id) = input.engine_id {
        proj.engine_id = engine_id;
    }
    if let Some(agent_id) = input.agent_profile_id {
        proj.agent_profile_id = agent_id;
    }
    if let Some(model_id) = input.model_id {
        proj.model_id = model_id;
    }
    if let Some(skills) = input.selected_skills {
        proj.selected_skills = skills;
    }
    if let Some(archived) = input.archived {
        proj.archived = archived;
    }
    proj.updated_at = Utc::now().to_rfc3339();
    state.db.update_project(&proj)?;
    Ok(proj)
}

#[tauri::command]
pub fn duplicate_project(
    state: State<'_, AppState>,
    project_id: String,
    new_name: Option<String>,
) -> AppResult<Project> {
    let src_proj = state
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let src_dir = validate_existing_dir(std::path::Path::new(&src_proj.root_path))?;

    let target_name = new_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("{} (Copy)", src_proj.name));

    let slug = slugify_name(&target_name);
    let mut dst_dir = state.paths.projects_dir.join(&slug);
    if dst_dir.exists() {
        let short = &uuid::Uuid::new_v4().to_string()[..6];
        dst_dir = state.paths.projects_dir.join(format!("{slug}-{short}"));
    }
    copy_project_tree(&src_dir, &dst_dir)?;
    let canon_dst = validate_existing_dir(&dst_dir)?;

    let now = Utc::now().to_rfc3339();
    let cloned = Project {
        id: uuid::Uuid::new_v4().to_string(),
        name: target_name,
        root_path: canon_dst.to_string_lossy().into_owned(),
        engine_id: src_proj.engine_id,
        agent_profile_id: src_proj.agent_profile_id,
        model_id: src_proj.model_id,
        selected_skills: src_proj.selected_skills,
        archived: false,
        template_id: src_proj.template_id,
        created_at: now.clone(),
        updated_at: now.clone(),
        last_opened_at: now,
    };
    state.db.insert_project(&cloned)?;
    Ok(cloned)
}

#[tauri::command]
pub fn create_snapshot(
    state: State<'_, AppState>,
    project_id: String,
    reason: Option<String>,
) -> AppResult<ProjectSnapshot> {
    let proj = state
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let root = validate_existing_dir(std::path::Path::new(&proj.root_path))?;
    create_project_snapshot(
        &state.db,
        &state.paths.snapshots_dir,
        &proj.id,
        &root,
        reason.as_deref().unwrap_or("manual"),
    )
}

#[tauri::command]
pub fn list_snapshots(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<Vec<ProjectSnapshot>> {
    state.db.list_snapshots(&project_id)
}

#[tauri::command]
pub fn restore_snapshot(
    state: State<'_, AppState>,
    project_id: String,
    snapshot_id: String,
) -> AppResult<usize> {
    let proj = state
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let root = validate_existing_dir(std::path::Path::new(&proj.root_path))?;

    // Preserve current state first before restoring
    let _ = create_project_snapshot(
        &state.db,
        &state.paths.snapshots_dir,
        &proj.id,
        &root,
        "pre-restore-safety",
    );

    let snaps = state.db.list_snapshots(&project_id)?;
    let target = snaps
        .into_iter()
        .find(|s| s.id == snapshot_id)
        .ok_or_else(|| AppError::NotFound(format!("Snapshot '{snapshot_id}' not found")))?;

    restore_project_snapshot(std::path::Path::new(&target.snapshot_dir), &root)
}

fn is_media_ext(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".mp4")
        || lower.ends_with(".webm")
        || lower.ends_with(".mov")
        || lower.ends_with(".wav")
        || lower.ends_with(".mp3")
        || lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".webp")
}
