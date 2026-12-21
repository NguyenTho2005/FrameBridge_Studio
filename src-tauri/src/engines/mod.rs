pub mod custom;
pub mod hyperframes;
pub mod media_probe;
pub mod raea;

use crate::agents::runner::kill_process_group;
use crate::db::models::RenderJobRecord;
use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::paths::{build_enriched_path, validate_existing_dir};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{watch, Mutex};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub id: String,
    pub display_name: String,
    pub installed: bool,
    pub cli_path: Option<String>,
    pub version: Option<String>,
    pub studio_gui_path: Option<String>,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompositionInfo {
    pub engine_id: String,
    pub entry_file: Option<String>,
    pub composition_id: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration_secs: f64,
    pub live_preview_url: Option<String>,
    pub latest_output_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationReport {
    pub valid: bool,
    pub checks: Vec<String>,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderStreamEvent {
    pub job_id: String,
    pub project_id: String,
    pub status: String, // "running" | "completed" | "failed" | "cancelled"
    pub log_line: Option<String>,
    pub output_path: Option<String>,
    pub error: Option<String>,
}

pub trait VideoEngineAdapter: Send + Sync {
    fn id(&self) -> &str;
    fn display_name(&self) -> &str;
    fn detect(&self) -> EngineStatus;
    fn init_project(&self, project_dir: &Path, template_id: &str) -> AppResult<()>;
    fn inspect_composition(&self, project_dir: &Path) -> AppResult<CompositionInfo>;
    fn validate_project(&self, project_dir: &Path) -> AppResult<ValidationReport>;
    fn build_render_command(
        &self,
        project_dir: &Path,
        quality: &str,
        output_path: &Path,
    ) -> AppResult<(PathBuf, Vec<String>)>;
}

pub struct EngineRegistry {
    adapters: Vec<Arc<dyn VideoEngineAdapter>>,
}

impl EngineRegistry {
    pub fn load(custom_engines_dir: &Path) -> Self {
        let mut adapters: Vec<Arc<dyn VideoEngineAdapter>> = vec![
            Arc::new(hyperframes::HyperFramesAdapter),
            Arc::new(raea::RaeaAdapter),
        ];
        for custom in custom::load_custom_adapters(custom_engines_dir) {
            adapters.push(Arc::new(custom));
        }
        Self { adapters }
    }

    pub fn list_statuses(&self) -> Vec<EngineStatus> {
        self.adapters.iter().map(|a| a.detect()).collect()
    }

    pub fn get(&self, id: &str) -> Option<Arc<dyn VideoEngineAdapter>> {
        self.adapters.iter().find(|a| a.id() == id).cloned()
    }
}

#[derive(Default)]
pub struct RenderManager {
    jobs: Mutex<HashMap<String, watch::Sender<bool>>>,
}

struct RenderStaging(PathBuf);

impl Drop for RenderStaging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct PreparedRender {
    job: RenderJobRecord,
    root: PathBuf,
    bin: PathBuf,
    args: Vec<String>,
    staging: RenderStaging,
    staged_output: PathBuf,
    output: PathBuf,
    cancel: watch::Receiver<bool>,
}

impl RenderManager {
    pub async fn cancel(&self, job_id: &str) -> bool {
        self.jobs
            .lock()
            .await
            .get(job_id)
            .is_some_and(|cancel| cancel.send(true).is_ok())
    }

    /// Signal every active render to stop (used during application shutdown).
    pub async fn cancel_all(&self) {
        let mut jobs = self.jobs.lock().await;
        for (_, cancel) in jobs.drain() {
            let _ = cancel.send(true);
        }
    }

    pub async fn start_render<F>(
        self: &Arc<Self>,
        adapter: Arc<dyn VideoEngineAdapter>,
        db: Arc<Database>,
        project_id: String,
        project_dir: PathBuf,
        quality: String,
        emit: F,
    ) -> AppResult<RenderJobRecord>
    where
        F: Fn(RenderStreamEvent) + Send + Sync + 'static,
    {
        let prepared = self
            .prepare_render(adapter, &db, project_id, project_dir, quality)
            .await?;
        let job = prepared.job.clone();
        let manager = self.clone();
        tokio::spawn(async move {
            let _ = manager.execute_render(db, prepared, emit).await;
        });
        Ok(job)
    }

    async fn prepare_render(
        &self,
        adapter: Arc<dyn VideoEngineAdapter>,
        db: &Database,
        project_id: String,
        project_dir: PathBuf,
        quality: String,
    ) -> AppResult<PreparedRender> {
        let root = validate_existing_dir(&project_dir)?;
        let out_dir = root.join("out");
        fs::create_dir_all(&out_dir)?;
        let out_dir = validate_existing_dir(&out_dir)?;
        if !out_dir.starts_with(&root) {
            return Err(AppError::PermissionDenied(
                "Render output directory is outside the project".into(),
            ));
        }
        let id = uuid::Uuid::new_v4().to_string();
        let label = if quality == "final" { "final" } else { "draft" };
        let output = out_dir.join(format!(
            "{label}_{}_{id}.mp4",
            Utc::now().format("%Y%m%d_%H%M%S")
        ));
        let staging_dir = out_dir.join(format!(".render-{id}"));
        fs::create_dir(&staging_dir)?;
        let staging = RenderStaging(staging_dir);
        let staged_output = staging.0.join("video.mp4");
        let (bin, args) = adapter.build_render_command(&root, &quality, &staged_output)?;
        let entry_file = adapter
            .inspect_composition(&root)
            .ok()
            .and_then(|comp| comp.entry_file);
        let job = RenderJobRecord {
            id: id.clone(),
            project_id,
            engine_id: adapter.id().to_string(),
            quality,
            entry_file,
            output_path: None,
            status: "running".into(),
            error: None,
            started_at: Utc::now().to_rfc3339(),
            finished_at: None,
        };
        db.upsert_render_job(&job)?;
        let _ = crate::studio_review::sources::register_render_start(
            db,
            &job.project_id,
            &job.engine_id,
            &job.quality,
            &job.id,
            &root,
        );
        let (cancel_tx, cancel) = watch::channel(false);
        self.jobs.lock().await.insert(id, cancel_tx);
        Ok(PreparedRender {
            job,
            root,
            bin,
            args,
            staging,
            staged_output,
            output,
            cancel,
        })
    }

    async fn execute_render<F>(
        &self,
        db: Arc<Database>,
        prepared: PreparedRender,
        emit: F,
    ) -> AppResult<RenderJobRecord>
    where
        F: Fn(RenderStreamEvent) + Send + Sync + 'static,
    {
        let PreparedRender {
            mut job,
            root,
            bin,
            args,
            staging: _staging,
            staged_output,
            output,
            cancel: mut cancel_rx,
        } = prepared;
        let job_id = job.id.clone();
        let project_id = job.project_id.clone();

        emit(RenderStreamEvent {
            job_id: job_id.clone(),
            project_id: project_id.clone(),
            status: "running".into(),
            log_line: Some(format!("Running {} {}", bin.display(), args.join(" "))),
            output_path: None,
            error: None,
        });

        let mut cmd = Command::new(&bin);
        cmd.args(&args)
            .current_dir(&root)
            .env("PWD", &root)
            .env("PATH", build_enriched_path())
            .kill_on_drop(true)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        #[cfg(unix)]
        unsafe {
            cmd.pre_exec(|| {
                libc::setpgid(0, 0);
                Ok(())
            });
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                self.jobs.lock().await.remove(&job_id);
                let msg = format!("Failed to start render binary '{}': {e}", bin.display());
                job.status = "failed".into();
                job.error = Some(msg.clone());
                job.finished_at = Some(Utc::now().to_rfc3339());
                let _ = db.upsert_render_job(&job);
                let _ = crate::studio_review::sources::update_render_artifact_status(&db, &job);
                emit(RenderStreamEvent {
                    job_id,
                    project_id,
                    status: "failed".into(),
                    log_line: None,
                    output_path: None,
                    error: Some(msg.clone()),
                });
                return Err(AppError::Process(msg));
            }
        };

        let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(128);
        if let Some(stdout) = child.stdout.take() {
            let tx_out = tx.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    if tx_out.send(line).await.is_err() {
                        break;
                    }
                }
            });
        }
        if let Some(stderr) = child.stderr.take() {
            let tx_err = tx.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    if tx_err.send(line).await.is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);

        let mut cancelled = false;
        let mut last_lines: Vec<String> = Vec::new();
        let exit_status = loop {
            tokio::select! {
                _ = cancel_rx.changed() => {
                    if *cancel_rx.borrow() {
                        cancelled = true;
                        if let Some(pid) = child.id() {
                            kill_process_group(pid);
                        }
                        let _ = child.kill().await;
                        break child.wait().await.ok();
                    }
                }
                maybe_line = rx.recv() => {
                    match maybe_line {
                        Some(line) => {
                            last_lines.push(line.clone());
                            if last_lines.len() > 25 {
                                last_lines.remove(0);
                            }
                            emit(RenderStreamEvent {
                                job_id: job_id.clone(),
                                project_id: project_id.clone(),
                                status: "running".into(),
                                log_line: Some(line),
                                output_path: None,
                                error: None,
                            });
                        }
                        None => {
                            tokio::select! {
                                status = child.wait() => break status.ok(),
                                _ = cancel_rx.changed() => {
                                    cancelled = true;
                                    if let Some(pid) = child.id() { kill_process_group(pid); }
                                    let _ = child.kill().await;
                                    break child.wait().await.ok();
                                }
                            }
                        }
                    }
                }
            }
        };

        self.jobs.lock().await.remove(&job_id);
        job.finished_at = Some(Utc::now().to_rfc3339());

        let exit_ok = exit_status.map(|s| s.success()).unwrap_or(false);
        if cancelled || *cancel_rx.borrow() {
            job.status = "cancelled".into();
            job.error = Some("Render cancelled by user".into());
        } else if exit_ok {
            let published = tokio::task::spawn_blocking(move || {
                let media = media_probe::probe_media(&staged_output)?;
                if media.video_codec.is_none()
                    || !media.duration_secs.is_finite()
                    || media.duration_secs <= 0.0
                {
                    return Err(AppError::Validation(
                        "Renderer produced no playable video stream".into(),
                    ));
                }
                let manifest = staged_output.with_file_name("render.json");
                if manifest.is_file() {
                    fs::rename(&manifest, output.with_file_name("render.json"))?;
                }
                fs::rename(&staged_output, &output)?;
                Ok(output)
            })
            .await;
            match published {
                Ok(Ok(path)) => {
                    job.status = "completed".into();
                    job.output_path = Some(path.to_string_lossy().into_owned());
                }
                Ok(Err(err)) => {
                    job.status = "failed".into();
                    job.error = Some(format!("Render output could not be verified: {err}"));
                }
                Err(err) => {
                    job.status = "failed".into();
                    job.error = Some(format!("Render output verification failed: {err}"));
                }
            }
        } else {
            job.status = "failed".into();
            job.error = Some(format!(
                "Render failed: {}",
                if last_lines.is_empty() {
                    "non-zero exit".into()
                } else {
                    last_lines.join("\n")
                }
            ));
        }

        db.upsert_render_job(&job)?;
        let _ = crate::studio_review::sources::update_render_artifact_status(&db, &job);
        emit(RenderStreamEvent {
            job_id: job.id.clone(),
            project_id,
            status: job.status.clone(),
            log_line: None,
            output_path: if job.status == "completed" {
                job.output_path.clone()
            } else {
                None
            },
            error: job.error.clone(),
        });

        Ok(job)
    }
}

fn validation_details(result: &crate::agents::discovery::QuickOutput) -> String {
    [&result.stderr, &result.stdout]
        .into_iter()
        .flat_map(|stream| stream.lines().filter(|line| !line.trim().is_empty()))
        .take(12)
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn find_latest_rendered_video(project_dir: &Path) -> Option<PathBuf> {
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for sub in ["out", "dist", "renders", "."] {
        let dir = project_dir.join(sub);
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let p = entry.path();
            if p.is_file() {
                if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                    if matches!(ext.to_ascii_lowercase().as_str(), "mp4" | "webm" | "mov") {
                        if let Ok(mtime) = fs::metadata(&p).and_then(|m| m.modified()) {
                            if best.as_ref().map(|(t, _)| mtime > *t).unwrap_or(true) {
                                best = Some((mtime, p));
                            }
                        }
                    }
                }
            }
        }
    }
    best.map(|(_, p)| p)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cancel_all_signals_active_render_jobs() {
        let manager = RenderManager::default();
        let (tx, mut rx) = watch::channel(false);
        manager.jobs.lock().await.insert("render-1".into(), tx);
        manager.cancel_all().await;
        assert!(rx.changed().await.is_ok());
        assert!(*rx.borrow());
        assert!(manager.jobs.lock().await.is_empty());
    }
}
