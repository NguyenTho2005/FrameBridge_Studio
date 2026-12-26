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
            id: "blank-remotion".into(),
            name: "Remotion 16:9 Blank".into(),
            engine_id: "remotion".into(),
            aspect: "1920x1080".into(),
            description: "React / TSX · src/composition.json".into(),
        },
        ProjectTemplateInfo {
            id: "vertical-short-remotion".into(),
            name: "Remotion 9:16 Short".into(),
            engine_id: "remotion".into(),
            aspect: "1080x1920".into(),
            description: "React / TSX · src/composition.json".into(),
        },
        ProjectTemplateInfo {
            id: "square-remotion".into(),
            name: "Remotion 1:1 Square".into(),
            engine_id: "remotion".into(),
            aspect: "1080x1080".into(),
            description: "React / TSX · src/composition.json".into(),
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
pub fn list_removed_projects(state: State<'_, AppState>) -> AppResult<Vec<Project>> {
    state.db.list_library_projects(true, None, true)
}

#[tauri::command]
pub fn set_project_library_removed(
    state: State<'_, AppState>,
    project_id: String,
    removed: bool,
) -> AppResult<()> {
    let _lease = state.agent_runs.claim_project(&project_id)?;
    if state.db.get_project(&project_id)?.is_none() {
        return Err(AppError::NotFound("Project not found".into()));
    }
    state.db.set_project_library_removed(&project_id, removed)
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

    let detected_engine = if canon.join("src/composition.json").is_file() && canon.join("src/index.tsx").is_file() {
        "remotion".to_string()
    } else if has_raea_files && !has_index_html {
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
            state.db.set_project_library_removed(&updated.id, false)?;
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
    // Opening is a read. Never block the UI or overwrite newer settings for recency.
    let path = state.db.db_path.clone();
    let opened = proj.last_opened_at.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let touch = || -> rusqlite::Result<()> {
            let conn = rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
            conn.busy_timeout(std::time::Duration::from_secs(8))?;
            conn.execute("UPDATE projects SET last_opened_at=?2 WHERE id=?1 AND last_opened_at < ?2", rusqlite::params![project_id, opened])?;
            Ok(())
        };
        if let Err(err) = touch() { tracing::warn!("Project recency update skipped: {err}"); }
    });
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
        if engine_id != proj.engine_id {
            if state.agent_runs.is_project_active(&proj.id)
                || state.db.has_active_render_job(&proj.id).unwrap_or(false)
            {
                return Err(AppError::Conflict(
                    "Stop the active agent run or render before switching engines".into(),
                ));
            }
            proj.engine_id = engine_id;
        }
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

// ---------- Safe Project Deletion & Lifecycle Inspection ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDeletionInspection {
    pub project_id: String,
    pub name: String,
    pub root_path: String,
    pub is_managed: bool,
    pub ownership: String,
    pub directory_status: String,
    pub file_count: usize,
    pub total_bytes: u64,
    pub actual_disk_bytes: u64,
    pub snapshot_bytes: u64,
    pub reclaimable_bytes: u64,
    pub active_agent: bool,
    pub active_render: bool,
    pub active_tts: bool,
    pub shared_references: Vec<String>,
    pub requires_external_confirmation: bool,
    pub can_cleanup_missing_metadata: bool,
    pub can_move_to_trash: bool,
    pub can_permanent_delete: bool,
    pub trash_disabled_reason: Option<String>,
    pub permanent_delete_disabled_reason: Option<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDeleteResult {
    pub project_id: String,
    pub mode: String,
    pub freed_bytes: u64,
    pub files_deleted: bool,
    pub trash_token: Option<crate::trash_util::TrashUndoToken>,
    pub saved_project: Option<Project>,
}

#[derive(Debug, Clone)]
pub(crate) struct ProjectPathClassification {
    pub is_managed: bool,
    pub directory_status: &'static str, // "present" | "missing" | "symlink" | "not_directory" | "inaccessible"
    pub canonical_dir: Option<std::path::PathBuf>,
}

fn normalize_lexical(path: &std::path::Path) -> std::path::PathBuf {
    use std::path::Component;
    let mut out = std::path::PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Resolve a path by canonicalizing its longest existing ancestor and lexically
/// folding the remaining suffix so missing or symlinked managed project paths
/// are classified accurately without following a symlink target itself.
pub(crate) fn normalize_path_via_existing_ancestor(path: &std::path::Path) -> Option<std::path::PathBuf> {
    if path.as_os_str().is_empty() {
        return None;
    }
    let mut tail = Vec::new();
    let mut cur = path;
    loop {
        if let Ok(canon) = fs::canonicalize(cur) {
            let mut result = canon;
            for seg in tail.into_iter().rev() {
                match seg {
                    std::path::Component::Normal(s) => result.push(s),
                    std::path::Component::ParentDir => {
                        if !result.pop() {
                            return None;
                        }
                    }
                    std::path::Component::CurDir => {}
                    _ => return None,
                }
            }
            return Some(result);
        }
        let mut comps = cur.components();
        let Some(last) = comps.next_back() else {
            return None;
        };
        tail.push(last);
        let parent = comps.as_path();
        if parent.as_os_str().is_empty() || parent == cur {
            return Some(normalize_lexical(path));
        }
        cur = parent;
    }
}

pub(crate) fn classify_project_path(
    projects_dir: &std::path::Path,
    root_path: &str,
) -> ProjectPathClassification {
    let target = std::path::Path::new(root_path);
    let canon_projects = fs::canonicalize(projects_dir)
        .ok()
        .or_else(|| normalize_path_via_existing_ancestor(projects_dir))
        .unwrap_or_else(|| normalize_lexical(projects_dir));

    let within_managed = |p: &std::path::Path| p != canon_projects && p.starts_with(&canon_projects);

    match fs::symlink_metadata(target) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let norm = normalize_path_via_existing_ancestor(target);
            let is_managed = norm.as_deref().is_some_and(within_managed);
            ProjectPathClassification {
                is_managed,
                directory_status: "missing",
                canonical_dir: None,
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {
            let norm = normalize_path_via_existing_ancestor(target);
            let is_managed = norm.as_deref().is_some_and(within_managed);
            ProjectPathClassification {
                is_managed,
                directory_status: "inaccessible",
                canonical_dir: None,
            }
        }
        Err(_) => {
            let norm = normalize_path_via_existing_ancestor(target);
            let is_managed = norm.as_deref().is_some_and(within_managed);
            ProjectPathClassification {
                is_managed,
                directory_status: "inaccessible",
                canonical_dir: None,
            }
        }
        Ok(meta) if meta.file_type().is_symlink() => {
            let parent_norm = target
                .parent()
                .and_then(normalize_path_via_existing_ancestor)
                .zip(target.file_name())
                .map(|(p, n)| p.join(n));
            let is_managed = parent_norm.as_deref().is_some_and(within_managed);
            ProjectPathClassification {
                is_managed,
                directory_status: "symlink",
                canonical_dir: None,
            }
        }
        Ok(meta) if !meta.is_dir() => {
            let parent_norm = target
                .parent()
                .and_then(normalize_path_via_existing_ancestor)
                .zip(target.file_name())
                .map(|(p, n)| p.join(n));
            let is_managed = parent_norm.as_deref().is_some_and(within_managed);
            ProjectPathClassification {
                is_managed,
                directory_status: "not_directory",
                canonical_dir: None,
            }
        }
        Ok(_) => match fs::canonicalize(target) {
            Ok(canon) => ProjectPathClassification {
                is_managed: within_managed(&canon),
                directory_status: "present",
                canonical_dir: Some(canon),
            },
            Err(_) => {
                let norm = normalize_path_via_existing_ancestor(target);
                ProjectPathClassification {
                    is_managed: norm.as_deref().is_some_and(within_managed),
                    directory_status: "inaccessible",
                    canonical_dir: None,
                }
            }
        },
    }
}

fn compute_dir_stats(root: &std::path::Path, max_entries: usize) -> (usize, u64, u64, bool) {
    use std::os::unix::fs::MetadataExt;
    let mut file_count = 0usize;
    let mut apparent_bytes = 0u64;
    let mut allocated_bytes = 0u64;
    let mut truncated = false;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if file_count + stack.len() >= max_entries {
                truncated = true;
                return (file_count, apparent_bytes, allocated_bytes, truncated);
            }
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let p = entry.path();
            if ft.is_dir() {
                stack.push(p);
            } else if ft.is_file() {
                file_count += 1;
                if let Ok(meta) = entry.metadata() {
                    apparent_bytes = apparent_bytes.saturating_add(meta.len());
                    allocated_bytes = allocated_bytes.saturating_add(meta.blocks().saturating_mul(512));
                }
            }
        }
    }
    (file_count, apparent_bytes, allocated_bytes, truncated)
}

fn access_ok(path: &std::path::Path, mode: libc::c_int) -> bool {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let Ok(cpath) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    unsafe { libc::access(cpath.as_ptr(), mode) == 0 }
}

pub(crate) fn is_protected_delete_path(paths: &crate::paths::AppPaths, canon_target: &std::path::Path) -> Option<String> {
    if let Some(msg) = is_protected_system_or_home_path(canon_target) {
        return Some(msg);
    }
    for app_dir in [
        &paths.data_dir,
        &paths.config_dir,
        &paths.cache_dir,
        &paths.projects_dir,
        &paths.audio_data_dir,
        &paths.snapshots_dir,
        &paths.previews_dir,
    ] {
        if let Ok(canon_app) = fs::canonicalize(app_dir) {
            if canon_target == canon_app || canon_app.starts_with(canon_target) {
                return Some("Directory contains protected FrameBridge application data and cannot be deleted.".into());
            }
        }
    }
    None
}

pub(crate) fn is_protected_system_or_home_path(canon_target: &std::path::Path) -> Option<String> {
    if canon_target == std::path::Path::new("/") {
        return Some("Cannot delete the filesystem root directory.".into());
    }
    const SYSTEM_EXACT: &[&str] = &[
        "/bin", "/boot", "/dev", "/etc", "/home", "/lib", "/lib32", "/lib64", "/media", "/mnt",
        "/opt", "/proc", "/root", "/run", "/sbin", "/snap", "/srv", "/sys", "/tmp", "/usr", "/var",
    ];
    for sys in SYSTEM_EXACT {
        if canon_target == std::path::Path::new(sys) {
            return Some(format!("Protected system directory '{sys}' cannot be deleted."));
        }
    }
    const SYSTEM_PREFIXES: &[&str] = &[
        "/bin", "/boot", "/dev", "/etc", "/lib", "/lib32", "/lib64", "/proc", "/root", "/run",
        "/sbin", "/sys", "/usr", "/var",
    ];
    for prefix in SYSTEM_PREFIXES {
        if canon_target.starts_with(prefix) {
            return Some(format!("Paths inside protected system directory '{prefix}' cannot be deleted."));
        }
    }
    if let Some(home) = dirs::home_dir().and_then(|h| fs::canonicalize(h).ok()) {
        if canon_target == home {
            return Some("Home directory cannot be deleted.".into());
        }
        for sub in [
            "Desktop", "Documents", "Downloads", "Music", "Pictures", "Videos", "Public",
            "Templates", ".local", ".local/share", ".config", ".cache", ".ssh", ".gnupg", ".mozilla",
        ] {
            let p = home.join(sub);
            if canon_target == p || (matches!(sub, ".ssh" | ".gnupg" | ".mozilla") && canon_target.starts_with(&p)) {
                return Some(format!("Protected user directory '{}' cannot be deleted.", p.display()));
            }
        }
    }
    None
}

pub(crate) fn validate_external_file_delete(
    data_dir: &std::path::Path,
    canon_file: &std::path::Path,
    mode: &str,
) -> AppResult<()> {
    use std::os::unix::fs::MetadataExt;
    if let Some(msg) = is_protected_system_or_home_path(canon_file) {
        return Err(AppError::PermissionDenied(msg));
    }
    if let Ok(canon_data) = fs::canonicalize(data_dir) {
        if canon_file == canon_data || canon_data.starts_with(canon_file) {
            return Err(AppError::PermissionDenied("Protected FrameBridge data path cannot be deleted.".into()));
        }
    }
    let parent = canon_file
        .parent()
        .ok_or_else(|| AppError::PermissionDenied("Target has no writable parent directory.".into()))?;
    if !access_ok(parent, libc::W_OK | libc::X_OK) {
        return Err(AppError::PermissionDenied(format!(
            "No write permission on parent directory '{}'.",
            parent.display()
        )));
    }
    if mode == "move_to_trash" {
        let trash_root = crate::trash_util::resolve_trash_root(data_dir);
        let anchor = [trash_root.as_path(), data_dir]
            .into_iter()
            .find(|p| p.exists())
            .or_else(|| trash_root.parent());
        if let Some(anchor) = anchor {
            if !access_ok(anchor, libc::W_OK | libc::X_OK) {
                return Err(AppError::PermissionDenied(format!(
                    "Trash directory '{}' is not writable.",
                    anchor.display()
                )));
            }
            if let (Ok(tm), Ok(am)) = (fs::metadata(canon_file), fs::metadata(anchor)) {
                if tm.dev() != am.dev() && crate::paths::resolve_executable("gio").is_none() {
                    return Err(AppError::Unavailable(
                        "Cross-device Move to Trash requires 'gio', which is unavailable.".into(),
                    ));
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn validate_physical_delete_safety(
    paths: &crate::paths::AppPaths,
    canon_target: &std::path::Path,
    is_dir: bool,
) -> (bool, bool, Option<String>, Option<String>) {
    use std::os::unix::fs::MetadataExt;
    if let Some(reason) = is_protected_delete_path(paths, canon_target) {
        return (false, false, Some(reason.clone()), Some(reason));
    }
    let Some(parent) = canon_target.parent() else {
        let msg = "Target has no writable parent directory.".to_string();
        return (false, false, Some(msg.clone()), Some(msg));
    };
    if !access_ok(parent, libc::W_OK | libc::X_OK) {
        let msg = format!("No write permission on parent directory '{}'.", parent.display());
        return (false, false, Some(msg.clone()), Some(msg));
    }
    if is_dir && !access_ok(canon_target, libc::R_OK | libc::X_OK) {
        let msg = "No read/traverse permission on project directory.".to_string();
        return (false, false, Some(msg.clone()), Some(msg));
    }
    let can_perm = !is_dir || access_ok(canon_target, libc::W_OK);
    let perm_reason = (!can_perm).then(|| "No write permission inside project directory for permanent deletion.".to_string());

    let trash_root = crate::trash_util::resolve_trash_root(&paths.data_dir);
    let trash_anchor = [trash_root.as_path(), paths.data_dir.as_path()]
        .into_iter()
        .find(|p| p.exists())
        .or_else(|| trash_root.parent());
    let mut can_trash = true;
    let mut trash_reason = None;
    if let Some(anchor) = trash_anchor {
        if !access_ok(anchor, libc::W_OK | libc::X_OK) {
            can_trash = false;
            trash_reason = Some(format!("Trash directory '{}' is not writable.", anchor.display()));
        } else if let (Ok(tm), Ok(am)) = (fs::metadata(canon_target), fs::metadata(anchor)) {
            if tm.dev() != am.dev() && crate::paths::resolve_executable("gio").is_none() {
                can_trash = false;
                trash_reason = Some("Cross-device Move to Trash requires 'gio', which is unavailable.".into());
            }
        }
    }
    (can_trash, can_perm, trash_reason, perm_reason)
}

pub(crate) fn scan_nle_asset_paths_readonly(data_dir: &std::path::Path) -> Vec<(String, String)> {
    let nle_db = data_dir.join("video-editor/nle.db");
    if !nle_db.is_file() {
        return Vec::new();
    }
    let Ok(conn) = rusqlite::Connection::open_with_flags(
        &nle_db,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return Vec::new();
    };
    let Ok(mut stmt) = conn.prepare(
        "SELECT p.name, a.source_path FROM nle_media_assets a LEFT JOIN nle_projects p ON p.id = a.project_id",
    ) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map([], |r| {
        Ok((
            r.get::<_, Option<String>>(0)?.unwrap_or_else(|| "NLE Project".into()),
            r.get::<_, String>(1)?,
        ))
    }) else {
        return Vec::new();
    };
    rows.filter_map(Result::ok).collect()
}

fn find_project_shared_references(
    db: &crate::db::Database,
    data_dir: &std::path::Path,
    target_project_id: &str,
    target_canon: &std::path::Path,
) -> Vec<String> {
    let mut refs = Vec::new();
    if let Ok(others) = db.list_all_projects_including_removed() {
        for other in others {
            if other.id == target_project_id {
                continue;
            }
            if let Ok(other_canon) = fs::canonicalize(&other.root_path) {
                if other_canon == target_canon
                    || other_canon.starts_with(target_canon)
                    || target_canon.starts_with(&other_canon)
                {
                    refs.push(format!("Studio project '{}' shares/nests directory", other.name));
                }
            }
        }
    }
    if let Ok(other_assets) = db.list_other_projects_media_assets(target_project_id) {
        for asset in other_assets {
            if let Ok(canon) = fs::canonicalize(&asset.local_path) {
                if canon.starts_with(target_canon) {
                    refs.push(format!(
                        "Project media record '{}' ({}) references this folder",
                        asset.original_filename, asset.project_id
                    ));
                }
            }
        }
    }
    for (nle_name, source_path) in scan_nle_asset_paths_readonly(data_dir) {
        if let Ok(canon) = fs::canonicalize(&source_path) {
            if canon.starts_with(target_canon) {
                refs.push(format!("NLE project '{}' references '{}'", nle_name, source_path));
            }
        }
    }
    let nle_projects_dir = data_dir.join("video-editor/projects");
    if let Ok(canon_nle) = fs::canonicalize(&nle_projects_dir) {
        if canon_nle == target_canon || canon_nle.starts_with(target_canon) {
            refs.push("Contains NLE Video Editor project storage".into());
        }
    }
    refs.sort();
    refs.dedup();
    refs
}

fn dir_status_reason(status: &str) -> String {
    match status {
        "missing" => "Project directory does not exist on disk. You can remove it from the library or clean up stale metadata.".into(),
        "symlink" => "Project path is a symbolic link. Physical deletion is blocked to protect symlink targets.".into(),
        "not_directory" => "Project path is not a directory. Physical deletion is blocked.".into(),
        _ => "Project directory cannot be accessed due to filesystem permissions or I/O error.".into(),
    }
}

fn build_deletion_inspection(
    db: &crate::db::Database,
    paths: &crate::paths::AppPaths,
    project: &Project,
    active_agent: bool,
    active_render: bool,
    active_tts: bool,
) -> ProjectDeletionInspection {
    let class = classify_project_path(&paths.projects_dir, &project.root_path);
    let ownership = if class.is_managed { "managed" } else { "external" }.to_string();
    let (file_count, apparent_bytes, allocated_bytes, truncated) = match &class.canonical_dir {
        Some(canon) => compute_dir_stats(canon, 50_000),
        None => (0, 0, 0, false),
    };
    let actual_disk_bytes = if file_count > 0 && allocated_bytes == 0 {
        apparent_bytes.max(1)
    } else {
        allocated_bytes.max(apparent_bytes)
    };
    let snap_dir = paths.snapshots_dir.join(&project.id);
    let snapshot_bytes = if snap_dir.is_dir() {
        let (_, sa, sb, _) = compute_dir_stats(&snap_dir, 20_000);
        sb.max(sa)
    } else {
        0
    };
    let shared_references = match &class.canonical_dir {
        Some(canon) => find_project_shared_references(db, &paths.data_dir, &project.id, canon),
        None => Vec::new(),
    };
    let mut warnings = Vec::new();
    let active_msg = match (active_agent, active_render, active_tts) {
        (true, _, _) => Some("An AI agent run is currently active in this project. Stop it before deleting.".to_string()),
        (_, true, _) => Some("A render job is currently running for this project. Cancel it before deleting.".to_string()),
        (_, _, true) => Some("A voiceover/TTS job is currently running for this project. Wait for it to finish before deleting.".to_string()),
        _ => None,
    };
    if let Some(ref m) = active_msg {
        warnings.push(m.clone());
    }
    if class.directory_status != "present" {
        warnings.push(dir_status_reason(class.directory_status));
    } else if !class.is_managed {
        warnings.push("External project directory: physical deletion will modify files outside FrameBridge's managed workspace and requires explicit confirmation.".into());
    }
    if !shared_references.is_empty() {
        warnings.push(format!(
            "{} cross-project reference(s) detected. File deletion is blocked to prevent data loss.",
            shared_references.len()
        ));
    }
    if truncated {
        warnings.push("Directory scan reached limit (50,000 entries); size shown is a lower bound.".into());
    }

    let (can_trash, can_perm, trash_disabled_reason, permanent_delete_disabled_reason) =
        if let Some(ref m) = active_msg {
            (false, false, Some(m.clone()), Some(m.clone()))
        } else if let Some(ref canon) = class.canonical_dir {
            if !shared_references.is_empty() {
                let m = format!(
                    "Blocked by {} cross-project reference(s).",
                    shared_references.len()
                );
                (false, false, Some(m.clone()), Some(m))
            } else {
                validate_physical_delete_safety(paths, canon, true)
            }
        } else {
            let m = dir_status_reason(class.directory_status);
            (false, false, Some(m.clone()), Some(m))
        };

    let reclaimable_bytes = if class.directory_status == "present" && (can_trash || can_perm) {
        actual_disk_bytes.saturating_add(snapshot_bytes)
    } else if class.directory_status == "missing" {
        snapshot_bytes
    } else {
        0
    };

    ProjectDeletionInspection {
        project_id: project.id.clone(),
        name: project.name.clone(),
        root_path: project.root_path.clone(),
        is_managed: class.is_managed,
        ownership,
        directory_status: class.directory_status.to_string(),
        file_count,
        total_bytes: apparent_bytes,
        actual_disk_bytes,
        snapshot_bytes,
        reclaimable_bytes,
        active_agent,
        active_render,
        active_tts,
        shared_references,
        requires_external_confirmation: !class.is_managed && class.directory_status == "present",
        can_cleanup_missing_metadata: class.directory_status == "missing" && active_msg.is_none(),
        can_move_to_trash: can_trash,
        can_permanent_delete: can_perm,
        trash_disabled_reason,
        permanent_delete_disabled_reason,
        warnings,
    }
}

pub(crate) fn delete_project_impl(
    db: &crate::db::Database,
    paths: &crate::paths::AppPaths,
    agent_runs: &crate::agents::runner::AgentRunManager,
    active_render_mem: bool,
    watcher: Option<&crate::watcher::ProjectWatcher>,
    project_id: &str,
    mode: &str,
    confirm_name: Option<&str>,
    allow_external_delete: bool,
) -> AppResult<ProjectDeleteResult> {
    let _lease = agent_runs.claim_project(project_id)?;
    let proj = db
        .get_project(project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let active_render = active_render_mem || db.has_active_render_job(project_id)?;
    if active_render {
        return Err(AppError::Conflict(
            "Stop the active render before deleting this project".into(),
        ));
    }
    if db.has_active_production(project_id, crate::db::production::Kind::Speech) {
        return Err(AppError::Conflict(
            "Wait for the active TTS/voiceover job to finish before deleting this project".into(),
        ));
    }
    match mode {
        "remove_library" => {
            db.set_project_library_removed(project_id, true)?;
            if let Some(w) = watcher {
                w.stop_if_project(project_id);
            }
            Ok(ProjectDeleteResult {
                project_id: project_id.to_string(),
                mode: mode.to_string(),
                freed_bytes: 0,
                files_deleted: false,
                trash_token: None,
                saved_project: None,
            })
        }
        "cleanup_missing" => {
            let class = classify_project_path(&paths.projects_dir, &proj.root_path);
            if class.directory_status != "missing" {
                return Err(AppError::Conflict(
                    "Project directory still exists; cannot clean up as missing metadata.".into(),
                ));
            }
            if let Some(w) = watcher {
                w.stop_if_project(project_id);
            }
            let snap_dir = paths.snapshots_dir.join(project_id);
            let snapshot_bytes = if snap_dir.is_dir() && snap_dir.starts_with(&paths.snapshots_dir) {
                let (_, sa, sb, _) = compute_dir_stats(&snap_dir, 20_000);
                let _ = fs::remove_dir_all(&snap_dir);
                sb.max(sa)
            } else {
                0
            };
            let _ = db.delete_project_record(project_id)?;
            Ok(ProjectDeleteResult {
                project_id: project_id.to_string(),
                mode: mode.to_string(),
                freed_bytes: snapshot_bytes,
                files_deleted: false,
                trash_token: None,
                saved_project: Some(proj),
            })
        }
        "move_to_trash" | "permanent_delete" => {
            let class = classify_project_path(&paths.projects_dir, &proj.root_path);
            let Some(canon_root) = class.canonical_dir else {
                let msg = dir_status_reason(class.directory_status);
                return Err(if class.directory_status == "missing" {
                    AppError::NotFound(msg)
                } else {
                    AppError::PermissionDenied(msg)
                });
            };
            if !class.is_managed && !allow_external_delete {
                return Err(AppError::PermissionDenied(
                    "Explicit user authorization is required to delete an external project directory.".into(),
                ));
            }
            let (can_trash, can_perm, trash_reason, perm_reason) =
                validate_physical_delete_safety(paths, &canon_root, true);
            if mode == "move_to_trash" && !can_trash {
                return Err(AppError::PermissionDenied(
                    trash_reason.unwrap_or_else(|| "Move to Trash is not permitted for this directory.".into()),
                ));
            }
            if mode == "permanent_delete" && !can_perm {
                return Err(AppError::PermissionDenied(
                    perm_reason.unwrap_or_else(|| "Permanent deletion is not permitted for this directory.".into()),
                ));
            }
            let shared = find_project_shared_references(db, &paths.data_dir, project_id, &canon_root);
            if !shared.is_empty() {
                return Err(AppError::PermissionDenied(format!(
                    "Cannot delete project files while referenced by another project: {}",
                    shared.join("; ")
                )));
            }
            if mode == "permanent_delete"
                && confirm_name.map(str::trim) != Some(proj.name.trim())
            {
                return Err(AppError::Validation(
                    "Confirmation name must match the exact project name for permanent deletion.".into(),
                ));
            }
            let (fc, apparent, allocated, _) = compute_dir_stats(&canon_root, 50_000);
            let disk_bytes = if fc > 0 && allocated == 0 {
                apparent.max(1)
            } else {
                allocated.max(apparent)
            };
            if let Some(w) = watcher {
                w.stop_if_project(project_id);
            }
            let trash_token = if mode == "move_to_trash" {
                let trash_root = crate::trash_util::resolve_trash_root(&paths.data_dir);
                Some(crate::trash_util::move_to_xdg_trash(&trash_root, &canon_root)?)
            } else {
                fs::remove_dir_all(&canon_root)?;
                None
            };
            if canon_root.exists() || fs::symlink_metadata(&canon_root).is_ok() {
                return Err(AppError::Internal(
                    "Project directory still exists after deletion; database record was preserved.".into(),
                ));
            }
            // Only remove DB records and snapshots after filesystem action succeeds.
            let _ = db.delete_project_record(project_id)?;
            let snap_dir = paths.snapshots_dir.join(project_id);
            let snap_freed = if snap_dir.is_dir() && snap_dir.starts_with(&paths.snapshots_dir) {
                let (_, sa, sb, _) = compute_dir_stats(&snap_dir, 20_000);
                let _ = fs::remove_dir_all(&snap_dir);
                sb.max(sa)
            } else {
                0
            };
            Ok(ProjectDeleteResult {
                project_id: project_id.to_string(),
                mode: mode.to_string(),
                freed_bytes: disk_bytes.saturating_add(snap_freed),
                files_deleted: true,
                trash_token,
                saved_project: Some(proj),
            })
        }
        other => Err(AppError::Validation(format!(
            "Unsupported project delete mode: '{other}'"
        ))),
    }
}

pub(crate) fn restore_trashed_project_impl(
    db: &crate::db::Database,
    paths: &crate::paths::AppPaths,
    project: Project,
    trash_token: &crate::trash_util::TrashUndoToken,
    allow_external_restore: bool,
) -> AppResult<Project> {
    if db.get_project(&project.id)?.is_some() {
        return Err(AppError::Conflict("Project already exists in the library.".into()));
    }
    let class = classify_project_path(&paths.projects_dir, &trash_token.original_path);
    let allowed_parent = if class.is_managed {
        paths.projects_dir.clone()
    } else if allow_external_restore {
        let orig = std::path::Path::new(&trash_token.original_path);
        let orig_norm = normalize_path_via_existing_ancestor(orig)
            .ok_or_else(|| AppError::InvalidPath("Invalid restore destination.".into()))?;
        if let Some(reason) = is_protected_delete_path(paths, &orig_norm) {
            return Err(AppError::PermissionDenied(reason));
        }
        let parent = orig
            .parent()
            .ok_or_else(|| AppError::InvalidPath("Invalid restore destination.".into()))?;
        let canon_parent = validate_existing_dir(parent)?;
        if matches!(
            canon_parent.to_str(),
            Some("/" | "/bin" | "/boot" | "/dev" | "/etc" | "/lib" | "/lib32" | "/lib64" | "/proc" | "/root" | "/run" | "/sbin" | "/sys" | "/usr" | "/var")
        ) {
            return Err(AppError::PermissionDenied(format!(
                "Cannot restore into protected system directory '{}'.",
                canon_parent.display()
            )));
        }
        canon_parent
    } else {
        return Err(AppError::PermissionDenied(
            "Explicit authorization is required to restore an external project directory.".into(),
        ));
    };
    let trash_root = crate::trash_util::resolve_trash_root(&paths.data_dir);
    crate::trash_util::restore_from_xdg_trash(&trash_root, trash_token, &allowed_parent)?;
    db.insert_project(&project)?;
    Ok(project)
}

#[tauri::command]
pub async fn inspect_project_deletion(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<ProjectDeletionInspection> {
    let proj = state
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let active_agent = state.agent_runs.is_project_active(&project_id);
    let active_render = state.renders.has_active_project(&project_id).await
        || state.db.has_active_render_job(&project_id)?;
    let active_tts = state
        .db
        .has_active_production(&project_id, crate::db::production::Kind::Speech);
    let db = state.db.clone();
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || {
        build_deletion_inspection(&db, &paths, &proj, active_agent, active_render, active_tts)
    })
    .await
    .map_err(|e| AppError::Internal(format!("Inspection worker failed: {e}")))
}

#[tauri::command]
pub async fn delete_project(
    state: State<'_, AppState>,
    project_id: String,
    mode: String,
    confirm_name: Option<String>,
    allow_external_delete: Option<bool>,
) -> AppResult<ProjectDeleteResult> {
    let active_render_mem = state.renders.has_active_project(&project_id).await;
    delete_project_impl(
        &state.db,
        &state.paths,
        &state.agent_runs,
        active_render_mem,
        Some(&state.watcher),
        &project_id,
        &mode,
        confirm_name.as_deref(),
        allow_external_delete.unwrap_or(false),
    )
}

#[tauri::command]
pub fn restore_trashed_project(
    state: State<'_, AppState>,
    project: Project,
    trash_token: crate::trash_util::TrashUndoToken,
    allow_external_restore: Option<bool>,
) -> AppResult<Project> {
    restore_trashed_project_impl(
        &state.db,
        &state.paths,
        project,
        &trash_token,
        allow_external_restore.unwrap_or(false),
    )
}

#[tauri::command]
pub async fn batch_delete_projects(
    state: State<'_, AppState>,
    project_ids: Vec<String>,
    mode: String,
) -> AppResult<Vec<ProjectDeleteResult>> {
    if mode != "remove_library" && mode != "move_to_trash" {
        return Err(AppError::Validation(
            "Batch deletion supports only 'remove_library' or 'move_to_trash'.".into(),
        ));
    }
    // Pre-validate all targets before mutating any project.
    for pid in &project_ids {
        let proj = state
            .db
            .get_project(pid)?
            .ok_or_else(|| AppError::NotFound(format!("Project '{pid}' not found")))?;
        let active_agent = state.agent_runs.is_project_active(pid);
        let active_render = state.renders.has_active_project(pid).await
            || state.db.has_active_render_job(pid)?;
        let active_tts = state
            .db
            .has_active_production(pid, crate::db::production::Kind::Speech);
        if active_agent || active_render || active_tts {
            return Err(AppError::Conflict(format!(
                "Project '{}' has an active job and cannot be batch-deleted.",
                proj.name
            )));
        }
        if mode == "move_to_trash" {
            let insp = build_deletion_inspection(
                &state.db,
                &state.paths,
                &proj,
                active_agent,
                active_render,
                active_tts,
            );
            if !insp.is_managed || !insp.can_move_to_trash {
                return Err(AppError::PermissionDenied(format!(
                    "Batch Move to Trash is only allowed for safe managed projects ('{}' blocked: {}).",
                    proj.name,
                    insp.trash_disabled_reason
                        .unwrap_or_else(|| "external or unsafe directory".into())
                )));
            }
        }
    }
    let mut results = Vec::new();
    for pid in project_ids {
        let active_render_mem = state.renders.has_active_project(&pid).await;
        results.push(delete_project_impl(
            &state.db,
            &state.paths,
            &state.agent_runs,
            active_render_mem,
            Some(&state.watcher),
            &pid,
            &mode,
            None,
            false,
        )?);
    }
    Ok(results)
}

#[cfg(test)]
mod delete_tests {
    use super::*;

    fn mk_project(id: &str, name: &str, root: &std::path::Path) -> Project {
        let now = Utc::now().to_rfc3339();
        Project {
            id: id.into(),
            name: name.into(),
            root_path: root.to_string_lossy().into_owned(),
            engine_id: "hyperframes".into(),
            agent_profile_id: None,
            model_id: None,
            selected_skills: vec![],
            archived: false,
            template_id: None,
            created_at: now.clone(),
            updated_at: now.clone(),
            last_opened_at: now,
        }
    }

    #[test]
    fn safe_project_deletion_enforces_managed_missing_external_active_shared_and_confirm_guards() {
        let base = std::env::temp_dir().join(format!("fb_proj_del_{}", uuid::Uuid::new_v4()));
        let paths = crate::paths::AppPaths::from_roots(base.join("data"), base.join("config")).unwrap();
        let db = crate::db::Database::open(&paths).unwrap();
        let runs = crate::agents::runner::AgentRunManager::default();

        // Managed project present -> inspect, trash, restore, trash again
        let managed_dir = paths.projects_dir.join("alpha");
        fs::create_dir_all(&managed_dir).unwrap();
        fs::write(managed_dir.join("index.html"), b"<html></html>").unwrap();
        let p_alpha = mk_project("p-alpha", "Alpha", &managed_dir);
        db.insert_project(&p_alpha).unwrap();

        let insp = build_deletion_inspection(&db, &paths, &p_alpha, false, false, false);
        assert!(insp.is_managed && insp.ownership == "managed" && insp.directory_status == "present");
        assert!(insp.can_move_to_trash && insp.can_permanent_delete);
        assert_eq!(insp.file_count, 1);
        assert!(insp.actual_disk_bytes > 0 && insp.reclaimable_bytes >= insp.actual_disk_bytes);

        // Active agent blocks delete
        {
            let _lease = runs.claim_project("p-alpha").unwrap();
            assert!(matches!(
                delete_project_impl(&db, &paths, &runs, false, None, "p-alpha", "move_to_trash", None, false),
                Err(AppError::Conflict(_))
            ));
        }
        // Active render blocks delete
        assert!(matches!(
            delete_project_impl(&db, &paths, &runs, true, None, "p-alpha", "remove_library", None, false),
            Err(AppError::Conflict(_))
        ));
        // Active TTS blocks delete
        let _speech = db.try_production("p-alpha", crate::db::production::Kind::Speech).unwrap();
        let tts_insp = build_deletion_inspection(&db, &paths, &p_alpha, false, false, true);
        assert!(tts_insp.active_tts && !tts_insp.can_move_to_trash && tts_insp.trash_disabled_reason.is_some());
        assert!(matches!(
            delete_project_impl(&db, &paths, &runs, false, None, "p-alpha", "move_to_trash", None, false),
            Err(AppError::Conflict(_))
        ));
        drop(_speech);

        // Trash works & restore works
        let trashed = delete_project_impl(&db, &paths, &runs, false, None, "p-alpha", "move_to_trash", None, false).unwrap();
        assert!(!managed_dir.exists());
        assert!(trashed.files_deleted);
        assert!(db.get_project("p-alpha").unwrap().is_none());
        let tok = trashed.trash_token.unwrap();
        assert!(std::path::Path::new(&tok.trashed_path).is_dir());
        restore_trashed_project_impl(&db, &paths, trashed.saved_project.unwrap(), &tok, false).unwrap();
        assert!(managed_dir.join("index.html").is_file());
        assert!(db.get_project("p-alpha").unwrap().is_some());

        // Missing managed project -> STILL classified as managed + missing, NOT external
        let missing_dir = paths.projects_dir.join("test");
        let p_missing = mk_project("p-missing", "Missing Managed", &missing_dir);
        db.insert_project(&p_missing).unwrap();
        let miss_insp = build_deletion_inspection(&db, &paths, &p_missing, false, false, false);
        assert!(miss_insp.is_managed);
        assert_eq!(miss_insp.ownership, "managed");
        assert_eq!(miss_insp.directory_status, "missing");
        assert!(!miss_insp.can_move_to_trash && !miss_insp.can_permanent_delete);
        assert!(miss_insp.can_cleanup_missing_metadata);
        assert!(miss_insp.trash_disabled_reason.is_some());
        assert!(matches!(
            delete_project_impl(&db, &paths, &runs, false, None, "p-missing", "move_to_trash", None, false),
            Err(AppError::NotFound(_))
        ));
        let cleaned = delete_project_impl(&db, &paths, &runs, false, None, "p-missing", "cleanup_missing", None, false).unwrap();
        assert!(!cleaned.files_deleted);
        assert!(db.get_project("p-missing").unwrap().is_none());

        // External project requires explicit opt-in, supports trash + restore + permanent delete
        let ext_dir = base.join("external-proj");
        fs::create_dir_all(&ext_dir).unwrap();
        fs::write(ext_dir.join("brief.ts"), b"export default {}").unwrap();
        let p_ext = mk_project("p-ext", "External", &ext_dir);
        db.insert_project(&p_ext).unwrap();
        let ext_insp = build_deletion_inspection(&db, &paths, &p_ext, false, false, false);
        assert!(!ext_insp.is_managed && ext_insp.ownership == "external");
        assert!(ext_insp.requires_external_confirmation && ext_insp.can_move_to_trash && ext_insp.can_permanent_delete);
        assert!(matches!(
            delete_project_impl(&db, &paths, &runs, false, None, "p-ext", "move_to_trash", None, false),
            Err(AppError::PermissionDenied(_))
        ));
        assert!(matches!(
            delete_project_impl(&db, &paths, &runs, false, None, "p-ext", "permanent_delete", Some("External"), false),
            Err(AppError::PermissionDenied(_))
        ));
        let ext_trashed = delete_project_impl(&db, &paths, &runs, false, None, "p-ext", "move_to_trash", None, true).unwrap();
        assert!(!ext_dir.exists() && ext_trashed.files_deleted);
        let ext_tok = ext_trashed.trash_token.unwrap();
        restore_trashed_project_impl(&db, &paths, ext_trashed.saved_project.unwrap(), &ext_tok, true).unwrap();
        assert!(ext_dir.join("brief.ts").is_file());
        delete_project_impl(&db, &paths, &runs, false, None, "p-ext", "remove_library", None, false).unwrap();
        assert!(ext_dir.join("brief.ts").is_file());

        // Protected paths & symlinked projects blocked even with allow_external_delete=true
        let sym_dir = paths.projects_dir.join("sym-link");
        std::os::unix::fs::symlink(&ext_dir, &sym_dir).unwrap();
        let p_sym = mk_project("p-sym", "Symlink", &sym_dir);
        db.insert_project(&p_sym).unwrap();
        let sym_insp = build_deletion_inspection(&db, &paths, &p_sym, false, false, false);
        assert!(sym_insp.is_managed && sym_insp.directory_status == "symlink");
        assert!(!sym_insp.can_move_to_trash && !sym_insp.can_permanent_delete);
        assert!(matches!(
            delete_project_impl(&db, &paths, &runs, false, None, "p-sym", "permanent_delete", Some("Symlink"), true),
            Err(AppError::PermissionDenied(_))
        ));
        assert!(ext_dir.join("brief.ts").is_file());

        assert!(is_protected_delete_path(&paths, std::path::Path::new("/")).is_some());
        assert!(is_protected_delete_path(&paths, std::path::Path::new("/etc")).is_some());
        assert!(is_protected_delete_path(&paths, &fs::canonicalize(&paths.data_dir).unwrap()).is_some());
        assert!(is_protected_delete_path(&paths, &fs::canonicalize(&paths.projects_dir).unwrap()).is_some());

        // Permanent delete requires exact name
        let perm_dir = paths.projects_dir.join("beta");
        fs::create_dir_all(&perm_dir).unwrap();
        fs::write(perm_dir.join("index.html"), b"<html>beta</html>").unwrap();
        let p_beta = mk_project("p-beta", "Beta Video", &perm_dir);
        db.insert_project(&p_beta).unwrap();
        assert!(matches!(
            delete_project_impl(&db, &paths, &runs, false, None, "p-beta", "permanent_delete", Some("wrong"), false),
            Err(AppError::Validation(_))
        ));
        assert!(perm_dir.exists());
        delete_project_impl(&db, &paths, &runs, false, None, "p-beta", "permanent_delete", Some("Beta Video"), false).unwrap();
        assert!(!perm_dir.exists());
        assert!(db.get_project("p-beta").unwrap().is_none());

        // Shared reference blocks physical delete
        let shared_dir = paths.projects_dir.join("shared");
        fs::create_dir_all(&shared_dir).unwrap();
        let p_shared = mk_project("p-shared", "Shared", &shared_dir);
        db.insert_project(&p_shared).unwrap();
        let p_ref = mk_project("p-ref", "Ref", &paths.projects_dir.join("ref"));
        fs::create_dir_all(&p_ref.root_path).unwrap();
        db.insert_project(&p_ref).unwrap();
        db.upsert_project_media_asset(&crate::db::models::ProjectMediaAssetRecord {
            id: "ref-1".into(),
            project_id: "p-ref".into(),
            source_url: "local".into(),
            provider_id: "local".into(),
            original_filename: "clip.png".into(),
            local_path: shared_dir.join("clip.png").to_string_lossy().into_owned(),
            relative_path: "clip.png".into(),
            mime_type: "image/png".into(),
            file_size: 10,
            width: Some(1),
            height: Some(1),
            duration_secs: None,
            content_hash: "abc".into(),
            author: None,
            license: None,
            license_url: None,
            attribution: None,
            license_verified: false,
            commercial_use: "unknown".into(),
            downloaded_at: Utc::now().to_rfc3339(),
        }).unwrap();
        fs::write(shared_dir.join("clip.png"), b"0123456789").unwrap();
        let shared_insp = build_deletion_inspection(&db, &paths, &p_shared, false, false, false);
        assert!(!shared_insp.shared_references.is_empty());
        assert!(!shared_insp.can_move_to_trash);
        assert!(matches!(
            delete_project_impl(&db, &paths, &runs, false, None, "p-shared", "move_to_trash", None, false),
            Err(AppError::PermissionDenied(_))
        ));
        assert!(shared_dir.join("clip.png").is_file());

        let _ = fs::remove_dir_all(&base);
    }
}
