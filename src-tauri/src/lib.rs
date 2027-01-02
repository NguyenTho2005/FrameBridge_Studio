pub const NAME: &str = env!("CARGO_PKG_NAME");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod agents;
mod attachments;
pub mod audio_studio;
pub mod commands;
pub mod db;
mod desktop_guard;
pub mod engines;
pub mod error;
pub mod media_protocol;
pub mod modality;
pub mod media_transport;
pub mod paths;
pub mod platform;
pub mod portable;
pub mod skills;
pub mod snapshots;
pub mod state;
pub mod studio_review;
pub mod terminal;
pub mod timeline;
pub mod trash_util;
pub mod tts;
pub mod video_editor;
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

    #[cfg(target_os = "linux")]
    if std::env::var_os("GST_PLUGIN_FEATURE_RANK").is_none() {
        // Prevent GStreamer NVIDIA CUDA decoders from emitting memory:CUDAMemory
        // when libnvrtc is unavailable on desktop Linux, avoiding WebKitGTK <conv2>
        // caps-transform errors during preview. FFmpeg NVENC export is unaffected.
        std::env::set_var(
            "GST_PLUGIN_FEATURE_RANK",
            "nvh264dec:NONE,nvh265dec:NONE,nvav1dec:NONE,nvvp8dec:NONE,nvvp9dec:NONE",
        );
    }

    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init();

    let paths = Arc::new(AppPaths::resolve().expect("Failed to initialize AppPaths"));
    let _desktop = match desktop_guard::acquire(&paths.db_path) {
        Ok(guard) => guard,
        Err(error) => return desktop_guard::warn(error),
    };
    let db = match Database::open(&paths) {
        Ok(db) => Arc::new(db),
        Err(error) => return desktop_guard::warn(error),
    };
    let secrets = Arc::new(SecretStore::new(paths.secrets_path.clone()));
    let engines = Arc::new(EngineRegistry::load(&paths.custom_engines_dir));
    let tts = Arc::new(crate::tts::TtsManager::new(&paths.data_dir));
    let audio = Arc::new(crate::audio_studio::AudioStudioManager::new());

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
        nle: Arc::new(video_editor::NleLazyState::new()),
        tts,
        audio,
    };

    let app = {
        #[cfg(target_os = "linux")]
        if gtk::init().is_ok() {
            use webkit2gtk::{MemoryPressureSettings, WebsiteDataManager};
            let mut mp = MemoryPressureSettings::new();
            mp.set_memory_limit(256);
            mp.set_strict_threshold(0.75);
            mp.set_conservative_threshold(0.55);
            mp.set_poll_interval(5.0);
            mp.set_kill_threshold(0.0);
            WebsiteDataManager::set_memory_pressure_settings(&mut mp);
        }
        tauri::Builder::default()
    }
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
                .header("X-Content-Type-Options", "nosniff")
                .header("Content-Security-Policy", "sandbox; default-src 'none'")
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
            #[cfg(target_os = "linux")]
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.with_webview(|wv| {
                    use gtk::prelude::WidgetExt;
                    use webkit2gtk::{
                        CacheModel, HardwareAccelerationPolicy, SettingsExt, WebContextExt,
                        WebViewExt,
                    };
                    let view = wv.inner();
                    if let Some(ctx) = view.context() {
                        ctx.set_cache_model(CacheModel::DocumentViewer);
                    }
                    if platform::x11_display_lacks_dri3(view.display()) {
                        if let Some(settings) = WebViewExt::settings(&view) {
                            settings.set_hardware_acceleration_policy(
                                HardwareAccelerationPolicy::Never,
                            );
                            tracing::info!("Using software WebKit compositing on X11 without DRI3");
                        }
                    }
                });
            }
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
            commands::system::send_desktop_notification,
            commands::system::reclaim_idle_memory,
            commands::system::get_runtime_metrics,
            commands::system::report_frame_metrics,
            commands::system::watch_active_project,
            // Projects
            commands::projects::list_templates,
            commands::projects::list_projects,
            commands::projects::list_removed_projects,
            commands::projects::set_project_library_removed,
            commands::projects::inspect_project_deletion,
            commands::projects::delete_project,
            commands::projects::restore_trashed_project,
            commands::projects::batch_delete_projects,
            commands::projects::create_project,
            commands::projects::inspect_import_directory,
            commands::projects::import_project,
            commands::projects::open_project,
            commands::projects::update_project,
            commands::projects::duplicate_project,
            commands::projects::create_snapshot,
            commands::projects::list_snapshots,
            commands::projects::restore_snapshot,
            commands::projects::export_portable_project,
            commands::projects::import_portable_project,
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
            commands::agents::list_session_grants,
            commands::agents::revoke_session_grant,
            commands::agents::preview_agent_adapter,
            commands::agents::import_agent_adapter,
            commands::agents::export_agent_adapter,
            commands::agents::agent_model_capabilities,
            // Terminal
            commands::terminal::terminal_create_tab,
            commands::terminal::terminal_write,
            commands::terminal::terminal_resize,
            commands::terminal::terminal_close_tab,
            commands::terminal::terminal_list_tabs,
            // Skills
            commands::skills::list_skills,
            commands::skills::list_disabled_skills,
            commands::skills::set_skill_enabled,
            commands::skills::list_skill_sources,
            commands::skills::add_skill_source,
            commands::skills::remove_skill_source,
            // Engines & Render
            commands::engines::list_engines,
            commands::engines::hyperframes_cache_status,
            commands::engines::repair_hyperframes_cache,
            commands::engine_runtime::remotion_plan,
            commands::engine_runtime::manage_remotion,
            commands::engine_runtime::cancel_remotion_install,
            commands::engines::inspect_composition,
            commands::engines::validate_project,
            commands::engines::start_render,
            commands::engines::cancel_render,
            commands::engines::list_render_jobs,
            commands::engines::render_preview_frame,
            commands::engines::open_rendered_file,
            commands::engines::open_external_studio,
            // Media
            media_transport::media_stream_url,
            attachments::import_chat_attachment,
            attachments::paste_chat_attachment,
            attachments::import_webview_clipboard_image,
            attachments::cancel_attachment_import,
            attachments::chat_attachment_thumbnail,
            commands::media::list_project_media,
            commands::media::import_project_media,
            commands::media::inspect_project_media_lifecycle,
            commands::media::delete_project_media,
            commands::media::restore_project_media,
            commands::media::replace_project_media,
            commands::media::relink_missing_project_media,
            commands::media::remove_missing_project_media,
            commands::media::probe_media_file,
            commands::media::get_waveform_peaks,
            commands::media::get_video_thumbnail,
            commands::media::reveal_in_file_manager,
            commands::media::pick_local_paths,
            commands::media::get_media_search_settings,
            commands::media::save_media_search_settings,
            commands::media::list_project_media_assets,
            // Timeline
            commands::timeline::get_project_timeline,
            commands::timeline::update_timeline_clip,
            // Scripts
            commands::scripts::get_script_doc,
            commands::scripts::save_script_doc,
            commands::scripts::list_script_versions,
            commands::scripts::get_script_version,
            commands::scripts::prepare_script_scene_subtitles,
            commands::scripts::export_production_package,
            // Independent NLE Video Editor (lazy-initialized on first call)
            video_editor::commands::nle_get_capabilities,
            video_editor::commands::nle_get_playback_info,
            video_editor::commands::nle_suspend_workspace,
            video_editor::commands::nle_get_catalogs,
            video_editor::commands::nle_list_projects,
            video_editor::commands::nle_create_project,
            video_editor::commands::nle_open_project,
            video_editor::commands::nle_save_project,
            video_editor::commands::nle_recover_project,
            video_editor::commands::nle_duplicate_project,
            video_editor::commands::nle_archive_project,
            video_editor::commands::nle_delete_project,
            video_editor::commands::nle_export_project_bundle,
            video_editor::commands::nle_import_project_bundle,
            video_editor::commands::nle_media_url,
            video_editor::commands::nle_list_assets,
            video_editor::commands::nle_import_media,
            video_editor::commands::nle_relink_asset,
            video_editor::commands::nle_delete_asset,
            video_editor::commands::nle_inspect_media_lifecycle,
            video_editor::commands::nle_delete_assets,
            video_editor::commands::nle_restore_assets,
            video_editor::commands::nle_replace_asset,
            video_editor::commands::nle_get_waveform,
            video_editor::commands::nle_generate_proxy,
            video_editor::commands::nle_generate_reverse_clip,
            video_editor::commands::nle_extract_audio,
            video_editor::commands::nle_extract_frame,
            video_editor::commands::nle_transcode_media,
            video_editor::commands::nle_parse_subtitle_file,
            video_editor::commands::nle_import_subtitle_file,
            video_editor::commands::nle_import_subtitle_text,
            video_editor::commands::nle_read_clipboard_subtitle,
            video_editor::commands::nle_generate_voice_from_subtitles,
            video_editor::commands::nle_burn_subtitles_and_voice,
            video_editor::commands::nle_export_subtitle_file,
            // Universal TTS Manager (on-demand; zero startup model loading)
            commands::tts::tts_discover_providers,
            commands::tts::tts_list_providers,
            commands::tts::tts_save_provider,
            commands::tts::tts_delete_provider,
            commands::tts::tts_import_provider_manifest,
            commands::tts::tts_export_provider_manifest,
            commands::tts::tts_test_connection,
            commands::tts::tts_get_capabilities,
            commands::tts::tts_list_voices,
            commands::tts::tts_list_languages,
            commands::tts::tts_preview_voice,
            commands::tts::tts_generate_audio,
            commands::tts::tts_generate_from_subtitles,
            commands::tts::tts_get_job_status,
            commands::tts::tts_cancel_job,
            commands::tts::tts_validate_audio,
            commands::tts::tts_validate_video_audio,
            commands::tts::tts_start_service,
            commands::tts::tts_stop_service,
            commands::tts::tts_get_project_settings,
            commands::tts::tts_save_project_settings,
            commands::tts::tts_generate_project_voiceover,
            // Audio Studio v1.5.0 (lazy; zero startup model loading or workers)
            commands::audio_studio::audio_list_catalog,
            commands::audio_studio::audio_model_download_preflight,
            commands::audio_studio::audio_model_download_start,
            commands::audio_studio::audio_model_download_pause,
            commands::audio_studio::audio_model_download_resume,
            commands::audio_studio::audio_model_download_cancel,
            commands::audio_studio::audio_model_delete_preview,
            commands::audio_studio::audio_model_delete,
            commands::audio_studio::audio_model_verify,
            commands::audio_studio::audio_model_import_local,
            commands::audio_studio::audio_model_load,
            commands::audio_studio::audio_model_unload,
            commands::audio_studio::audio_hardware_status,
            commands::audio_studio::audio_storage_breakdown,
            commands::audio_studio::audio_storage_cleanup,
            commands::audio_studio::audio_storage_migrate,
            commands::audio_studio::audio_get_settings,
            commands::audio_studio::audio_set_setting,
            commands::audio_studio::audio_list_voices,
            commands::audio_studio::audio_save_voice,
            commands::audio_studio::audio_delete_voice,
            commands::audio_studio::audio_clone_synthesize,
            commands::audio_studio::audio_zerotts_synthesize,
            commands::audio_studio::audio_zerotts_list_voices,
            commands::audio_studio::audio_transcribe,
            commands::audio_studio::audio_export_subtitles,
            commands::audio_studio::audio_analyze,
            commands::audio_studio::audio_process_edit,
            commands::audio_studio::audio_mix_tracks,
            commands::audio_studio::audio_list_assets,
            commands::audio_studio::audio_register_asset,
            commands::audio_studio::audio_delete_asset,
            commands::audio_studio::audio_send_to_project,
            commands::audio_studio::audio_list_custom_engines,
            commands::audio_studio::audio_import_custom_engine,
            commands::audio_studio::audio_delete_custom_engine,
            commands::audio_studio::audio_list_agent_tools,
            commands::audio_studio::audio_invoke_agent_tool,
            video_editor::commands::nle_validate_lut,
            video_editor::commands::nle_detect_silence,
            video_editor::commands::nle_measure_loudness,
            video_editor::commands::nle_detect_beats,
            video_editor::commands::nle_detect_scenes,
            video_editor::commands::nle_estimate_export_size,
            video_editor::commands::nle_start_export,
            video_editor::commands::nle_cancel_export,
            video_editor::commands::nle_list_render_jobs,
            video_editor::commands::nle_list_templates,
            video_editor::commands::nle_save_template,
            video_editor::commands::nle_delete_template,
            video_editor::commands::nle_get_performance_settings,
            video_editor::commands::nle_set_performance_settings,
            video_editor::commands::nle_get_cache_usage,
            video_editor::commands::nle_clear_cache,
            video_editor::commands::nle_list_ai_models,
            video_editor::commands::nle_plan_agent_edit,
            video_editor::commands::nle_apply_agent_operations,
            video_editor::commands::nle_list_plugins,
            video_editor::commands::nle_install_plugin,
            video_editor::commands::nle_set_plugin_enabled,
            video_editor::commands::nle_remove_plugin,
            video_editor::commands::nle_list_tools,
            video_editor::commands::nle_invoke_tool,
            video_editor::commands::nle_validate_transaction,
            video_editor::commands::nle_preview_transaction,
            video_editor::commands::nle_apply_transaction,
            video_editor::commands::nle_list_checkpoints,
            video_editor::commands::nle_create_checkpoint,
            video_editor::commands::nle_restore_checkpoint,
            video_editor::commands::nle_list_agent_sessions,
            video_editor::commands::nle_list_agent_messages,
            video_editor::commands::nle_run_agent_edit,
            video_editor::commands::nle_cancel_agent_edit,
            video_editor::commands::nle_get_editor_skill,
            video_editor::commands::nle_get_capability_registry,
            video_editor::commands::nle_detect_agent_protocols,
            video_editor::commands::nle_run_agent_onboarding_test,
            video_editor::commands::nle_get_shortcuts,
            video_editor::commands::nle_set_shortcuts,
            video_editor::commands::nle_get_collaboration_status,
            // NLE AI Visual Review, QA and Self-Refinement
            video_editor::commands::nle_review_capabilities,
            video_editor::commands::nle_review_artifact_data_url,
            video_editor::commands::nle_review_invoke_tool,
            video_editor::commands::nle_review_run_technical,
            video_editor::commands::nle_review_run_agent,
            video_editor::commands::nle_review_list_reports,
            video_editor::commands::nle_review_get_report,
            video_editor::commands::nle_review_create_plan,
            video_editor::commands::nle_review_validate_plan,
            video_editor::commands::nle_review_apply_plan,
            video_editor::commands::nle_review_verify_refinement,
            video_editor::commands::nle_review_revert_refinement,
            video_editor::commands::nle_review_accept_revision,
            video_editor::commands::nle_review_list_history,
            video_editor::commands::nle_review_run_controller,
            video_editor::commands::nle_review_cancel,
            video_editor::commands::nle_review_compare_revisions,
            // Video Studio (HyperFrames / RAEA) AI Visual Review & Source Refinement
            commands::studio_review::studio_review_capabilities,
            commands::studio_review::studio_review_artifact_data_url,
            commands::studio_review::studio_review_invoke_tool,
            commands::studio_review::studio_review_run_agent,
            commands::studio_review::studio_review_get_report,
            commands::studio_review::studio_review_list_reports,
            commands::studio_review::studio_review_list_artifacts,
            commands::studio_review::studio_review_list_revisions,
            commands::studio_review::studio_review_working_source,
            commands::studio_review::studio_review_list_refinements,
            commands::studio_review::studio_review_get_refinement,
            commands::studio_review::studio_review_create_plan,
            commands::studio_review::studio_review_run_refinement,
            commands::studio_review::studio_review_run_auto_refinement,
            commands::studio_review::studio_review_revert,
            commands::studio_review::studio_review_accept,
            commands::studio_review::studio_review_source_diff,
            commands::studio_review::studio_review_cancel,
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
        let nle = Arc::clone(&state.nle);
        let tts = Arc::clone(&state.tts);
        let audio = Arc::clone(&state.audio);
        tauri::async_runtime::block_on(async {
            let cancelled = agents.cancel_all().await;
            renders.cancel_all().await;
            nle.shutdown_all().await;
            tts.shutdown_all().await;
            audio.shutdown_all().await;
            let wait_ms = if cancelled > 0 { 500 } else { 60 };
            tokio::time::sleep(Duration::from_millis(wait_ms)).await;
        });
    });
}
