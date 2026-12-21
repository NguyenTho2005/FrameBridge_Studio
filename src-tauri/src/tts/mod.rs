//! Universal TTS Manager — lazy, bounded, content-cached, cancellable synthesis orchestration.
//! Zero models are loaded at app launch. No idle background polling.
pub mod adapters;
pub mod audio_validate;
pub mod discovery;
pub mod sub_to_voice;
pub mod tools;
pub mod types;

use crate::error::{AppError, AppResult};
use crate::paths::{resolve_executable, SecretStore};
use chrono::Utc;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use tokio::sync::{watch, Mutex, Semaphore};
use types::{
    TtsCapabilities, TtsConnectionTestResult, TtsDiscoveredProvider, TtsJobStatus,
    TtsProgressEvent, TtsProviderConfig, TtsSynthesisRequest, TtsSynthesisResult, TtsVoice,
};

#[derive(Clone)]
pub struct TtsManager {
    cache_dir: PathBuf,
    workers: Arc<Semaphore>,
    jobs: Arc<Mutex<HashMap<String, TtsJobStatus>>>,
    cancels: Arc<Mutex<HashMap<String, watch::Sender<bool>>>>,
    services: Arc<Mutex<HashMap<String, Child>>>,
}

impl TtsManager {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            cache_dir: data_dir.join("tts-cache"),
            workers: Arc::new(Semaphore::new(2)),
            jobs: Arc::new(Mutex::new(HashMap::new())),
            cancels: Arc::new(Mutex::new(HashMap::new())),
            services: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    pub fn discover(&self, config_dir: &Path) -> Vec<TtsDiscoveredProvider> {
        discovery::discover_local_providers(config_dir)
    }

    pub async fn test_connection(
        &self,
        cfg: &TtsProviderConfig,
        secrets: &SecretStore,
    ) -> TtsConnectionTestResult {
        adapters::test_connection(cfg, secrets).await
    }

    pub async fn capabilities(
        &self,
        cfg: &TtsProviderConfig,
        secrets: &SecretStore,
    ) -> TtsCapabilities {
        adapters::probe_capabilities(cfg, secrets).await
    }

    pub async fn list_voices(
        &self,
        cfg: &TtsProviderConfig,
        secrets: &SecretStore,
    ) -> AppResult<Vec<TtsVoice>> {
        adapters::list_voices(cfg, secrets).await
    }

    pub async fn get_job_status(&self, job_id: &str) -> Option<TtsJobStatus> {
        self.jobs.lock().await.get(job_id).cloned()
    }

    pub async fn list_jobs(&self) -> Vec<TtsJobStatus> {
        self.jobs.lock().await.values().cloned().collect()
    }

    pub async fn register_job(&self, job_id: String, total_segments: usize) -> watch::Receiver<bool> {
        let (tx, rx) = watch::channel(false);
        self.cancels.lock().await.insert(job_id.clone(), tx);
        self.jobs.lock().await.insert(
            job_id.clone(),
            TtsJobStatus {
                job_id,
                status: "running".into(),
                progress: 0.0,
                completed_segments: 0,
                total_segments,
                message: "Starting synthesis...".into(),
                error: None,
                output_path: None,
                updated_at: Utc::now().to_rfc3339(),
            },
        );
        rx
    }

    pub async fn update_job(
        &self,
        job_id: &str,
        status: &str,
        progress: f64,
        completed: usize,
        total: usize,
        message: String,
        error: Option<String>,
        output_path: Option<String>,
    ) -> TtsProgressEvent {
        let entry = TtsJobStatus {
            job_id: job_id.into(),
            status: status.into(),
            progress: progress.clamp(0.0, 1.0),
            completed_segments: completed,
            total_segments: total,
            message: message.clone(),
            error,
            output_path,
            updated_at: Utc::now().to_rfc3339(),
        };
        self.jobs.lock().await.insert(job_id.into(), entry);
        TtsProgressEvent {
            job_id: job_id.into(),
            status: status.into(),
            progress: progress.clamp(0.0, 1.0),
            completed_segments: completed,
            total_segments: total,
            message,
        }
    }

    pub async fn finish_cancel_handle(&self, job_id: &str) {
        self.cancels.lock().await.remove(job_id);
    }

    pub async fn cancel_job(&self, job_id: &str) -> bool {
        let sent = self
            .cancels
            .lock()
            .await
            .get(job_id)
            .is_some_and(|tx| tx.send(true).is_ok());
        if sent {
            let _ = self
                .update_job(job_id, "cancelled", 0.0, 0, 0, "Cancelled by user".into(), Some("Cancelled".into()), None)
                .await;
        }
        sent
    }

    pub async fn cancel_all(&self) {
        let cancels = self.cancels.lock().await;
        for (_, tx) in cancels.iter() {
            let _ = tx.send(true);
        }
    }

    pub fn cache_key(
        provider_id: &str,
        voice: &str,
        language: &str,
        text: &str,
        speed: f64,
        pitch: f64,
        volume: f64,
        format: &str,
    ) -> String {
        let mut h = Sha256::new();
        for part in [
            provider_id,
            voice,
            language,
            text.trim(),
            &format!("{speed:.3}"),
            &format!("{pitch:.2}"),
            &format!("{volume:.3}"),
            format,
        ] {
            h.update(part.as_bytes());
            h.update([0u8]);
        }
        hex::encode(h.finalize())
    }

    pub async fn synthesize(
        &self,
        cfg: &TtsProviderConfig,
        secrets: &SecretStore,
        req: &TtsSynthesisRequest,
        job_id_override: Option<String>,
        existing_cancel: Option<watch::Receiver<bool>>,
    ) -> AppResult<TtsSynthesisResult> {
        let voice = req
            .voice_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or(cfg.default_voice.as_deref())
            .unwrap_or("")
            .trim()
            .to_string();
        let language = req
            .language
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&cfg.default_language)
            .to_string();
        let speed = req.speed.unwrap_or(1.0).clamp(0.5, 2.0);
        let pitch = req.pitch.unwrap_or(0.0).clamp(-100.0, 100.0);
        let volume = req.volume.unwrap_or(1.0).clamp(0.0, 2.0);
        let format = req
            .output_format
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&cfg.output_format)
            .to_ascii_lowercase();

        if req.text.trim().is_empty() {
            return Err(AppError::Validation("Narration text cannot be empty".into()));
        }

        let job_id = job_id_override.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let owns_cancel = existing_cancel.is_none();
        let mut cancel_rx = match existing_cancel {
            Some(rx) => rx,
            None => self.register_job(job_id.clone(), 1).await,
        };

        fs::create_dir_all(&self.cache_dir)?;
        let key = Self::cache_key(&cfg.id, &voice, &language, &req.text, speed, pitch, volume, &format);
        let cached_audio = self.cache_dir.join(format!("{key}.{format}"));
        let cached_meta = self.cache_dir.join(format!("{key}.json"));

        if !req.bypass_cache && cached_audio.is_file() {
            let quality = audio_validate::validate_audio_file(&cached_audio);
            if quality.ok {
                let (words, timing_source) = fs::read_to_string(&cached_meta)
                    .ok()
                    .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                    .map(|j| {
                        let w: Vec<types::TtsWordTiming> = j
                            .get("words")
                            .and_then(|v| serde_json::from_value(v.clone()).ok())
                            .unwrap_or_default();
                        let ts = j
                            .get("timingSource")
                            .and_then(|v| v.as_str())
                            .unwrap_or("none")
                            .to_string();
                        (w, ts)
                    })
                    .unwrap_or_default();
                let final_path = copy_if_requested(&cached_audio, req.output_path.as_deref())?;
                let dur_ms = (quality.duration_secs * 1000.0).round() as i64;
                if owns_cancel {
                    let _ = self
                        .update_job(&job_id, "completed", 1.0, 1, 1, "Loaded from cache".into(), None, Some(final_path.clone()))
                        .await;
                    self.finish_cancel_handle(&job_id).await;
                }
                return Ok(TtsSynthesisResult {
                    job_id,
                    provider_id: cfg.id.clone(),
                    provider_name: cfg.name.clone(),
                    voice_id: voice,
                    audio_path: final_path,
                    format,
                    duration_ms: dur_ms,
                    cached: true,
                    timing_source,
                    words,
                    quality,
                });
            }
        }

        let _permit = self
            .workers
            .acquire()
            .await
            .map_err(|_| AppError::Internal("TTS worker semaphore closed".into()))?;

        let raw = adapters::synthesize(
            cfg,
            secrets,
            &req.text,
            &voice,
            &language,
            speed,
            pitch,
            volume,
            &format,
            &cached_audio,
            &mut cancel_rx,
        )
        .await;

        let raw = match raw {
            Ok(out) => out,
            Err(e) => {
                if owns_cancel {
                    let status = if *cancel_rx.borrow() { "cancelled" } else { "failed" };
                    let _ = self
                        .update_job(&job_id, status, 0.0, 0, 1, e.to_string(), Some(e.to_string()), None)
                        .await;
                    self.finish_cancel_handle(&job_id).await;
                }
                return Err(e);
            }
        };

        let quality = audio_validate::validate_audio_file(&raw.audio_path);
        if !quality.ok {
            let _ = fs::remove_file(&raw.audio_path);
            let msg = format!(
                "Synthesized audio failed validation: {}",
                quality.issues.join("; ")
            );
            if owns_cancel {
                let _ = self
                    .update_job(&job_id, "failed", 0.0, 0, 1, msg.clone(), Some(msg.clone()), None)
                    .await;
                self.finish_cancel_handle(&job_id).await;
            }
            return Err(AppError::Process(msg));
        }

        let meta_json = serde_json::json!({
            "timingSource": raw.timing_source,
            "words": raw.words,
            "providerId": cfg.id,
            "voiceId": voice,
            "durationSecs": quality.duration_secs,
        });
        let _ = fs::write(&cached_meta, serde_json::to_string(&meta_json).unwrap_or_default());

        let final_path = copy_if_requested(&raw.audio_path, req.output_path.as_deref())?;
        let dur_ms = (quality.duration_secs * 1000.0).round() as i64;
        if owns_cancel {
            let _ = self
                .update_job(&job_id, "completed", 1.0, 1, 1, "Completed".into(), None, Some(final_path.clone()))
                .await;
            self.finish_cancel_handle(&job_id).await;
        }
        Ok(TtsSynthesisResult {
            job_id,
            provider_id: cfg.id.clone(),
            provider_name: cfg.name.clone(),
            voice_id: voice,
            audio_path: final_path,
            format,
            duration_ms: dur_ms,
            cached: false,
            timing_source: raw.timing_source,
            words: raw.words,
            quality,
        })
    }

    /// Explicitly user-approved local TTS service start. Never called automatically on launch.
    pub async fn start_service(&self, cfg: &TtsProviderConfig) -> AppResult<String> {
        if !cfg.start_stop_approved {
            return Err(AppError::PermissionDenied(
                "Service start command requires explicit user approval.".into(),
            ));
        }
        let Some((bin_raw, args)) = cfg.start_command.split_first() else {
            return Err(AppError::Validation("No startCommand configured for this provider.".into()));
        };
        if bin_raw.contains([';', '|', '&', '`', '\n', '\0']) {
            return Err(AppError::Validation("Invalid characters in startCommand.".into()));
        }
        let bin = resolve_executable(bin_raw)
            .or_else(|| Path::new(bin_raw).is_file().then(|| PathBuf::from(bin_raw)))
            .ok_or_else(|| AppError::Unavailable(format!("Start executable '{bin_raw}' not found.")))?;
        let mut cmd = Command::new(bin);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(ref wd) = cfg.working_dir.as_ref().filter(|w| !w.trim().is_empty()) {
            cmd.current_dir(wd);
        }
        let child = cmd.spawn()?;
        let pid = child.id();
        self.services.lock().await.insert(cfg.id.clone(), child);
        Ok(format!("Started '{}' (pid {:?})", cfg.name, pid))
    }

    pub async fn stop_service(&self, cfg: &TtsProviderConfig) -> AppResult<String> {
        if let Some(mut child) = self.services.lock().await.remove(&cfg.id) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(format!("Stopped managed service '{}'.", cfg.name));
        }
        if cfg.start_stop_approved {
            if let Some((bin_raw, args)) = cfg.stop_command.split_first() {
                if !bin_raw.contains([';', '|', '&', '`', '\n', '\0']) {
                    if let Some(bin) = resolve_executable(bin_raw)
                        .or_else(|| Path::new(bin_raw).is_file().then(|| PathBuf::from(bin_raw)))
                    {
                        let _ = Command::new(bin).args(args).status();
                        return Ok(format!("Executed stop command for '{}'.", cfg.name));
                    }
                }
            }
        }
        Ok(format!("No active managed service for '{}'.", cfg.name))
    }

    pub async fn shutdown_all(&self) {
        self.cancel_all().await;
        let mut services = self.services.lock().await;
        for (_, mut child) in services.drain() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn copy_if_requested(src: &Path, dst_opt: Option<&str>) -> AppResult<String> {
    if let Some(dst_str) = dst_opt.filter(|s| !s.trim().is_empty()) {
        let dst = PathBuf::from(dst_str);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        if src != dst {
            fs::copy(src, &dst)?;
        }
        Ok(dst.to_string_lossy().into_owned())
    } else {
        Ok(src.to_string_lossy().into_owned())
    }
}
