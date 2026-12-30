use crate::db::models::RenderJobRecord;
use crate::engines::{CompositionInfo, EngineStatus, ValidationReport, VideoEngineAdapter};
use crate::error::{AppError, AppResult};
use crate::paths::{resolve_executable, validate_existing_dir};
use crate::state::AppState;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};

#[tauri::command]
pub async fn list_engines(state: State<'_, AppState>) -> AppResult<Vec<EngineStatus>> {
    let engines = state.engines.clone();
    tokio::task::spawn_blocking(move || engines.list_statuses())
        .await
        .map_err(|error| AppError::Internal(format!("Engine discovery worker failed: {error}")))
}

#[tauri::command]
pub async fn hyperframes_cache_status(
    state: State<'_, AppState>,
) -> AppResult<crate::engines::hyperframes::HyperFramesCacheReport> {
    let preferred = state.paths.cache_dir.join("hyperframes");
    tokio::task::spawn_blocking(move || {
        crate::engines::hyperframes::resolve_private_cache_dir(Some(&preferred))
    })
    .await
    .map_err(|err| AppError::Internal(format!("Cache check worker failed: {err}")))
}

#[tauri::command]
pub async fn repair_hyperframes_cache(
    state: State<'_, AppState>,
) -> AppResult<crate::engines::hyperframes::HyperFramesCacheReport> {
    let preferred = state.paths.cache_dir.join("hyperframes");
    tokio::task::spawn_blocking(move || {
        crate::engines::hyperframes::repair_private_cache_dir(Some(&preferred))
    })
    .await
    .map_err(|err| AppError::Internal(format!("Cache repair worker failed: {err}")))?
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
    let _lease = state.agent_runs.claim_project(&project_id)?;
    let app_handle = app.clone();
    let engine = proj.engine_id.clone();
    let requested = quality.clone();
    state
        .renders
        .start_render(adapter, db, proj.id, root, quality, move |ev| {
            let _ = &_lease;
            publish(&app_handle, &ev, &engine, &requested, None);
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
pub async fn render_preview_frame(
    state: State<'_, AppState>,
    project_id: String,
    time_secs: f64,
) -> AppResult<String> {
    let proj = state
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    if proj.engine_id != "raea" {
        return Err(AppError::Validation(
            "Single-frame still preview is only supported for RAEA projects.".into(),
        ));
    }
    let root = validate_existing_dir(Path::new(&proj.root_path))?;
    let entry = crate::engines::raea::RaeaAdapter::find_entry_tsx(&root)
        .ok_or_else(|| AppError::Validation("No RAEA `.tsx` entry composition found.".into()))?;
    let bin = crate::engines::raea::RaeaAdapter::detect_cli()
        .ok_or_else(|| AppError::Unavailable("RAEA CLI not found.".into()))?;
    let comp = crate::engines::raea::RaeaAdapter.inspect_composition(&root)?;
    let fps = comp.fps.max(1.0);
    let max_frame = ((comp.duration_secs.max(1.0 / fps) * fps).round() as u64).saturating_sub(1);
    let target_frame = ((time_secs.max(0.0) * fps).round() as u64).min(max_frame);
    let previews_dir = state.paths.previews_dir.clone();
    std::fs::create_dir_all(&previews_dir)?;
    let safe_pid: String = proj
        .id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let out_path = previews_dir.join(format!("still_{safe_pid}_{target_frame}.png"));

    let out_str = out_path.to_string_lossy().into_owned();
    let entry_str = entry.to_string_lossy().into_owned();
    let frame_str = target_frame.to_string();
    let out_clone = out_path.clone();
    let result = tokio::task::spawn_blocking(move || {
        crate::agents::discovery::run_quick_in(
            &bin,
            &["render", &entry_str, "--frame", &frame_str, "-o", &out_str],
            Some(&root),
            std::time::Duration::from_secs(60),
        )
    })
    .await
    .map_err(|e| AppError::Internal(format!("Still preview worker failed: {e}")))?;

    match result {
        Some(res) if res.success && out_clone.is_file() && std::fs::metadata(&out_clone).is_ok_and(|m| m.len() > 0) => {
            let canon = std::fs::canonicalize(&out_clone).unwrap_or(out_clone);
            Ok(canon.to_string_lossy().into_owned())
        }
        Some(res) => {
            let detail = [&res.stderr, &res.stdout]
                .into_iter()
                .flat_map(|s| s.lines().filter(|l| !l.trim().is_empty()))
                .take(8)
                .collect::<Vec<_>>()
                .join("\n");
            Err(AppError::Process(format!(
                "RAEA still frame render failed: {}",
                if detail.is_empty() { "no PNG produced" } else { &detail }
            )))
        }
        None => Err(AppError::Unavailable(
            "RAEA still frame render timed out or failed to start.".into(),
        )),
    }
}

#[tauri::command]
pub fn open_rendered_file(state: State<'_, AppState>, file_path: String) -> AppResult<()> {
    let p = PathBuf::from(&file_path);
    if !state.db.is_registered_project_path(&p)? {
        return Err(AppError::PermissionDenied(
            "File is outside registered projects".into(),
        ));
    }
    crate::platform::open_in_default_app(&p)
}

#[tauri::command]
pub fn open_external_studio(engine_id: String, project_path: Option<String>) -> AppResult<()> {
    match engine_id.as_str() {
        "hyperframes" => {
            let status = crate::engines::hyperframes::HyperFramesAdapter.detect();
            let gui = status.studio_gui_path.ok_or_else(|| {
                AppError::Unavailable("HyperFrames Studio desktop binary not found on this OS".into())
            })?;
            let bin = Path::new(&gui);
            let mut cmd = std::process::Command::new(bin);
            if let Some(p) = project_path {
                cmd.arg(p);
            }
            crate::platform::configure_bg_std_command(&mut cmd);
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
            crate::platform::configure_bg_std_command(&mut cmd);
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

fn publish(
    app: &AppHandle,
    ev: &crate::engines::RenderStreamEvent,
    engine: &str,
    quality: &str,
    task: Option<&str>,
) {
    let mut event = serde_json::json!(ev);
    event["quality"] = quality.into();
    event["engineId"] = engine.into();
    event["taskId"] = task.unwrap_or(&ev.job_id).into();
    event["updatedAt"] = chrono::Utc::now().to_rfc3339().into();
    let _ = app.emit("render:event", &event);
}

/// The calling agent already owns the project lease. Use the desktop renderer
/// so the same job can be observed and cancelled from the library or preview.
pub(crate) async fn render_for_agent(
    app: Arc<AppHandle>,
    project: String,
    root: PathBuf,
    engine: String,
    quality: String,
    run_id: String,
    mut cancelled: tokio::sync::watch::Receiver<bool>,
    unlimited_duration: bool,
) -> AppResult<serde_json::Value> {
    let state = app.state::<AppState>();
    let adapter = state
        .engines
        .get(&engine)
        .ok_or_else(|| AppError::Unavailable(format!("Engine {engine} unavailable")))?;
    let (done, mut result) = tokio::sync::mpsc::channel(1);
    let watchdog = state.agent_runs.watchdog(&run_id).await;
    let emitter = app.clone();
    let job = state
        .renders
        .start_render(
            adapter,
            state.db.clone(),
            project.clone(),
            root,
            quality.clone(),
            move |ev| {
                publish(&emitter, &ev, &engine, &quality, Some(&run_id));
                if !matches!(ev.status.as_str(), "running" | "queued") {
                    let _ = done.try_send(ev);
                }
            },
        )
        .await?;
    let _wait = watchdog.clone().map(crate::agents::runner::RenderWait::start);
    let reason = tokio::select! {
        _ = cancelled.wait_for(|v| *v) => Some("Agent cancelled"),
        _ = async {
            if unlimited_duration {
                std::future::pending::<()>().await;
            } else {
                tokio::time::sleep(std::time::Duration::from_secs(1200)).await;
            }
        } => Some("Render timed out"),
        event = result.recv() => {
            let ev = event.ok_or_else(|| AppError::Process("Renderer stopped before reporting its result".into()))?;
            if ev.status != "completed" {
                return Err(AppError::Process(ev.error.unwrap_or(ev.status)));
            }
            None
        }
    };
    if let Some(reason) = reason {
        state.renders.cancel(&job.id).await;
        return Err(AppError::Process(reason.into()));
    }
    let saved = state
        .db
        .list_render_jobs(&project)?
        .into_iter()
        .find(|j| j.id == job.id && j.status == "completed")
        .ok_or_else(|| AppError::Internal("Verified render could not be read back".into()))?;
    if saved.quality == "final" {
        if let Some(tx) = watchdog {
            tx.send_modify(|state| state.verified_export = true);
        }
    }
    Ok(serde_json::json!({"job":saved,"artifactId":job.id}))
}
