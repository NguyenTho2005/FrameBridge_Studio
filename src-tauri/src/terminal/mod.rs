use crate::error::{AppError, AppResult};
use crate::paths::{build_enriched_path, validate_existing_dir};
use base64::Engine as _;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use serde::Serialize;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalOutputEvent {
    pub tab_id: String,
    pub data_b64: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalExitEvent {
    pub tab_id: String,
    pub exit_code: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalTabInfo {
    pub tab_id: String,
    pub title: String,
    pub cwd: String,
    pub shell: String,
    pub alive: bool,
}

struct PtySession {
    info: TerminalTabInfo,
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn portable_pty::Child + Send + Sync>,
}

impl PtySession {
    fn shutdown(&mut self) {
        let _ = self.writer.write_all(b"\x03");
        let _ = self.writer.flush();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct TerminalManager {
    sessions: Arc<Mutex<HashMap<String, PtySession>>>,
}

impl Default for TerminalManager {
    fn default() -> Self {
        Self {
            sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

impl Drop for TerminalManager {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.sessions.lock() {
            for (_, mut session) in guard.drain() {
                session.shutdown();
            }
        }
    }
}

impl TerminalManager {
    pub fn create_tab<F, E>(
        &self,
        tab_id: Option<String>,
        title: Option<String>,
        cwd: &Path,
        rows: u16,
        cols: u16,
        initial_command: Option<String>,
        on_output: F,
        on_exit: E,
    ) -> AppResult<TerminalTabInfo>
    where
        F: Fn(TerminalOutputEvent) + Send + Sync + 'static,
        E: Fn(TerminalExitEvent) + Send + Sync + 'static,
    {
        self.create_tab_with_command(
            tab_id,
            title,
            cwd,
            rows,
            cols,
            initial_command,
            None,
            on_output,
            on_exit,
        )
    }

    pub fn create_tab_with_command<F, E>(
        &self,
        tab_id: Option<String>,
        title: Option<String>,
        cwd: &Path,
        rows: u16,
        cols: u16,
        initial_command: Option<String>,
        executable: Option<crate::agents::adapters::BuiltCliCommand>,
        on_output: F,
        on_exit: E,
    ) -> AppResult<TerminalTabInfo>
    where
        F: Fn(TerminalOutputEvent) + Send + Sync + 'static,
        E: Fn(TerminalExitEvent) + Send + Sync + 'static,
    {
        let canon_cwd = validate_existing_dir(cwd)?;
        let id = tab_id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let shell = executable
            .as_ref()
            .map(|cmd| cmd.executable.to_string_lossy().into_owned())
            .unwrap_or_else(|| {
                std::env::var("SHELL")
                    .ok()
                    .filter(|s| !s.trim().is_empty() && Path::new(s).exists())
                    .unwrap_or_else(|| "/bin/bash".to_string())
            });

        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: rows.max(8),
                cols: cols.max(20),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| AppError::Process(format!("Failed to open PTY: {e}")))?;

        let mut cmd = CommandBuilder::new(&shell);
        cmd.cwd(&canon_cwd);
        cmd.env("PWD", canon_cwd.to_string_lossy().as_ref());
        cmd.env("PATH", build_enriched_path());
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env(
            "LANG",
            std::env::var("LANG").unwrap_or_else(|_| "en_US.UTF-8".into()),
        );

        if let Some(executable) = executable {
            cmd.args(executable.args);
            for (key, value) in executable.extra_env {
                cmd.env(key, value);
            }
        }

        let child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| AppError::Process(format!("Failed to spawn shell '{shell}': {e}")))?;
        drop(pair.slave);

        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| AppError::Process(format!("Failed to open PTY reader: {e}")))?;
        let mut writer = pair
            .master
            .take_writer()
            .map_err(|e| AppError::Process(format!("Failed to open PTY writer: {e}")))?;

        if let Some(init_cmd) = initial_command {
            if !init_cmd.trim().is_empty() {
                let line = format!("{}\n", init_cmd.trim_end());
                let _ = writer.write_all(line.as_bytes());
                let _ = writer.flush();
            }
        }

        let info = TerminalTabInfo {
            tab_id: id.clone(),
            title: title.unwrap_or_else(|| "Shell".into()),
            cwd: canon_cwd.to_string_lossy().into_owned(),
            shell,
            alive: true,
        };

        {
            let mut guard = self
                .sessions
                .lock()
                .map_err(|_| AppError::Internal("Terminal lock poisoned".into()))?;
            if let Some(mut old) = guard.remove(&id) {
                old.shutdown();
            }
            guard.insert(
                id.clone(),
                PtySession {
                    info: info.clone(),
                    master: pair.master,
                    writer,
                    child,
                },
            );
        }

        let sessions_ref = Arc::clone(&self.sessions);
        let thread_id = id.clone();
        // Apply backpressure to the reader when WebView delivery falls behind.
        // Sixteen 8 KiB chunks cap the queued PTY payload at 128 KiB.
        let (chunk_tx, chunk_rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(16);

        // Reader thread reads raw PTY bytes and forwards to 16ms batching emitter
        std::thread::Builder::new()
            .name(format!("fb-pty-read-{thread_id}"))
            .spawn(move || {
                let mut buf = [0u8; 8192];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if chunk_tx.send(buf[..n].to_vec()).is_err() {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
            })
            .map_err(|e| AppError::Process(format!("Failed to start PTY reader thread: {e}")))?;

        std::thread::Builder::new()
            .name(format!("fb-pty-emit-{thread_id}"))
            .spawn(move || {
                use std::time::{Duration, Instant};
                const MAX_BATCH_BYTES: usize = 24 * 1024;
                const BATCH_WINDOW: Duration = Duration::from_millis(16);

                let mut pending: Vec<u8> = Vec::with_capacity(8192);
                let mut window_start: Option<Instant> = None;

                loop {
                    let next = match window_start {
                        Some(start) => {
                            chunk_rx.recv_timeout(BATCH_WINDOW.saturating_sub(start.elapsed()))
                        }
                        None => chunk_rx
                            .recv()
                            .map_err(|_| std::sync::mpsc::RecvTimeoutError::Disconnected),
                    };
                    match next {
                        Ok(chunk) => {
                            if window_start.is_none() {
                                window_start = Some(Instant::now());
                            }
                            pending.extend_from_slice(&chunk);
                            if pending.len() >= MAX_BATCH_BYTES
                                || window_start
                                    .map(|s| s.elapsed() >= BATCH_WINDOW)
                                    .unwrap_or(false)
                            {
                                let encoded =
                                    base64::engine::general_purpose::STANDARD.encode(&pending);
                                on_output(TerminalOutputEvent {
                                    tab_id: thread_id.clone(),
                                    data_b64: encoded,
                                });
                                pending.clear();
                                window_start = None;
                            }
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                            if !pending.is_empty() {
                                let encoded =
                                    base64::engine::general_purpose::STANDARD.encode(&pending);
                                on_output(TerminalOutputEvent {
                                    tab_id: thread_id.clone(),
                                    data_b64: encoded,
                                });
                                pending.clear();
                                window_start = None;
                            }
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                            if !pending.is_empty() {
                                let encoded =
                                    base64::engine::general_purpose::STANDARD.encode(&pending);
                                on_output(TerminalOutputEvent {
                                    tab_id: thread_id.clone(),
                                    data_b64: encoded,
                                });
                            }
                            break;
                        }
                    }
                }
                let exit_code = sessions_ref.lock().ok().and_then(|mut map| {
                    map.get_mut(&thread_id).and_then(|sess| {
                        sess.info.alive = false;
                        sess.child.try_wait().ok().flatten().map(|s| s.exit_code())
                    })
                });
                on_exit(TerminalExitEvent {
                    tab_id: thread_id,
                    exit_code,
                });
            })
            .map_err(|e| AppError::Process(format!("Failed to start PTY reader thread: {e}")))?;

        Ok(info)
    }

    pub fn write(&self, tab_id: &str, data: &[u8]) -> AppResult<()> {
        let mut guard = self
            .sessions
            .lock()
            .map_err(|_| AppError::Internal("Terminal lock poisoned".into()))?;
        let sess = guard
            .get_mut(tab_id)
            .ok_or_else(|| AppError::NotFound(format!("Terminal tab '{tab_id}' not found")))?;
        sess.writer.write_all(data)?;
        sess.writer.flush()?;
        Ok(())
    }

    pub fn resize(&self, tab_id: &str, rows: u16, cols: u16) -> AppResult<()> {
        let guard = self
            .sessions
            .lock()
            .map_err(|_| AppError::Internal("Terminal lock poisoned".into()))?;
        let sess = guard
            .get(tab_id)
            .ok_or_else(|| AppError::NotFound(format!("Terminal tab '{tab_id}' not found")))?;
        sess.master
            .resize(PtySize {
                rows: rows.max(4),
                cols: cols.max(10),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| AppError::Process(format!("PTY resize failed: {e}")))?;
        Ok(())
    }

    pub fn close_tab(&self, tab_id: &str) -> AppResult<()> {
        let mut guard = self
            .sessions
            .lock()
            .map_err(|_| AppError::Internal("Terminal lock poisoned".into()))?;
        if let Some(mut sess) = guard.remove(tab_id) {
            sess.shutdown();
        }
        Ok(())
    }

    pub fn list_tabs(&self) -> AppResult<Vec<TerminalTabInfo>> {
        let guard = self
            .sessions
            .lock()
            .map_err(|_| AppError::Internal("Terminal lock poisoned".into()))?;
        Ok(guard.values().map(|s| s.info.clone()).collect())
    }

    /// Stop and reap every live PTY shell during application shutdown.
    pub fn shutdown_all(&self) {
        if let Ok(mut guard) = self.sessions.lock() {
            for (_, mut session) in guard.drain() {
                session.shutdown();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn real_pty_echo_resize_and_shutdown() {
        let mgr = TerminalManager::default();
        let (tx, rx) = mpsc::channel::<String>();
        let tmp = std::env::temp_dir();

        let info = mgr
            .create_tab(
                Some("t1".into()),
                Some("Test Shell".into()),
                &tmp,
                24,
                80,
                None,
                move |ev| {
                    if let Ok(bytes) =
                        base64::engine::general_purpose::STANDARD.decode(&ev.data_b64)
                    {
                        let _ = tx.send(String::from_utf8_lossy(&bytes).into_owned());
                    }
                },
                |_| {},
            )
            .unwrap();
        assert!(info.alive);

        mgr.resize("t1", 40, 120).unwrap();
        mgr.write("t1", b"echo FB_PTY_OK\n").unwrap();

        let mut collected = String::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(4);
        while std::time::Instant::now() < deadline {
            if let Ok(chunk) = rx.recv_timeout(Duration::from_millis(200)) {
                collected.push_str(&chunk);
                if collected.contains("FB_PTY_OK") {
                    break;
                }
            }
        }
        assert!(
            collected.contains("FB_PTY_OK"),
            "Expected PTY output to contain FB_PTY_OK, got: {collected}"
        );

        // Ctrl+C and clean shutdown
        mgr.write("t1", b"\x03").unwrap();
        mgr.close_tab("t1").unwrap();
        assert!(mgr.list_tabs().unwrap().is_empty());
    }

    #[test]
    fn shutdown_all_closes_active_tabs() {
        let mgr = TerminalManager::default();
        let tmp = std::env::temp_dir();
        mgr.create_tab(
            Some("t-all".into()),
            Some("Shell".into()),
            &tmp,
            24,
            80,
            None,
            |_| {},
            |_| {},
        )
        .unwrap();
        assert_eq!(mgr.list_tabs().unwrap().len(), 1);
        mgr.shutdown_all();
        assert!(mgr.list_tabs().unwrap().is_empty());
    }
}
