use crate::error::{AppError, AppResult};
use crate::paths::validate_existing_dir;
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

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

#[derive(Default)]
struct PendingChanges {
    paths: BTreeSet<String>,
    has_media_change: bool,
}

impl PendingChanges {
    fn push(&mut self, path: String) {
        self.has_media_change |= is_media_rel_path(&path);
        // Consumers refresh the project snapshot. Paths are a bounded diagnostic sample.
        if self.paths.len() < 256 {
            self.paths.insert(path);
        }
    }
}

impl Default for ProjectWatcher {
    fn default() -> Self {
        Self {
            inner: Mutex::new(None),
        }
    }
}

impl ProjectWatcher {
    pub fn watch_project<F>(&self, project_id: String, root_path: &Path, emit: F) -> AppResult<()>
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

        let (ev_tx, ev_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
        let pending = Arc::new(Mutex::new(PendingChanges::default()));

        let root_for_filter = canon_root.clone();
        let incoming = Arc::clone(&pending);
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            if let (Ok(event), Ok(mut changes)) = (res, incoming.lock()) {
                for path in event.paths {
                    if should_ignore_path(&root_for_filter, &path) {
                        continue;
                    }
                    if let Ok(rel) = path.strip_prefix(&root_for_filter) {
                        if !rel.as_os_str().is_empty() {
                            changes.push(rel.to_string_lossy().into_owned());
                        }
                    }
                }
                if !changes.paths.is_empty() {
                    let _ = ev_tx.try_send(());
                }
            }
        })
        .map_err(|e| AppError::Internal(format!("Failed to initialize file watcher: {e}")))?;

        watcher
            .watch(&canon_root, RecursiveMode::Recursive)
            .map_err(|e| AppError::Internal(format!("Failed to watch directory: {e}")))?;

        let pid_clone = project_id.clone();

        std::thread::Builder::new()
            .name(format!("fb-watch-{pid_clone}"))
            .spawn(move || {
                while ev_rx.recv().is_ok() {
                    // A continuous stream of modifications must still flush.
                    if !matches!(
                        stop_rx.recv_timeout(Duration::from_millis(240)),
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                    ) {
                        break;
                    }
                    let Ok(mut changes) = pending.lock() else {
                        break;
                    };
                    let batch = std::mem::take(&mut *changes);
                    drop(changes);
                    if !batch.paths.is_empty() {
                        emit(ProjectFilesChangedEvent {
                            project_id: pid_clone.clone(),
                            paths: batch.paths.into_iter().collect(),
                            has_media_change: batch.has_media_change,
                        });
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
        if s.starts_with(".render-")
            || matches!(
                s.as_ref(),
                ".git" | "node_modules" | "target" | ".cache" | ".next" | ".framebridge-backups"
            )
        {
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
    fn bounds_pending_paths_without_losing_media_invalidation() {
        let mut batch = PendingChanges::default();
        for i in 0..1000 {
            batch.push(format!("source-{i}.html"));
        }
        batch.push("last.mp4".into());
        assert_eq!(batch.paths.len(), 256);
        assert!(batch.has_media_change);
    }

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
