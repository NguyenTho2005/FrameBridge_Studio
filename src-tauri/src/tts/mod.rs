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
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{watch, Mutex, Semaphore};
use types::{
    TtsCapabilities, TtsConnectionTestResult, TtsDiscoveredProvider, TtsJobStatus,
    TtsProgressEvent, TtsProviderConfig, TtsSynthesisRequest, TtsSynthesisResult, TtsVoice,
};

#[derive(Clone)]
struct CachedVoiceList {
    provider_id: String,
    fetched_at: Instant,
    voices: Vec<TtsVoice>,
}

type VoiceInFlightSender = watch::Sender<Option<Result<Vec<TtsVoice>, String>>>;
type VoiceInFlightReceiver = watch::Receiver<Option<Result<Vec<TtsVoice>, String>>>;

#[derive(Clone)]
pub struct TtsManager {
    cache_dir: PathBuf,
    workers: Arc<Semaphore>,
    discovery_sem: Arc<Semaphore>,
    voice_cache_ttl_secs: Arc<AtomicU64>,
    voice_cache: Arc<Mutex<HashMap<String, CachedVoiceList>>>,
    voice_in_flight: Arc<Mutex<HashMap<String, VoiceInFlightReceiver>>>,
    jobs: Arc<Mutex<HashMap<String, TtsJobStatus>>>,
    cancels: Arc<Mutex<HashMap<String, watch::Sender<bool>>>>,
    services: Arc<Mutex<HashMap<String, Child>>>,
}

impl TtsManager {
    pub fn new(data_dir: &Path) -> Self {
        let ttl = std::env::var("FRAMEBRIDGE_VOICE_CACHE_TTL_SECS")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(300);
        Self {
            cache_dir: data_dir.join("tts-cache"),
            workers: Arc::new(Semaphore::new(2)),
            discovery_sem: Arc::new(Semaphore::new(2)),
            voice_cache_ttl_secs: Arc::new(AtomicU64::new(ttl)),
            voice_cache: Arc::new(Mutex::new(HashMap::new())),
            voice_in_flight: Arc::new(Mutex::new(HashMap::new())),
            jobs: Arc::new(Mutex::new(HashMap::new())),
            cancels: Arc::new(Mutex::new(HashMap::new())),
            services: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn set_voice_cache_ttl_secs(&self, secs: u64) {
        self.voice_cache_ttl_secs.store(secs.max(1), Ordering::Relaxed);
    }

    pub fn voice_cache_key(cfg: &TtsProviderConfig) -> String {
        let mut h = Sha256::new();
        for part in [
            cfg.id.as_str(),
            cfg.provider_type.as_str(),
            cfg.executable_path.as_deref().unwrap_or(""),
            cfg.endpoint_url.as_deref().unwrap_or(""),
            cfg.working_dir.as_deref().unwrap_or(""),
            cfg.model_path.as_deref().unwrap_or(""),
            cfg.auth_header.as_deref().unwrap_or(""),
            cfg.default_language.as_str(),
            cfg.updated_at.as_str(),
        ] {
            h.update(part.as_bytes());
            h.update([0u8]);
        }
        for arg in &cfg.voice_list_args {
            h.update(arg.as_bytes());
            h.update([1u8]);
        }
        hex::encode(h.finalize())
    }

    pub async fn invalidate_voice_cache(&self, provider_id: Option<&str>) {
        let mut cache = self.voice_cache.lock().await;
        match provider_id {
            None => cache.clear(),
            Some(pid) => cache.retain(|_, v| v.provider_id != pid),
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
        self.list_voices_with_options(cfg, secrets, false).await
    }

    /// Cached, single-flight voice discovery.
    /// Concurrent callers for the same provider config share one subprocess probe.
    /// Errors are never cached; cancelling one waiter does not abort the shared probe.
    pub async fn list_voices_with_options(
        &self,
        cfg: &TtsProviderConfig,
        secrets: &SecretStore,
        force_refresh: bool,
    ) -> AppResult<Vec<TtsVoice>> {
        let key = Self::voice_cache_key(cfg);
        let ttl = Duration::from_secs(self.voice_cache_ttl_secs.load(Ordering::Relaxed));

        if !force_refresh {
            let cache = self.voice_cache.lock().await;
            if let Some(entry) = cache.get(&key) {
                if entry.fetched_at.elapsed() < ttl {
                    return Ok(entry.voices.clone());
                }
            }
        }

        // Single-flight deduplication: subscribe to any already-running probe for the same key.
        let (owner_tx, mut waiter_rx): (Option<VoiceInFlightSender>, VoiceInFlightReceiver) = {
            let mut in_flight = self.voice_in_flight.lock().await;
            if let Some(existing_rx) = in_flight.get(&key) {
                (None, existing_rx.clone())
            } else {
                let (tx, rx) = watch::channel(None);
                in_flight.insert(key.clone(), rx.clone());
                (Some(tx), rx)
            }
        };

        if let Some(tx) = owner_tx {
            let mgr = self.clone();
            let cfg_owned = cfg.clone();
            let secrets_owned = secrets.clone();
            let key_owned = key.clone();
            // Spawn detached probe so dropping/cancelling a single caller never strands waiters.
            tokio::spawn(async move {
                let res = match mgr.discovery_sem.acquire().await {
                    Ok(_permit) => adapters::list_voices(&cfg_owned, &secrets_owned).await,
                    Err(_) => Err(AppError::Internal("TTS discovery semaphore closed".into())),
                };
                let wire = match res {
                    Ok(voices) => {
                        let mut cache = mgr.voice_cache.lock().await;
                        if cache.len() >= 64 && !cache.contains_key(&key_owned) {
                            cache.clear();
                        }
                        cache.insert(
                            key_owned.clone(),
                            CachedVoiceList {
                                provider_id: cfg_owned.id.clone(),
                                fetched_at: Instant::now(),
                                voices: voices.clone(),
                            },
                        );
                        Ok(voices)
                    }
                    Err(e) => Err(e.to_string()),
                };
                {
                    let mut in_flight = mgr.voice_in_flight.lock().await;
                    in_flight.remove(&key_owned);
                }
                let _ = tx.send(Some(wire));
            });
        }

        loop {
            if let Some(res) = waiter_rx.borrow().clone() {
                return res.map_err(AppError::Process);
            }
            if waiter_rx.changed().await.is_err() {
                return Err(AppError::Process("Voice discovery probe ended unexpectedly".into()));
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[tokio::test]
    async fn voice_discovery_cache_single_flight_refresh_invalidate_ttl() {
        let base = std::env::temp_dir().join(format!("fb_voice_cache_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&base).unwrap();
        let counter = base.join("count.txt");
        let script = base.join("mock_tts.sh");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\necho x >> '{}'\nsleep 0.12\necho '[{{\"id\":\"vi-1\",\"name\":\"Mai Chi\",\"language\":\"vi-VN\"}}]'\n",
                counter.display()
            ),
        )
        .unwrap();
        let mut perms = fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&script, perms).unwrap();

        let tts = TtsManager::new(&base);
        tts.set_voice_cache_ttl_secs(2);
        let secrets = SecretStore::new(base.join("secrets.json"));
        let mut cfg = TtsProviderConfig {
            id: "test-cli".into(),
            name: "Test CLI".into(),
            provider_type: "custom_cli".into(),
            schema_version: types::TTS_MANIFEST_SCHEMA_VERSION.into(),
            endpoint_url: None,
            executable_path: Some(script.to_string_lossy().into_owned()),
            working_dir: None,
            args_template: vec![],
            voice_list_args: vec!["--list".into()],
            model_path: None,
            start_command: vec![],
            stop_command: vec![],
            start_stop_approved: false,
            external_transfer_approved: false,
            voice_clone_consent: false,
            timeout_secs: 15,
            default_voice: None,
            default_language: "vi-VN".into(),
            output_format: "wav".into(),
            extra_headers: Default::default(),
            auth_header: None,
            secret_ref: None,
            has_secret: false,
            is_default: false,
            enabled: true,
            created_at: "t0".into(),
            updated_at: "t0".into(),
        };

        let calls = || fs::read_to_string(&counter).map(|s| s.lines().count()).unwrap_or(0);

        // 20 concurrent requests MUST trigger exactly 1 subprocess!
        let mut handles = Vec::new();
        for _ in 0..20 {
            let t = tts.clone();
            let c = cfg.clone();
            let s = secrets.clone();
            handles.push(tokio::spawn(async move { t.list_voices(&c, &s).await.unwrap() }));
        }
        for h in handles {
            assert_eq!(h.await.unwrap().len(), 1);
        }
        assert_eq!(calls(), 1, "20 concurrent callers must share 1 single-flight probe");

        // Cached hit stays at 1
        assert_eq!(tts.list_voices(&cfg, &secrets).await.unwrap().len(), 1);
        assert_eq!(calls(), 1);

        // Manual refresh runs probe again
        tts.list_voices_with_options(&cfg, &secrets, true).await.unwrap();
        assert_eq!(calls(), 2);

        // Invalidating provider cache forces next call to probe
        tts.invalidate_voice_cache(Some("test-cli")).await;
        tts.list_voices(&cfg, &secrets).await.unwrap();
        assert_eq!(calls(), 3);

        // Config change changes cache key
        cfg.updated_at = "t1".into();
        tts.list_voices(&cfg, &secrets).await.unwrap();
        assert_eq!(calls(), 4);

        // TTL expiry refreshes automatically
        tokio::time::sleep(Duration::from_millis(2150)).await;
        tts.list_voices(&cfg, &secrets).await.unwrap();
        assert_eq!(calls(), 5);

        let _ = fs::remove_dir_all(&base);
    }
}
