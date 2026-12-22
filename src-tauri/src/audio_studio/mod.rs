//! Universal Audio Studio Manager — single lazy coordinator for models, hardware,
//! storage, workers, voice library, STT, audio editing, dubbing, and AI agent tools.
//! Zero models are loaded and zero workers are spawned at application launch.
pub mod agent_bridge;
pub mod catalog;
pub mod custom_engines;
pub mod editor;
pub mod hardware;
pub mod model_manager;
pub mod storage;
pub mod stt;
pub mod types;
pub mod workers;

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::paths::AppPaths;
use model_manager::{DownloadControlState, DownloadTracker};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
use types::{AudioCatalogModel, HardwareStatus, ModelDownloadProgress, StorageBreakdown};
use workers::WorkerPool;

#[derive(Clone)]
pub struct AudioStudioManager {
    pub workers: Arc<WorkerPool>,
    pub downloads: Arc<DownloadTracker>,
    accel_cache: Arc<Mutex<Option<(Instant, PathBuf, hardware::StaticAcceleratorProbe)>>>,
}

impl Default for AudioStudioManager {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioStudioManager {
    pub fn new() -> Self {
        Self {
            workers: Arc::new(WorkerPool::default()),
            downloads: Arc::new(DownloadTracker::default()),
            accel_cache: Arc::new(Mutex::new(None)),
        }
    }

    pub async fn invalidate_hardware_cache(&self) {
        *self.accel_cache.lock().await = None;
    }

    pub fn memory_policy(&self, db: &Database) -> (String, u64) {
        let policy = db
            .get_audio_setting("memory_policy")
            .ok()
            .flatten()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_else(|| "balanced".into());
        let timeout = db
            .get_audio_setting("idle_timeout_secs")
            .ok()
            .flatten()
            .and_then(|v| v.as_u64())
            .unwrap_or_else(|| match policy.as_str() {
                "low_memory" => 15,
                "keep_warm" => 3600,
                _ => 180,
            });
        (policy, timeout)
    }

    pub async fn hardware_status(&self, paths: &AppPaths, db: &Database) -> HardwareStatus {
        self.hardware_status_with_refresh(paths, db, false).await
    }

    pub async fn hardware_status_with_refresh(
        &self,
        paths: &AppPaths,
        db: &Database,
        force_refresh: bool,
    ) -> HardwareStatus {
        let root = storage::resolve_audio_storage_root(paths, db);
        let (policy, timeout) = self.memory_policy(db);
        let active = self.workers.active_infos().await;
        let ttl = Duration::from_secs(15);
        let accel = {
            let mut guard = self.accel_cache.lock().await;
            let hit = (!force_refresh)
                .then(|| {
                    guard.as_ref().and_then(|(at, cached_root, probe)| {
                        (cached_root == &root && at.elapsed() < ttl).then(|| probe.clone())
                    })
                })
                .flatten();
            if let Some(p) = hit {
                p
            } else {
                let root_clone = root.clone();
                let probed = tokio::task::spawn_blocking(move || {
                    hardware::probe_static_accelerators(&root_clone)
                })
                .await
                .unwrap_or_else(|_| hardware::probe_static_accelerators(&root));
                *guard = Some((Instant::now(), root.clone(), probed.clone()));
                probed
            }
        };
        hardware::compose_hardware_status(&accel, active, &policy, timeout)
    }

    pub async fn list_catalog(&self, paths: &AppPaths, db: &Database) -> Vec<AudioCatalogModel> {
        let root = storage::resolve_audio_storage_root(paths, db);
        let hw = self.hardware_status(paths, db).await;
        let loaded = self.workers.loaded_states().await;
        let dl_states = self.downloads.states.lock().await.clone();
        catalog::build_merged_catalog(db, &root, &hw, &loaded, &dl_states)
    }

    pub fn storage_breakdown(&self, paths: &AppPaths, db: &Database) -> StorageBreakdown {
        storage::get_storage_breakdown(paths, db)
    }

    pub async fn start_download<F>(
        &self,
        paths: Arc<AppPaths>,
        db: Arc<Database>,
        model_id: String,
        install_runtime: bool,
        workspace_id: String,
        emit: F,
    ) -> AppResult<crate::db::models::AudioModelRecord>
    where
        F: Fn(ModelDownloadProgress) + Send + Sync + 'static,
    {
        let (tx, rx) = tokio::sync::watch::channel(DownloadControlState {
            status: "downloading".into(),
            error: None,
            paused: false,
            cancelled: false,
        });
        self.downloads.controls.lock().await.insert(model_id.clone(), tx);
        let res = model_manager::download_model_task(
            paths,
            db,
            Arc::clone(&self.downloads),
            model_id,
            install_runtime,
            workspace_id,
            rx,
            emit,
        )
        .await;
        self.invalidate_hardware_cache().await;
        res
    }

    pub async fn pause_download(&self, model_id: &str) -> bool {
        if let Some(tx) = self.downloads.controls.lock().await.get(model_id) {
            return tx
                .send(DownloadControlState {
                    status: "paused".into(),
                    error: None,
                    paused: true,
                    cancelled: false,
                })
                .is_ok();
        }
        false
    }

    pub async fn resume_download(&self, model_id: &str) -> bool {
        if let Some(tx) = self.downloads.controls.lock().await.get(model_id) {
            return tx
                .send(DownloadControlState {
                    status: "downloading".into(),
                    error: None,
                    paused: false,
                    cancelled: false,
                })
                .is_ok();
        }
        false
    }

    pub async fn cancel_download(&self, model_id: &str) -> bool {
        if let Some(tx) = self.downloads.controls.lock().await.get(model_id) {
            return tx
                .send(DownloadControlState {
                    status: "cancelled".into(),
                    error: None,
                    paused: false,
                    cancelled: true,
                })
                .is_ok();
        }
        false
    }

    pub async fn load_model(
        &self,
        paths: &AppPaths,
        db: &Database,
        model_id: &str,
        device: Option<&str>,
    ) -> AppResult<serde_json::Value> {
        let record = db
            .get_audio_model(model_id)?
            .ok_or_else(|| AppError::NotFound(format!("Model '{model_id}' is not installed. Download it first.")))?;
        let root = storage::resolve_audio_storage_root(paths, db);
        let (policy, timeout) = self.memory_policy(db);
        let default_dev = db
            .get_audio_setting("default_device")
            .ok()
            .flatten()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_else(|| "auto".into());
        let dev = device.unwrap_or(&default_dev);
        let info = self
            .workers
            .ensure_loaded(
                &root,
                model_id,
                &record.engine_id,
                &PathBuf::from(&record.install_path),
                dev,
                &policy,
                timeout,
            )
            .await?;
        let _ = db.touch_audio_model_used(model_id);
        Ok(info)
    }

    pub async fn unload_model(&self, model_id: &str) -> bool {
        self.workers.unload_model(model_id).await
    }

    pub async fn delete_model_safe(
        &self,
        paths: &AppPaths,
        db: &Database,
        model_id: &str,
        workspace_id: Option<&str>,
        delete_external_files: bool,
        cancel_active_jobs: bool,
    ) -> AppResult<types::ModelDeleteResult> {
        let active = self.workers.active_job_count(model_id).await;
        if active > 0 && !cancel_active_jobs {
            return Err(AppError::Conflict(format!(
                "Model '{model_id}' has {active} active job(s). Wait for completion or confirm cancellation."
            )));
        }
        // Only unload/stop worker if deleting the last reference (or no workspace scoped)
        let should_unload = match workspace_id {
            None => true,
            Some(ws) => {
                let refs = db.list_audio_model_refs(model_id).unwrap_or_default();
                refs.iter().filter(|r| r.as_str() != ws).count() == 0
            }
        };
        if should_unload && self.workers.is_loaded(model_id).await {
            self.workers.unload_model(model_id).await;
        }
        let res = model_manager::delete_model_from_disk(paths, db, model_id, workspace_id, delete_external_files);
        self.invalidate_hardware_cache().await;
        res
    }

    pub async fn shutdown_all(&self) {
        let ctrls = self.downloads.controls.lock().await;
        for (_, tx) in ctrls.iter() {
            let _ = tx.send(DownloadControlState {
                status: "cancelled".into(),
                error: None,
                paused: false,
                cancelled: true,
            });
        }
        drop(ctrls);
        self.workers.shutdown_all().await;
    }
}
