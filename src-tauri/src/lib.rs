pub const NAME: &str = env!("CARGO_PKG_NAME");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod agents;
pub mod commands;
pub mod db;
pub mod engines;
pub mod error;
pub mod media_protocol;
pub mod media_transport;
pub mod paths;
pub mod skills;
pub mod snapshots;
pub mod state;
pub mod terminal;
pub mod timeline;
pub mod watcher;

use crate::agents::runner::AgentRunManager;
use crate::db::Database;
use crate::engines::{EngineRegistry, RenderManager};
use crate::media_protocol::serve_media_request;
use crate::paths::{AppPaths, SecretStore};
use crate::state::AppState;
use crate::terminal::TerminalManager;
use crate::watcher::ProjectWatcher;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::Manager;

static SHUTDOWN_CLEANUP_DONE: AtomicBool = AtomicBool::new(false);

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let start_instant = Instant::now();
    let appdir = std::env::var_os("APPDIR");
    let pythonhome = std::env::var_os("PYTHONHOME");
    let pythonpath = std::env::var_os("PYTHONPATH");
    let (scrub_home, scrub_path) = paths::appimage_python_env_needs_scrub(
        appdir.as_deref(),
        pythonhome.as_deref(),
        pythonpath.as_deref(),
    );
    if scrub_home {
        std::env::remove_var("PYTHONHOME");
    }
    if scrub_path {
        std::env::remove_var("PYTHONPATH");
    }

    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init();

    let paths = Arc::new(AppPaths::resolve().expect("Failed to initialize AppPaths"));
    let db = Arc::new(Database::open(&paths).expect("Failed to initialize SQLite database"));
    let secrets = Arc::new(SecretStore::new(paths.secrets_path.clone()));
    let engines = Arc::new(EngineRegistry::load(&paths.custom_engines_dir));

    let app_state = AppState {
        paths,
        db,
        secrets,
        terminals: Arc::new(TerminalManager::default()),
        agent_runs: Arc::new(AgentRunManager::default()),
        renders: Arc::new(RenderManager::default()),
        engines,
        watcher: Arc::new(ProjectWatcher::default()),
        start_instant,
        startup_ms: AtomicU64::new(0),
    };

    let app = tauri::Builder::default()
        .manage(app_state)
        .register_uri_scheme_protocol("fbmedia", |ctx, request| {
            let state = ctx.app_handle().state::<AppState>();
            let range_header = request
                .headers()
                .get("range")
                .or_else(|| request.headers().get("Range"))
                .and_then(|v| v.to_str().ok());

            let media_resp =
                serve_media_request(request.uri().path(), range_header, &state.db, &state.paths);

            let mut builder = tauri::http::Response::builder()
                .status(media_resp.status)
                .header("Content-Type", media_resp.content_type)
                .header("Accept-Ranges", "bytes")
                .header("Content-Length", media_resp.content_length.to_string())
                .header("Cache-Control", "no-store")
                .header("Access-Control-Allow-Origin", "*");

            if let Some(cr) = media_resp.content_range {
                builder = builder.header("Content-Range", cr);
            }

            builder.body(media_resp.body).unwrap_or_else(|_| {
                tauri::http::Response::builder()
                    .status(500)
                    .body(b"Failed to build media response".to_vec())
                    .unwrap()
            })
        })
        .setup(|app| {
            let state = app.state::<AppState>();
            match media_transport::MediaTransport::start(
                Arc::clone(&state.paths),
                Arc::clone(&state.db),
            ) {
                Ok(transport) => {
                    app.manage(transport);
                }
                Err(error) => tracing::warn!("Unable to start native preview transport: {error}"),
            }
            let ms = state.start_instant.elapsed().as_millis() as u64;
            state.startup_ms.store(ms, Ordering::Relaxed);
            tracing::info!("FrameBridge Studio initialized in {ms} ms");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // System
            commands::system::get_app_info,
            commands::system::get_preference,
            commands::system::set_preference,
            commands::system::create_db_backup,
            commands::system::get_runtime_metrics,
            commands::system::report_frame_metrics,
            commands::system::watch_active_project,
            // Projects
            commands::projects::list_templates,
            commands::projects::list_projects,
            commands::projects::create_project,
            commands::projects::inspect_import_directory,
            commands::projects::import_project,
            commands::projects::open_project,
            commands::projects::update_project,
            commands::projects::duplicate_project,
            commands::projects::create_snapshot,
            commands::projects::list_snapshots,
            commands::projects::restore_snapshot,
            // Agents & Dynamic Models
            commands::agents::discover_agents,
            commands::agents::inspect_agent_executable,
            commands::agents::list_agent_profiles,
            commands::agents::save_agent_profile,
            commands::agents::delete_agent_profile,
            commands::agents::discover_agent_models,
            commands::agents::discover_draft_models,
            commands::agents::agent_adapter_contract,
            commands::agents::discover_antigravity_agents,
            commands::agents::test_agent_connection,
            commands::agents::test_agent_project_access,
            commands::agents::list_sessions,
            commands::agents::create_session,
            commands::agents::list_messages,
            commands::agents::run_agent_prompt,
            commands::agents::cancel_agent_run,
            commands::agents::resolve_agent_approval,
            commands::agents::preview_agent_adapter,
            commands::agents::import_agent_adapter,
            commands::agents::export_agent_adapter,
            // Terminal
            commands::terminal::terminal_create_tab,
            commands::terminal::terminal_write,
            commands::terminal::terminal_resize,
            commands::terminal::terminal_close_tab,
            commands::terminal::terminal_list_tabs,
            // Skills
            commands::skills::list_skills,
            commands::skills::list_skill_sources,
            commands::skills::add_skill_source,
            commands::skills::remove_skill_source,
            // Engines & Render
            commands::engines::list_engines,
            commands::engines::inspect_composition,
            commands::engines::validate_project,
            commands::engines::start_render,
            commands::engines::cancel_render,
            commands::engines::list_render_jobs,
            commands::engines::open_rendered_file,
            commands::engines::open_external_studio,
            // Media
            media_transport::media_stream_url,
            commands::media::list_project_media,
            commands::media::import_project_media,
            commands::media::probe_media_file,
            commands::media::get_waveform_peaks,
            commands::media::get_video_thumbnail,
            commands::media::reveal_in_file_manager,
            commands::media::pick_local_paths,
            // Timeline
            commands::timeline::get_project_timeline,
            commands::timeline::update_timeline_clip,
            // Scripts
            commands::scripts::get_script_doc,
            commands::scripts::save_script_doc,
            commands::scripts::export_production_package,
        ])
        .build(tauri::generate_context!())
        .expect("error while building FrameBridge Studio");

    app.run(|app_handle, event| {
        if !matches!(
            event,
            tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit
        ) {
            return;
        }
        if SHUTDOWN_CLEANUP_DONE.swap(true, Ordering::SeqCst) {
            return;
        }
        let state = app_handle.state::<AppState>();
        state.watcher.stop();
        state.terminals.shutdown_all();
        let agents = Arc::clone(&state.agent_runs);
        let renders = Arc::clone(&state.renders);
        tauri::async_runtime::block_on(async {
            let cancelled = agents.cancel_all().await;
            renders.cancel_all().await;
            let wait_ms = if cancelled > 0 { 500 } else { 60 };
            tokio::time::sleep(Duration::from_millis(wait_ms)).await;
        });
    });
}
