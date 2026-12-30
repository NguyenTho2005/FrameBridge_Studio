use crate::error::{AppError, AppResult};
use crate::paths::{validate_existing_dir, APP_ID, APP_SLUG};
use crate::state::AppState;
use serde::Serialize;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, State};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfoPayload {
    pub name: String,
    pub version: String,
    pub app_id: String,
    pub executable_name: String,
    pub data_dir: String,
    pub config_dir: String,
    pub projects_dir: String,
    pub db_path: String,
    pub bench_raf: bool,
    pub video_editor_enabled: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeMetricsPayload {
    pub startup_ms: u64,
    pub uptime_secs: u64,
    pub rss_mb: f64,
    pub pss_mb: f64,
    pub total_tree_pss_mb: f64,
    pub total_tree_rss_mb: f64,
    pub webkit_pss_mb: f64,
    pub threads: u64,
    pub pid: u32,
}

#[tauri::command]
pub fn get_app_info(state: State<'_, AppState>) -> AppInfoPayload {
    AppInfoPayload {
        name: "FrameBridge Studio Rust Edition".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        app_id: APP_ID.into(),
        executable_name: APP_SLUG.into(),
        data_dir: state.paths.data_dir.to_string_lossy().into_owned(),
        config_dir: state.paths.config_dir.to_string_lossy().into_owned(),
        projects_dir: state.paths.projects_dir.to_string_lossy().into_owned(),
        db_path: state.paths.db_path.to_string_lossy().into_owned(),
        bench_raf: std::env::var("FRAMEBRIDGE_BENCH_RAF").is_ok(),
        video_editor_enabled: crate::video_editor::is_video_editor_enabled(),
    }
}

#[tauri::command]
pub fn report_frame_metrics(
    phase: Option<String>,
    avg_ms: f64,
    p95_ms: f64,
    max_ms: f64,
    fps: f64,
    dropped: u32,
    samples: u32,
) {
    let phase = phase.as_deref().unwrap_or("startup");
    tracing::info!(
        "fb_raf_metrics phase={phase} avg_ms={avg_ms:.2} p95_ms={p95_ms:.2} max_ms={max_ms:.2} fps={fps:.1} dropped={dropped} samples={samples}"
    );
}

#[tauri::command]
pub fn get_preference(
    state: State<'_, AppState>,
    key: String,
) -> AppResult<Option<serde_json::Value>> {
    state.db.get_preference(&key)
}

#[tauri::command]
pub fn set_preference(
    state: State<'_, AppState>,
    key: String,
    value: serde_json::Value,
) -> AppResult<()> {
    state.db.set_preference(&key, &value)
}

#[tauri::command]
pub fn send_desktop_notification(
    title: String,
    body: String,
    urgency: Option<String>,
) {
    if std::env::var("FRAMEBRIDGE_NO_NOTIFY").as_deref() == Ok("1") {
        return;
    }
    let clean = |s: &str| -> String {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(200)
            .collect()
    };
    let title = clean(&title);
    let body = clean(&body);
    if title.is_empty() && body.is_empty() {
        return;
    }
    let urg = match urgency.as_deref() {
        Some("critical") => "critical",
        Some("low") => "low",
        _ => "normal",
    };
    #[cfg(target_os = "linux")]
    {
        if let Some(bin) = crate::paths::resolve_executable("notify-send") {
            let mut cmd = std::process::Command::new(bin);
            cmd.args([
                "-a",
                "FrameBridge Studio",
                "-u",
                urg,
                &title,
                &body,
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
            let _ = cmd.spawn();
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = urg;
        if let Some(bin) = crate::paths::resolve_executable("osascript") {
            let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
            let script = format!(
                "display notification \"{}\" with title \"{}\"",
                esc(&body),
                esc(&title)
            );
            let _ = std::process::Command::new(bin)
                .args(["-e", &script])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let _ = (title, body, urg);
}

#[tauri::command]
pub fn create_db_backup(state: State<'_, AppState>, label: Option<String>) -> AppResult<String> {
    state.db.create_backup(label.as_deref().unwrap_or("manual"))
}

/// Gently reclaim idle memory across WebKitGTK resource caches, SQLite, and glibc.
/// Rate-limited to at most once every 5 seconds so rapid navigation never stutters.
#[tauri::command]
pub fn reclaim_idle_memory(app: AppHandle, state: State<'_, AppState>) {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static LAST_RECLAIM: Mutex<Option<Instant>> = Mutex::new(None);
    if let Ok(mut guard) = LAST_RECLAIM.lock() {
        if guard.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
            return;
        }
        *guard = Some(Instant::now());
    }
    state.db.maintenance_reclaim();
    #[cfg(target_os = "linux")]
    {
        use tauri::Manager;
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.with_webview(|wv| {
                use webkit2gtk::{WebContextExt, WebViewExt};
                if let Some(ctx) = wv.inner().context() {
                    ctx.clear_cache();
                }
            });
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = app;
    crate::platform::trim_allocator();
}

#[tauri::command]
pub fn get_runtime_metrics(state: State<'_, AppState>) -> RuntimeMetricsPayload {
    let pid = std::process::id();
    let (rss_kb, pss_kb, threads) = read_proc_memory_and_threads(pid);
    let (tree_pss_kb, tree_rss_kb, webkit_pss_kb) = read_process_tree_memory(pid, pss_kb, rss_kb);

    RuntimeMetricsPayload {
        startup_ms: state.startup_ms.load(Ordering::Relaxed),
        uptime_secs: state.start_instant.elapsed().as_secs(),
        rss_mb: kb_to_mb(rss_kb),
        pss_mb: kb_to_mb(pss_kb),
        total_tree_pss_mb: kb_to_mb(tree_pss_kb),
        total_tree_rss_mb: kb_to_mb(tree_rss_kb),
        webkit_pss_mb: kb_to_mb(webkit_pss_kb),
        threads,
        pid,
    }
}

fn kb_to_mb(kb: u64) -> f64 {
    (kb as f64 / 1024.0 * 100.0).round() / 100.0
}

fn read_proc_memory_and_threads(pid: u32) -> (u64, u64, u64) {
    crate::platform::read_proc_mem_kb(pid)
}

fn read_process_tree_memory(root_pid: u32, root_pss_kb: u64, root_rss_kb: u64) -> (u64, u64, u64) {
    crate::platform::read_process_tree_mem_kb(root_pid, root_pss_kb, root_rss_kb)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_self_pss_and_rss_cleanly() {
        let pid = std::process::id();
        let (rss_kb, pss_kb, threads) = read_proc_memory_and_threads(pid);
        assert!(rss_kb > 0);
        assert!(pss_kb > 0);
        assert!(threads >= 1);
    }
}

#[tauri::command]
pub fn watch_active_project(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: Option<String>,
) -> AppResult<()> {
    let Some(pid) = project_id else {
        state.watcher.stop();
        return Ok(());
    };
    let proj = state
        .db
        .get_project(&pid)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{pid}' not found")))?;
    let root = validate_existing_dir(std::path::Path::new(&proj.root_path))?;

    let app_handle = app.clone();
    state.watcher.watch_project(pid, &root, move |ev| {
        let _ = app_handle.emit("project:files-changed", &ev);
        if ev.has_media_change {
            let _ = app_handle.emit("project:media-updated", &ev);
        }
    })
}
