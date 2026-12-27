//! Lazy, on-demand Python worker supervision & model lifecycle management.
//! Lifecycle: NotLoaded -> Loading -> Ready -> Running -> Idle -> Unloading -> NotLoaded.
//! Zero workers are spawned at startup. Idle reaper stops when no workers are alive.
use super::hardware::read_proc_mem;
use super::types::ActiveWorkerInfo;
use crate::error::{AppError, AppResult};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

const ZEROTTS_WORKER_PY: &str = include_str!("workers/zerotts_worker.py");
const WHISPER_WORKER_PY: &str = include_str!("workers/whisper_worker.py");

pub struct ManagedWorker {
    pub model_id: String,
    pub engine_id: String,
    pub device: String,
    pub state: String, // "loading" | "ready" | "running" | "idle" | "unloading"
    pub load_time_ms: u64,
    pub last_gen_ms: Option<u64>,
    pub last_used: Instant,
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl ManagedWorker {
    pub fn pid(&self) -> u32 {
        self.child.id().unwrap_or_default()
    }

    pub async fn send_rpc(&mut self, req: &Value) -> AppResult<Value> {
        let line = serde_json::to_string(req)?;
        self.stdin.write_all(format!("{line}\n").as_bytes()).await
            .map_err(|e| AppError::Process(format!("Worker stdin write failed: {e}")))?;
        self.stdin
            .flush().await
            .map_err(|e| AppError::Process(format!("Worker stdin flush failed: {e}")))?;
        let mut resp_line = String::new();
        let n = self
            .stdout
            .read_line(&mut resp_line).await
            .map_err(|e| AppError::Process(format!("Worker stdout read failed: {e}")))?;
        if n == 0 {
            return Err(AppError::Process("Worker exited unexpectedly".into()));
        }
        serde_json::from_str::<Value>(resp_line.trim())
            .map_err(|e| AppError::Process(format!("Worker returned invalid JSON: {e}")))
    }

    async fn shutdown(mut self) {
        let _ = self.child.start_kill();
        let _ = self.child.wait().await;
    }
}

#[derive(Default)]
pub struct WorkerPool {
    workers: Arc<Mutex<HashMap<String, ManagedWorker>>>,
    operation: Arc<Mutex<()>>,
    reaper_active: Arc<std::sync::atomic::AtomicBool>,
}

impl WorkerPool {
    pub async fn active_infos(&self) -> Vec<ActiveWorkerInfo> {
        let guard = self.workers.lock().await;
        guard
            .values()
            .map(|w| {
                let (rss, pss) = read_proc_mem(w.pid());
                ActiveWorkerInfo {
                    model_id: w.model_id.clone(),
                    engine_id: w.engine_id.clone(),
                    pid: Some(w.pid()),
                    state: w.state.clone(),
                    device: w.device.clone(),
                    rss_mb: (rss as f64 / 1_048_576.0 * 100.0).round() / 100.0,
                    pss_mb: (pss as f64 / 1_048_576.0 * 100.0).round() / 100.0,
                    load_time_ms: w.load_time_ms,
                    last_gen_ms: w.last_gen_ms,
                    idle_secs: w.last_used.elapsed().as_secs(),
                }
            })
            .collect()
    }

    pub async fn loaded_states(&self) -> HashMap<String, String> {
        self.workers
            .lock()
            .await
            .iter()
            .map(|(k, v)| (k.clone(), v.state.clone()))
            .collect()
    }

    pub async fn is_loaded(&self, model_id: &str) -> bool {
        self.workers.lock().await.contains_key(model_id)
    }

    pub async fn active_job_count(&self, model_id: &str) -> usize {
        self.workers
            .lock()
            .await
            .get(model_id)
            .map(|w| if w.state == "running" { 1 } else { 0 })
            .unwrap_or(0)
    }

    pub async fn ensure_loaded(
        &self,
        storage_root: &Path,
        model_id: &str,
        engine_id: &str,
        model_dir: &Path,
        requested_device: &str,
        memory_policy: &str,
        idle_timeout_secs: u64,
    ) -> AppResult<Value> {
        let _operation = self.operation.lock().await;
        let mut evicted = Vec::new();
        {
            let mut guard = self.workers.lock().await;
            if let Some(existing) = guard.get_mut(model_id) {
                existing.last_used = Instant::now();
                return Ok(json!({
                    "ok": true,
                    "alreadyLoaded": true,
                    "device": existing.device,
                    "loadTimeMs": existing.load_time_ms,
                }));
            }
            // Respect max loaded models policy
            let max_loaded = match memory_policy {
                "low_memory" => 1usize,
                "balanced" => 2usize,
                _ => 4usize,
            };
            while guard.len() >= max_loaded {
                let oldest_idle = guard
                    .iter()
                    .filter(|(_, w)| w.state != "running")
                    .min_by_key(|(_, w)| w.last_used)
                    .map(|(k, _)| k.clone());
                if let Some(evict_id) = oldest_idle {
                    if let Some(old_w) = guard.remove(&evict_id) {
                        evicted.push(old_w);
                    }
                } else {
                    break;
                }
            }
        }

        for worker in evicted {
            worker.shutdown().await;
        }

        let (script, rt_name) = match engine_id {
            "zerotts" => (ZEROTTS_WORKER_PY, "zerotts"),
            "faster_whisper" => (WHISPER_WORKER_PY, "faster_whisper"),
            other => {
                return Err(AppError::Unavailable(format!(
                    "No managed Python worker implemented for engine '{other}'."
                )));
            }
        };
        let python = crate::platform::venv_python_path(&storage_root.join("runtimes").join(rt_name));
        if !python.is_file() {
            return Err(AppError::Unavailable(format!(
                "Isolated runtime '{rt_name}' is not installed at {}. Download/install it via Model Manager.",
                python.display()
            )));
        }
        let model_dir_owned = model_dir.to_path_buf();
        let req_dev = requested_device.to_string();
        let mid = model_id.to_string();
        let eid = engine_id.to_string();

        let (mut worker, resp) = async {
            let mut cmd = Command::new(&python);
            cmd.args(["-u", "-c", script])
                .env("PYTHONDONTWRITEBYTECODE", "1")
                .env("HF_HUB_OFFLINE", "1")
                .env("TRANSFORMERS_OFFLINE", "1")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true);
            crate::platform::configure_bg_tokio_command(&mut cmd);
            let mut child = cmd
                .spawn()
                .map_err(|e| AppError::Process(format!("Failed to spawn {eid} worker: {e}")))?;
            let stdin = child.stdin.take().ok_or_else(|| AppError::Process("Missing worker stdin".into()))?;
            let stdout = BufReader::new(child.stdout.take().ok_or_else(|| AppError::Process("Missing worker stdout".into()))?);
            let mut worker = ManagedWorker {
                model_id: mid,
                engine_id: eid,
                device: req_dev.clone(),
                state: "loading".into(),
                load_time_ms: 0,
                last_gen_ms: None,
                last_used: Instant::now(),
                child,
                stdin,
                stdout,
            };
            let resp = match worker.send_rpc(&json!({
                "cmd": "load",
                "model_dir": model_dir_owned.to_string_lossy(),
                "device": req_dev,
            })).await {
                Ok(resp) => resp,
                Err(error) => {
                    worker.shutdown().await;
                    return Err(error);
                }
            };
            if resp.get("ok").and_then(|v| v.as_bool()) != Some(true) {
                worker.shutdown().await;
                let err = resp
                    .get("error")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Model load failed");
                let can_fb = resp.get("can_fallback_cpu").and_then(|v| v.as_bool()).unwrap_or(false);
                let suffix = if can_fb { " (canFallbackCpu=true)" } else { "" };
                return Err(AppError::Process(format!("{err}{suffix}")));
            }
            worker.device = resp.get("device_used").and_then(|v| v.as_str()).unwrap_or("cpu").into();
            worker.load_time_ms = resp.get("load_time_ms").and_then(|v| v.as_u64()).unwrap_or(0);
            worker.state = "ready".into();
            worker.last_used = Instant::now();
            Ok((worker, resp))
        }.await?;

        let load_info = resp.clone();
        worker.last_used = Instant::now();
        self.workers.lock().await.insert(model_id.to_string(), worker);

        if memory_policy != "keep_warm" {
            self.start_reaper_if_needed(idle_timeout_secs.max(10));
        }
        Ok(load_info)
    }

    pub async fn call_model(&self, model_id: &str, payload: Value) -> AppResult<Value> {
        let _operation = self.operation.lock().await;
        let mut worker = self
            .workers
            .lock()
            .await
            .remove(model_id)
            .ok_or_else(|| AppError::Unavailable(format!("Model '{model_id}' is not loaded")))?;
        worker.state = "running".into();
        let t0 = Instant::now();
        let val = match worker.send_rpc(&payload).await {
            Ok(val) => val,
            Err(error) => {
                worker.shutdown().await;
                return Err(error);
            }
        };
        worker.last_gen_ms = Some(t0.elapsed().as_millis() as u64);
        worker.state = "idle".into();
        worker.last_used = Instant::now();
        self.workers.lock().await.insert(model_id.to_string(), worker);
        if val.get("ok").and_then(|v| v.as_bool()) != Some(true) {
            return Err(AppError::Process(
                val.get("error")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Worker operation failed")
                    .into(),
            ));
        }
        Ok(val)
    }

    pub async fn unload_model(&self, model_id: &str) -> bool {
        let _operation = self.operation.lock().await;
        let worker = self.workers.lock().await.remove(model_id);
        if let Some(worker) = worker {
            worker.shutdown().await;
            true
        } else {
            false
        }
    }

    pub async fn shutdown_all(&self) {
        let drained = std::mem::take(&mut *self.workers.lock().await);
        for worker in drained.into_values() {
            worker.shutdown().await;
        }
    }

    fn start_reaper_if_needed(&self, idle_timeout_secs: u64) {
        if self
            .reaper_active
            .swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            return;
        }
        let workers = Arc::clone(&self.workers);
        let flag = Arc::clone(&self.reaper_active);
        let operation = Arc::clone(&self.operation);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(5)).await;
                // call_model temporarily removes its worker while RPC is in flight.
                // Do not mistake that interval for an empty pool and stop reaping.
                let Ok(_guard) = operation.try_lock() else { continue };
                let mut expired = Vec::new();
                let is_empty = {
                    let mut guard = workers.lock().await;
                    let keys: Vec<String> = guard
                        .iter()
                        .filter(|(_, w)| {
                            w.state != "running"
                                && w.last_used.elapsed() >= Duration::from_secs(idle_timeout_secs)
                        })
                        .map(|(k, _)| k.clone())
                        .collect();
                    for k in keys {
                        if let Some(w) = guard.remove(&k) {
                            expired.push(w);
                        }
                    }
                    let empty = guard.is_empty();
                    if empty {
                        flag.store(false, std::sync::atomic::Ordering::SeqCst);
                    }
                    empty
                };
                for worker in expired {
                    worker.shutdown().await;
                }
                if is_empty {
                    break;
                }
            }
        });
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    async fn fixture(pool: &WorkerPool) -> u32 {
        let mut child = Command::new("python3")
            .args(["-u", "-c", "import time; input(); print('bad rpc'); time.sleep(30)"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn().unwrap();
        let pid = child.id().unwrap();
        let worker = ManagedWorker {
            model_id: "fixture".into(),
            engine_id: "zerotts".into(),
            device: "cpu".into(),
            state: "idle".into(),
            load_time_ms: 0,
            last_gen_ms: None,
            last_used: Instant::now(),
            stdin: child.stdin.take().unwrap(),
            stdout: BufReader::new(child.stdout.take().unwrap()),
            child,
        };
        pool.workers.lock().await.insert("fixture".into(), worker);
        pid
    }

    #[tokio::test]
    async fn reaper_waits_for_inflight_operation_then_reaps_idle_worker() {
        let pool = WorkerPool::default();
        let pid = fixture(&pool).await;
        let busy = pool.operation.lock().await;
        pool.start_reaper_if_needed(0);
        tokio::time::sleep(Duration::from_millis(5200)).await;
        assert!(pool.is_loaded("fixture").await);
        drop(busy);
        tokio::time::timeout(Duration::from_secs(7), async {
            while crate::platform::process_exists(pid) {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }).await.unwrap();
        assert!(!pool.is_loaded("fixture").await);
    }

    #[tokio::test]
    async fn broken_rpc_reaps_worker_before_returning() {
        let pool = WorkerPool::default();
        let pid = fixture(&pool).await;
        let result = pool.call_model("fixture", json!({"cmd": "synthesize"})).await;
        assert!(result.is_err());
        assert!(!pool.is_loaded("fixture").await);
        assert!(!crate::platform::process_exists(pid));
    }
}
