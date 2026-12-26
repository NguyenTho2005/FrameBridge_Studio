use crate::error::{AppError, AppResult};
use crate::paths::validate_existing_dir;
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectFilesChangedEvent {
    pub project_id: String,
    pub paths: Vec<String>,
    pub has_media_change: bool,
}

pub struct ProjectWatcher {
    inner: Mutex<Option<ActiveWatch>>,
}

struct ActiveWatch {
    _watcher: RecommendedWatcher,
    _stop_tx: std::sync::mpsc::Sender<()>,
    _project_id: String,
}

impl Default for ProjectWatcher {
    fn default() -> Self {
        Self {
            inner: Mutex::new(None),
        }
    }
}

impl ProjectWatcher {
    pub fn watch_project<F>(
        &self,
        project_id: String,
        root_path: &Path,
        emit: F,
    ) -> AppResult<()>
    where
        F: Fn(ProjectFilesChangedEvent) + Send + Sync + 'static,
    {
        let canon_root = validate_existing_dir(root_path)?;

        let mut guard = self
            .inner
            .lock()
            .map_err(|_| AppError::Internal("Watcher lock poisoned".into()))?;
        // Stop any previous watcher
        *guard = None;

        let (ev_tx, ev_rx) = std::sync::mpsc::channel::<Vec<PathBuf>>();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();

        let root_for_filter = canon_root.clone();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            if let Ok(event) = res {
                let filtered: Vec<PathBuf> = event
                    .paths
                    .into_iter()
                    .filter(|p| !should_ignore_path(&root_for_filter, p))
                    .collect();
                if !filtered.is_empty() {
                    let _ = ev_tx.send(filtered);
                }
            }
        })
        .map_err(|e| AppError::Internal(format!("Failed to initialize file watcher: {e}")))?;

        watcher
            .watch(&canon_root, RecursiveMode::Recursive)
            .map_err(|e| AppError::Internal(format!("Failed to watch directory: {e}")))?;

        let pid_clone = project_id.clone();
        let root_for_emit = canon_root.clone();
        let emit_arc = Arc::new(emit);

        std::thread::Builder::new()
            .name(format!("fb-watch-{pid_clone}"))
            .spawn(move || {
                let mut pending: Vec<PathBuf> = Vec::new();
                let mut last_ev: Option<Instant> = None;

                loop {
                    if stop_rx.try_recv().is_ok() {
                        break;
                    }
                    match ev_rx.recv_timeout(Duration::from_millis(80)) {
                        Ok(paths) => {
                            pending.extend(paths);
                            last_ev = Some(Instant::now());
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                            if let Some(t) = last_ev {
                                if t.elapsed() >= Duration::from_millis(240) && !pending.is_empty()
                                {
                                    let mut unique_rel: Vec<String> = pending
                                        .drain(..)
                                        .filter_map(|p| {
                                            p.strip_prefix(&root_for_emit)
                                                .ok()
                                                .map(|r| r.to_string_lossy().into_owned())
                                        })
                                        .filter(|s| !s.is_empty())
                                        .collect();
                                    unique_rel.sort();
                                    unique_rel.dedup();
                                    let has_media_change =
                                        unique_rel.iter().any(|r| is_media_rel_path(r));
                                    if !unique_rel.is_empty() {
                                        emit_arc(ProjectFilesChangedEvent {
                                            project_id: pid_clone.clone(),
                                            paths: unique_rel,
                                            has_media_change,
                                        });
                                    }
                                    last_ev = None;
                                }
                            }
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .map_err(|e| AppError::Internal(format!("Watcher thread failed: {e}")))?;

        *guard = Some(ActiveWatch {
            _watcher: watcher,
            _stop_tx: stop_tx,
            _project_id: project_id,
        });

        Ok(())
    }

    pub fn stop(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            *guard = None;
        }
    }

    pub fn stop_if_project(&self, project_id: &str) {
        if let Ok(mut guard) = self.inner.lock() {
            if guard.as_ref().is_some_and(|w| w._project_id == project_id) {
                *guard = None;
            }
        }
    }
}

fn should_ignore_path(root: &Path, path: &Path) -> bool {
    let rel = path.strip_prefix(root).unwrap_or(path);
    for comp in rel.components() {
        let s = comp.as_os_str().to_string_lossy();
        if s.starts_with(".render-") || matches!(
            s.as_ref(),
            ".git" | "node_modules" | "target" | ".cache" | ".next" | ".framebridge-backups"
        ) {
            return true;
        }
    }
    false
}

fn is_media_rel_path(rel: &str) -> bool {
    let lower = rel.to_ascii_lowercase();
    lower.ends_with(".mp4")
        || lower.ends_with(".webm")
        || lower.ends_with(".mov")
        || lower.ends_with(".wav")
        || lower.ends_with(".mp3")
        || lower.ends_with(".ogg")
        || lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".webp")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::mpsc;

    #[test]
    fn watcher_detects_new_media_file_with_debounce() {
        let tmp = std::env::temp_dir().join(format!("fb_watch_test_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(tmp.join("out")).unwrap();

        let watcher = ProjectWatcher::default();
        let (tx, rx) = mpsc::channel();
        watcher
            .watch_project("p-watch".into(), &tmp, move |ev| {
                let _ = tx.send(ev);
            })
            .unwrap();

        std::thread::sleep(Duration::from_millis(120));
        fs::write(tmp.join("out/demo.mp4"), b"fake-mp4-bytes").unwrap();

        let ev = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(ev.project_id, "p-watch");
        assert!(ev.has_media_change);
        assert!(ev.paths.iter().any(|p| p.contains("demo.mp4")));

        watcher.stop();
        let _ = fs::remove_dir_all(&tmp);
    }
}
