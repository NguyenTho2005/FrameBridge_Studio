//! Real Model Manager: preflight disk/hardware check, resumable HTTPS download (pause/resume/cancel/retry),
//! SHA-256 verification, isolated uv runtime setup (opt-in only), atomic revision update,
//! local model import (link default / copy option), and REAL disk deletion with ref tracking.
use super::catalog::{find_template, runtime_is_installed};
use super::hardware::probe_hardware;
use super::storage::{available_disk_bytes, dir_size_bytes, resolve_audio_storage_root};
use super::types::{
    DownloadPreflightReport, ModelDeletePreview, ModelDeleteResult, ModelDownloadProgress,
};
use crate::db::models::AudioModelRecord;
use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::paths::{resolve_executable, AppPaths};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::fs::OpenOptions;
use tokio::io::AsyncWriteExt;
use tokio::sync::{watch, Mutex};

#[derive(Debug, Clone)]
pub struct RemoteFile {
    pub rel_path: String,
    pub url: String,
    pub size_bytes: u64,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadControlState {
    pub status: String,
    pub error: Option<String>,
    pub paused: bool,
    pub cancelled: bool,
}

#[derive(Default)]
pub struct DownloadTracker {
    pub controls: Mutex<HashMap<String, watch::Sender<DownloadControlState>>>,
    pub states: Mutex<HashMap<String, (String, Option<String>)>>,
}

pub fn validate_https_url(url: &str) -> AppResult<reqwest::Url> {
    let parsed = reqwest::Url::parse(url.trim())
        .map_err(|e| AppError::Validation(format!("Invalid download URL '{url}': {e}")))?;
    if parsed.scheme() != "https" {
        return Err(AppError::Validation(format!(
            "Only HTTPS download URLs are permitted (got '{}')",
            parsed.scheme()
        )));
    }
    Ok(parsed)
}

pub fn validate_safe_rel_path(rel: &str) -> AppResult<PathBuf> {
    if rel.contains('\0') || rel.starts_with('/') || rel.starts_with('\\') {
        return Err(AppError::InvalidPath(format!("Unsafe model file path: {rel}")));
    }
    let p = Path::new(rel);
    for c in p.components() {
        if matches!(
            c,
            std::path::Component::ParentDir
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_)
        ) {
            return Err(AppError::InvalidPath(format!(
                "Path traversal rejected in model file: {rel}"
            )));
        }
    }
    Ok(p.to_path_buf())
}

pub fn build_preflight(
    paths: &AppPaths,
    db: &Database,
    model_id: &str,
    install_runtime: bool,
) -> AppResult<DownloadPreflightReport> {
    let tpl = find_template(model_id)
        .ok_or_else(|| AppError::NotFound(format!("Model '{model_id}' not found in catalog")))?;
    let root = resolve_audio_storage_root(paths, db);
    let rt_ok = tpl
        .required_runtime
        .is_none_or(|r| runtime_is_installed(&root, r));
    let hw = probe_hardware(&root, vec![], "balanced", 180);
    let already_installed = db
        .get_audio_model(model_id)?
        .is_some_and(|m| Path::new(&m.install_path).exists());

    let rt_bytes = if install_runtime && !rt_ok {
        tpl.runtime_dep_size_bytes
    } else {
        0
    };
    let total_req = tpl
        .download_size_bytes
        .saturating_add(tpl.temp_disk_required_bytes)
        .saturating_add(rt_bytes);
    let avail = available_disk_bytes(&root);
    let disk_ok = avail >= total_req;

    let mut warnings = Vec::new();
    let vram = hw.vram_total_mb.unwrap_or(0);
    let gpu_ok = tpl.caps.cuda && hw.cuda_detected && tpl.min_vram_mb.is_none_or(|m| vram >= m);
    let hardware_ok = tpl.cpu_compatible || gpu_ok;
    if !hardware_ok {
        warnings.push(format!(
            "Requires CUDA GPU with ≥{} MB VRAM (detected {} MB).",
            tpl.min_vram_mb.unwrap_or(0),
            vram
        ));
    } else if tpl.caps.cuda && hw.cuda_detected && !gpu_ok {
        warnings.push(format!(
            "Will run on CPU: GPU VRAM ({vram} MB) is below recommended {} MB.",
            tpl.min_vram_mb.unwrap_or(0)
        ));
    }
    if tpl.required_runtime == Some("pytorch") && !rt_ok {
        warnings.push("Requires a large optional PyTorch runtime (~2.5 GB) not installed on this host.".into());
    }

    let (can_proceed, block_reason) = if !disk_ok {
        (
            false,
            Some(format!(
                "Insufficient disk space: need {:.1} MB, available {:.1} MB.",
                total_req as f64 / 1_048_576.0,
                avail as f64 / 1_048_576.0
            )),
        )
    } else if !hardware_ok {
        (
            false,
            Some("Hardware incompatible with this model's requirements.".into()),
        )
    } else if tpl.model_source == "online_cli" && !rt_ok {
        (
            false,
            Some("edge-tts CLI is not installed on PATH.".into()),
        )
    } else {
        (true, None)
    };

    Ok(DownloadPreflightReport {
        model_id: tpl.id.into(),
        model_name: tpl.name.into(),
        already_installed,
        runtime_name: tpl.required_runtime.map(String::from),
        runtime_already_installed: rt_ok,
        download_bytes: tpl.download_size_bytes,
        installed_bytes: tpl.download_size_bytes.saturating_add(rt_bytes),
        temp_space_bytes: tpl.temp_disk_required_bytes,
        runtime_bytes: rt_bytes,
        total_required_bytes: total_req,
        available_disk_bytes: avail,
        disk_ok,
        hardware_ok,
        hardware_warnings: warnings,
        license: tpl.license.into(),
        commercial_ok: tpl.commercial_ok,
        source_repo: tpl.source_repo.into(),
        storage_dir: root.join("models").join(model_id).to_string_lossy().into_owned(),
        can_proceed,
        block_reason,
    })
}

pub async fn resolve_hf_files(
    client: &reqwest::Client,
    repo_id: &str,
    revision: &str,
    allow_list: &[String],
) -> AppResult<(String, Vec<RemoteFile>)> {
    // Query repo info for exact commit sha
    let info_url = format!("https://huggingface.co/api/models/{repo_id}/revision/{revision}");
    let commit_sha = match client.get(&info_url).send().await {
        Ok(r) if r.status().is_success() => r
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|j| j.get("sha").and_then(|v| v.as_str()).map(String::from))
            .unwrap_or_else(|| revision.to_string()),
        _ => revision.to_string(),
    };
    let short_rev: String = commit_sha.chars().take(12).collect();

    let tree_url = format!("https://huggingface.co/api/models/{repo_id}/tree/{revision}?recursive=1");
    let resp = client
        .get(&tree_url)
        .send()
        .await
        .map_err(|e| AppError::Process(format!("Failed to query Hugging Face repo '{repo_id}': {e}")))?;
    if !resp.status().is_success() {
        return Err(AppError::Process(format!(
            "Hugging Face API returned HTTP {} for '{repo_id}'",
            resp.status()
        )));
    }
    let items: Vec<serde_json::Value> = resp
        .json()
        .await
        .map_err(|e| AppError::Process(format!("Invalid HF tree JSON: {e}")))?;

    let mut files = Vec::new();
    for item in items {
        if item.get("type").and_then(|v| v.as_str()) != Some("file") {
            continue;
        }
        let Some(path) = item.get("path").and_then(|v| v.as_str()) else {
            continue;
        };
        if path.starts_with('.') || path.ends_with(".md") && path != "README.md" && !allow_list.is_empty() {
            continue;
        }
        if !allow_list.is_empty() && !allow_list.iter().any(|a| a == path) {
            continue;
        }
        validate_safe_rel_path(path)?;
        let size = item
            .get("lfs")
            .and_then(|l| l.get("size"))
            .and_then(|v| v.as_u64())
            .or_else(|| item.get("size").and_then(|v| v.as_u64()))
            .unwrap_or(0);
        let sha256 = item
            .get("lfs")
            .and_then(|l| l.get("oid"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim_start_matches("sha256:").to_string());
        let url = format!("https://huggingface.co/{repo_id}/resolve/{commit_sha}/{path}");
        validate_https_url(&url)?;
        files.push(RemoteFile {
            rel_path: path.to_string(),
            url,
            size_bytes: size,
            sha256,
        });
    }
    if files.is_empty() {
        return Err(AppError::Process(format!(
            "No downloadable model files found in Hugging Face repo '{repo_id}'"
        )));
    }
    Ok((short_rev, files))
}

pub fn sha256_file(path: &Path) -> AppResult<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub async fn install_isolated_runtime(
    storage_root: &Path,
    runtime_name: &str,
) -> AppResult<PathBuf> {
    let rt_dir = storage_root.join("runtimes").join(runtime_name);
    let py = crate::platform::venv_python_path(&rt_dir);
    let packages: Vec<&str> = match runtime_name {
        "zerotts" => vec!["zerotts", "tokenizers<1.0"],
        "faster_whisper" => vec!["faster-whisper", "av<19"],
        "kokoro" => vec!["kokoro-onnx", "soundfile"],
        _ => {
            return Err(AppError::Unavailable(format!(
                "Automatic isolated runtime installation is not supported for '{runtime_name}'."
            )));
        }
    };

    if !py.is_file() {
        fs::create_dir_all(rt_dir.parent().unwrap_or(storage_root))?;
        let uv = resolve_executable("uv");
        if let Some(uv_bin) = uv {
            let mut cmd = tokio::process::Command::new(uv_bin);
            cmd.args(["venv", "--python", "3.12"])
                .arg(&rt_dir)
                .stdin(Stdio::null());
            crate::platform::configure_bg_tokio_command(&mut cmd);
            let status = cmd
                .status()
                .await
                .map_err(|e| AppError::Process(format!("Failed to create uv venv: {e}")))?;
            if !status.success() {
                return Err(AppError::Process(format!(
                    "uv venv creation failed for runtime '{runtime_name}'"
                )));
            }
        } else {
            let py_host = crate::platform::resolve_python().ok_or_else(|| {
                AppError::Unavailable("Python 3 is required to create an isolated audio runtime".into())
            })?;
            let mut cmd = tokio::process::Command::new(py_host);
            cmd.args(["-m", "venv"])
                .arg(&rt_dir)
                .stdin(Stdio::null());
            crate::platform::configure_bg_tokio_command(&mut cmd);
            let status = cmd
                .status()
                .await
                .map_err(|e| AppError::Process(format!("Failed to create python venv: {e}")))?;
            if !status.success() {
                return Err(AppError::Process(format!(
                    "python -m venv failed for runtime '{runtime_name}'"
                )));
            }
        }
    }

    let uv = resolve_executable("uv");
    let status = if let Some(uv_bin) = uv {
        let mut cmd = tokio::process::Command::new(uv_bin);
        cmd.args(["pip", "install", "--python"])
            .arg(&py)
            .args(&packages)
            .stdin(Stdio::null());
        crate::platform::configure_bg_tokio_command(&mut cmd);
        cmd.status().await
    } else {
        let mut cmd = tokio::process::Command::new(&py);
        cmd.args(["-m", "pip", "install", "--no-input"])
            .args(&packages)
            .stdin(Stdio::null());
        crate::platform::configure_bg_tokio_command(&mut cmd);
        cmd.status().await
    }
    .map_err(|e| AppError::Process(format!("Runtime package install failed: {e}")))?;

    if !status.success() {
        return Err(AppError::Process(format!(
            "Failed to install runtime packages {:?} into {}",
            packages,
            rt_dir.display()
        )));
    }
    Ok(rt_dir)
}

#[allow(clippy::too_many_arguments)]
pub async fn download_model_task<F>(
    paths: Arc<AppPaths>,
    db: Arc<Database>,
    tracker: Arc<DownloadTracker>,
    model_id: String,
    install_runtime: bool,
    workspace_id: String,
    mut ctrl_rx: watch::Receiver<DownloadControlState>,
    emit: F,
) -> AppResult<AudioModelRecord>
where
    F: Fn(ModelDownloadProgress) + Send + Sync + 'static,
{
    let preflight = build_preflight(&paths, &db, &model_id, install_runtime)?;
    if !preflight.can_proceed {
        let msg = preflight
            .block_reason
            .unwrap_or_else(|| "Download blocked by preflight check".into());
        set_dl_state(&tracker, &model_id, "error", Some(msg.clone())).await;
        return Err(AppError::Validation(msg));
    }
    let tpl = find_template(&model_id)
        .ok_or_else(|| AppError::NotFound(format!("Model '{model_id}' not found")))?;
    let storage_root = resolve_audio_storage_root(&paths, &db);
    let partial_root = paths.audio_cache_dir.join("partial").join(&model_id);
    fs::create_dir_all(&partial_root)?;

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|e| AppError::Process(e.to_string()))?;

    set_dl_state(&tracker, &model_id, "downloading", None).await;
    let (revision, files) = if let Some(repo) = tpl.hf_repo_id {
        let allow: Vec<String> = tpl.hf_files.iter().map(|s| (*s).into()).collect();
        resolve_hf_files(&client, repo, "main", &allow).await?
    } else if !tpl.direct_urls.is_empty() {
        let mut list = Vec::new();
        for u in tpl.direct_urls {
            let parsed = validate_https_url(u)?;
            let name = parsed
                .path_segments()
                .and_then(|mut s| s.next_back())
                .unwrap_or("model.bin")
                .to_string();
            validate_safe_rel_path(&name)?;
            list.push(RemoteFile {
                rel_path: name,
                url: u.to_string(),
                size_bytes: tpl.download_size_bytes,
                sha256: None,
            });
        }
        ("main".into(), list)
    } else {
        return Err(AppError::Unavailable(format!(
            "Model '{model_id}' has no verified download source."
        )));
    };

    let total_bytes: u64 = files.iter().map(|f| f.size_bytes).sum();
    let mut completed_bytes: u64 = 0;
    let started = Instant::now();
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let mut sha_map = serde_json::Map::new();

    for rf in &files {
        let dest_part = partial_root.join(&rf.rel_path);
        if let Some(parent) = dest_part.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut existing_len = fs::metadata(&dest_part).map(|m| m.len()).unwrap_or(0);
        if rf.size_bytes > 0 && existing_len == rf.size_bytes {
            completed_bytes = completed_bytes.saturating_add(existing_len);
            continue;
        }
        if rf.size_bytes > 0 && existing_len > rf.size_bytes {
            let _ = fs::remove_file(&dest_part);
            existing_len = 0;
        }

        let mut req = client.get(&rf.url);
        if existing_len > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={existing_len}-"));
        }
        let mut resp = req
            .send()
            .await
            .map_err(|e| AppError::Process(format!("Download failed for {}: {e}", rf.rel_path)))?;
        if resp.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE && existing_len > 0 {
            completed_bytes = completed_bytes.saturating_add(existing_len);
            continue;
        }
        if !resp.status().is_success() {
            let msg = format!("HTTP {} downloading {}", resp.status(), rf.rel_path);
            set_dl_state(&tracker, &model_id, "error", Some(msg.clone())).await;
            return Err(AppError::Process(msg));
        }

        let resuming = resp.status() == reqwest::StatusCode::PARTIAL_CONTENT && existing_len > 0;
        let mut file = if resuming {
            completed_bytes = completed_bytes.saturating_add(existing_len);
            OpenOptions::new().create(true).append(true).open(&dest_part).await?
        } else {
            OpenOptions::new().create(true).write(true).truncate(true).open(&dest_part).await?
        };

        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| AppError::Process(format!("Stream error on {}: {e}", rf.rel_path)))?
        {
            if ctrl_rx.borrow().cancelled {
                drop(file);
                set_dl_state(&tracker, &model_id, "cancelled", None).await;
                emit(ModelDownloadProgress {
                    model_id: model_id.clone(),
                    status: "cancelled".into(),
                    downloaded_bytes: completed_bytes,
                    total_bytes,
                    speed_bytes_per_sec: 0.0,
                    eta_secs: None,
                    current_file: rf.rel_path.clone(),
                    progress: if total_bytes > 0 { completed_bytes as f64 / total_bytes as f64 } else { 0.0 },
                    message: "Download cancelled (partial files retained for cleanup or resume).".into(),
                    error: None,
                });
                return Err(AppError::Process("Download cancelled".into()));
            }
            while ctrl_rx.borrow().paused {
                set_dl_state(&tracker, &model_id, "paused", None).await;
                emit(ModelDownloadProgress {
                    model_id: model_id.clone(),
                    status: "paused".into(),
                    downloaded_bytes: completed_bytes,
                    total_bytes,
                    speed_bytes_per_sec: 0.0,
                    eta_secs: None,
                    current_file: rf.rel_path.clone(),
                    progress: if total_bytes > 0 { completed_bytes as f64 / total_bytes as f64 } else { 0.0 },
                    message: "Download paused.".into(),
                    error: None,
                });
                if ctrl_rx.changed().await.is_err() || ctrl_rx.borrow().cancelled {
                    set_dl_state(&tracker, &model_id, "cancelled", None).await;
                    return Err(AppError::Process("Download cancelled".into()));
                }
            }
            set_dl_state(&tracker, &model_id, "downloading", None).await;
            file.write_all(&chunk).await?;
            completed_bytes = completed_bytes.saturating_add(chunk.len() as u64);

            if last_emit.elapsed() >= Duration::from_millis(150) {
                let elapsed = started.elapsed().as_secs_f64().max(0.05);
                let speed = completed_bytes as f64 / elapsed;
                let eta = (total_bytes > completed_bytes && speed > 10.0)
                    .then(|| ((total_bytes - completed_bytes) as f64 / speed).ceil() as u64);
                emit(ModelDownloadProgress {
                    model_id: model_id.clone(),
                    status: "downloading".into(),
                    downloaded_bytes: completed_bytes,
                    total_bytes,
                    speed_bytes_per_sec: speed,
                    eta_secs: eta,
                    current_file: rf.rel_path.clone(),
                    progress: if total_bytes > 0 { (completed_bytes as f64 / total_bytes as f64).min(1.0) } else { 0.0 },
                    message: format!("Downloading {}", rf.rel_path),
                    error: None,
                });
                last_emit = Instant::now();
            }
        }
        file.flush().await?;
    }

    // Verify sizes & SHA-256 checksums before moving atomically to managed models dir
    set_dl_state(&tracker, &model_id, "verifying", None).await;
    emit(ModelDownloadProgress {
        model_id: model_id.clone(),
        status: "verifying".into(),
        downloaded_bytes: completed_bytes,
        total_bytes,
        speed_bytes_per_sec: 0.0,
        eta_secs: None,
        current_file: String::new(),
        progress: 1.0,
        message: "Verifying downloaded files and SHA-256 checksums...".into(),
        error: None,
    });

    for rf in &files {
        let fp = partial_root.join(&rf.rel_path);
        let actual_len = fs::metadata(&fp).map(|m| m.len()).unwrap_or(0);
        if rf.size_bytes > 0 && actual_len != rf.size_bytes {
            let msg = format!(
                "Size mismatch for {}: expected {} B, got {} B",
                rf.rel_path, rf.size_bytes, actual_len
            );
            set_dl_state(&tracker, &model_id, "error", Some(msg.clone())).await;
            return Err(AppError::Process(msg));
        }
        let digest = sha256_file(&fp)?;
        if let Some(ref expected) = rf.sha256 {
            if !digest.eq_ignore_ascii_case(expected) {
                let msg = format!(
                    "SHA-256 verification failed for {}: expected {expected}, got {digest}",
                    rf.rel_path
                );
                set_dl_state(&tracker, &model_id, "error", Some(msg.clone())).await;
                return Err(AppError::Process(msg));
            }
        }
        sha_map.insert(rf.rel_path.clone(), serde_json::Value::String(digest));
    }

    if install_runtime {
        if let Some(rt_name) = tpl.required_runtime {
            if !runtime_is_installed(&storage_root, rt_name) {
                set_dl_state(&tracker, &model_id, "installing", None).await;
                emit(ModelDownloadProgress {
                    model_id: model_id.clone(),
                    status: "installing".into(),
                    downloaded_bytes: completed_bytes,
                    total_bytes,
                    speed_bytes_per_sec: 0.0,
                    eta_secs: None,
                    current_file: rt_name.into(),
                    progress: 1.0,
                    message: format!("Installing isolated Python runtime '{rt_name}'..."),
                    error: None,
                });
                install_isolated_runtime(&storage_root, rt_name).await?;
            }
        }
    }

    // Atomic move into <storage_root>/models/<model_id>/<revision>
    let model_base = storage_root.join("models").join(&model_id);
    let final_dir = model_base.join(&revision);
    fs::create_dir_all(&model_base)?;
    if final_dir.exists() {
        let _ = fs::remove_dir_all(&final_dir);
    }
    if fs::rename(&partial_root, &final_dir).is_err() {
        // Cross-device fallback (e.g. XDG_CACHE_HOME on tmpfs, XDG_DATA_HOME on NVMe)
        copy_tree(&partial_root, &final_dir)?;
        let _ = fs::remove_dir_all(&partial_root);
    }
    let actual_size = dir_size_bytes(&final_dir);
    let canon = fs::canonicalize(&final_dir).unwrap_or_else(|_| final_dir.clone());
    let now = Utc::now().to_rfc3339();
    let prev = db.get_audio_model(&model_id)?;

    let record = AudioModelRecord {
        id: tpl.id.into(),
        engine_id: tpl.engine_id.into(),
        name: tpl.name.into(),
        version: tpl.version.into(),
        revision: revision.clone(),
        model_type: tpl.model_type.into(),
        source_kind: "managed".into(),
        install_path: final_dir.to_string_lossy().into_owned(),
        canonical_path: canon.to_string_lossy().into_owned(),
        size_bytes: actual_size,
        sha256_manifest_json: serde_json::to_string(&serde_json::Value::Object(sha_map))?,
        license: tpl.license.into(),
        commercial_ok: tpl.commercial_ok,
        source_repo: Some(tpl.source_repo.into()),
        status: "ready".into(),
        metadata_json: "{}".into(),
        installed_at: now,
        last_used_at: prev.as_ref().and_then(|p| p.last_used_at.clone()),
    };
    db.upsert_audio_model(&record)?;
    db.add_audio_model_ref(&model_id, &workspace_id)?;

    // Clean previous revision directory only after new revision is registered
    if let Some(old) = prev {
        let old_path = PathBuf::from(&old.install_path);
        if old.source_kind == "managed" && old_path != final_dir && old_path.starts_with(&model_base) {
            let _ = fs::remove_dir_all(&old_path);
        }
    }

    tracker.states.lock().await.remove(&model_id);
    tracker.controls.lock().await.remove(&model_id);
    emit(ModelDownloadProgress {
        model_id: model_id.clone(),
        status: "ready".into(),
        downloaded_bytes: actual_size,
        total_bytes: actual_size,
        speed_bytes_per_sec: 0.0,
        eta_secs: Some(0),
        current_file: String::new(),
        progress: 1.0,
        message: format!("{} is ready ({:.1} MB).", record.name, actual_size as f64 / 1_048_576.0),
        error: None,
    });
    Ok(record)
}

async fn set_dl_state(tracker: &DownloadTracker, model_id: &str, status: &str, err: Option<String>) {
    tracker
        .states
        .lock()
        .await
        .insert(model_id.to_string(), (status.to_string(), err));
}

pub fn preview_delete_model(
    paths: &AppPaths,
    db: &Database,
    model_id: &str,
    workspace_id: Option<&str>,
    is_loaded: bool,
    active_jobs: usize,
) -> AppResult<ModelDeletePreview> {
    let record = db
        .get_audio_model(model_id)?
        .ok_or_else(|| AppError::NotFound(format!("Model '{model_id}' is not installed")))?;
    let refs = db.list_audio_model_refs(model_id)?;
    let is_external = record.source_kind == "linked";
    let install_path = PathBuf::from(&record.install_path);
    let logical_size = dir_size_bytes(&install_path);
    let other_refs: Vec<String> = refs
        .iter()
        .filter(|r| workspace_id.is_none_or(|w| r.as_str() != w))
        .cloned()
        .collect();
    let shared_with_others = workspace_id.is_some() && !other_refs.is_empty();

    let reclaimable = if is_external || shared_with_others {
        0
    } else {
        let partial = paths.audio_cache_dir.join("partial").join(model_id);
        logical_size.saturating_add(dir_size_bytes(&partial))
    };

    let mut notes = Vec::new();
    if is_external {
        notes.push("External linked model: removing from library will NOT delete source files on disk.".into());
    }
    if shared_with_others {
        notes.push(format!("Shared with other workspaces ({}); files will be retained until last reference is removed.", other_refs.join(", ")));
    }
    if active_jobs > 0 {
        notes.push(format!("{active_jobs} active inference job(s) are using this model."));
    }
    if is_loaded {
        notes.push("Model is currently loaded in RAM/VRAM and will be unloaded before deletion.".into());
    }
    notes.push("Generated audio, voice library profiles, and user projects will NOT be deleted.".into());

    Ok(ModelDeletePreview {
        model_id: record.id,
        name: record.name,
        install_path: record.install_path,
        source_kind: record.source_kind,
        logical_size_bytes: logical_size,
        reclaimable_bytes: reclaimable,
        active_jobs,
        is_loaded,
        workspace_refs: refs,
        shared_with_other_workspaces: shared_with_others,
        is_external_link: is_external,
        notes,
    })
}

pub fn delete_model_from_disk(
    paths: &AppPaths,
    db: &Database,
    model_id: &str,
    workspace_id: Option<&str>,
    delete_external_files: bool,
) -> AppResult<ModelDeleteResult> {
    let record = db
        .get_audio_model(model_id)?
        .ok_or_else(|| AppError::NotFound(format!("Model '{model_id}' is not installed")))?;
    let install_path = PathBuf::from(&record.install_path);
    let partial_dir = paths.audio_cache_dir.join("partial").join(model_id);
    let previous_bytes = dir_size_bytes(&install_path).saturating_add(dir_size_bytes(&partial_dir));

    // Shared reference tracking: if caller unregisters a single workspace while others still hold a ref, keep weights!
    if let Some(ws) = workspace_id {
        let remaining = db.remove_audio_model_ref(model_id, ws)?;
        if remaining > 0 {
            let rem_refs = db.list_audio_model_refs(model_id)?;
            return Ok(ModelDeleteResult {
                model_id: model_id.into(),
                deleted_files: false,
                unlinked_only: true,
                previous_bytes,
                remaining_bytes: previous_bytes,
                reclaimed_bytes: 0,
                preserved_user_assets: true,
                remaining_refs: rem_refs,
                message: format!(
                    "Unregistered '{}' from workspace '{ws}'. Kept model files because {} workspace reference(s) remain.",
                    record.name, remaining
                ),
            });
        }
    }

    // Linked external model defaults to unlink-only unless user explicitly opted into deleting external files
    if record.source_kind == "linked" && !delete_external_files {
        db.delete_audio_model_row(model_id)?;
        return Ok(ModelDeleteResult {
            model_id: model_id.into(),
            deleted_files: false,
            unlinked_only: true,
            previous_bytes,
            remaining_bytes: dir_size_bytes(&install_path),
            reclaimed_bytes: 0,
            preserved_user_assets: true,
            remaining_refs: vec![],
            message: format!(
                "Removed linked model '{}' from library. Original files at {} were preserved.",
                record.name, record.install_path
            ),
        });
    }

    // REAL disk deletion inside managed storage (verify path containment for managed models!)
    let storage_root = resolve_audio_storage_root(paths, db);
    let models_root = storage_root.join("models");
    let model_parent = models_root.join(model_id);
    if record.source_kind != "linked" {
        if let (Ok(canon_models), Ok(canon_target)) =
            (fs::canonicalize(&models_root), fs::canonicalize(&install_path))
        {
            if !canon_target.starts_with(&canon_models) {
                return Err(AppError::PermissionDenied(format!(
                    "Refusing to delete managed model outside models root: {}",
                    canon_target.display()
                )));
            }
        }
    }
    if install_path.exists() {
        if install_path.is_dir() {
            fs::remove_dir_all(&install_path)?;
        } else {
            fs::remove_file(&install_path)?;
        }
    }
    // Also clean empty parent <models_root>/<model_id> dir and partial download cache
    if record.source_kind != "linked" && model_parent.is_dir() {
        if fs::read_dir(&model_parent).is_ok_and(|mut it| it.next().is_none()) {
            let _ = fs::remove_dir(&model_parent);
        }
    }
    if partial_dir.exists() {
        let _ = fs::remove_dir_all(&partial_dir);
    }

    let remaining_bytes = dir_size_bytes(&install_path).saturating_add(dir_size_bytes(&partial_dir));
    let reclaimed_bytes = previous_bytes.saturating_sub(remaining_bytes);
    db.delete_audio_model_row(model_id)?;

    Ok(ModelDeleteResult {
        model_id: model_id.into(),
        deleted_files: true,
        unlinked_only: false,
        previous_bytes,
        remaining_bytes,
        reclaimed_bytes,
        preserved_user_assets: true,
        remaining_refs: vec![],
        message: format!(
            "Deleted '{}' from disk. Reclaimed {:.1} MB. User audio, voices, and projects preserved.",
            record.name,
            reclaimed_bytes as f64 / 1_048_576.0
        ),
    })
}

pub fn import_local_model(
    paths: &AppPaths,
    db: &Database,
    source_path: &Path,
    model_id: &str,
    name: &str,
    engine_id: &str,
    model_type: &str,
    copy_into_managed: bool,
    workspace_id: &str,
) -> AppResult<AudioModelRecord> {
    if !source_path.exists() {
        return Err(AppError::NotFound(format!(
            "Model path does not exist: {}",
            source_path.display()
        )));
    }
    let meta = fs::symlink_metadata(source_path)?;
    if meta.file_type().is_symlink() {
        // Resolve safely and verify target exists
        let _ = fs::canonicalize(source_path).map_err(|_| {
            AppError::InvalidPath("Broken or escaping symlink rejected".into())
        })?;
    }
    let canon_src = fs::canonicalize(source_path)?;
    let size_src = dir_size_bytes(&canon_src);
    if size_src == 0 {
        return Err(AppError::Validation("Model path is empty (0 bytes).".into()));
    }
    // Validate presence of recognizable model artifact
    if !has_model_artifact(&canon_src) {
        return Err(AppError::Validation(
            "No recognized model file found (.onnx, .bin, .gguf, .safetensors, .pt, or config.json).".into(),
        ));
    }
    if db.get_audio_model(model_id)?.is_some() {
        return Err(AppError::Conflict(format!(
            "Model ID '{model_id}' is already registered."
        )));
    }

    let (install_path, canonical_path, source_kind) = if copy_into_managed {
        let storage_root = resolve_audio_storage_root(paths, db);
        let dst = storage_root.join("models").join(model_id).join("local");
        copy_tree(&canon_src, &dst)?;
        let c = fs::canonicalize(&dst).unwrap_or_else(|_| dst.clone());
        (dst.to_string_lossy().into_owned(), c.to_string_lossy().into_owned(), "copied".into())
    } else {
        (
            canon_src.to_string_lossy().into_owned(),
            canon_src.to_string_lossy().into_owned(),
            "linked".into(),
        )
    };

    let record = AudioModelRecord {
        id: model_id.trim().to_string(),
        engine_id: engine_id.trim().to_string(),
        name: name.trim().to_string(),
        version: "local".into(),
        revision: "local".into(),
        model_type: model_type.trim().to_string(),
        source_kind,
        install_path,
        canonical_path,
        size_bytes: size_src,
        sha256_manifest_json: "{}".into(),
        license: "User-provided".into(),
        commercial_ok: None,
        source_repo: None,
        status: "ready".into(),
        metadata_json: "{}".into(),
        installed_at: Utc::now().to_rfc3339(),
        last_used_at: None,
    };
    db.upsert_audio_model(&record)?;
    db.add_audio_model_ref(&record.id, workspace_id)?;
    Ok(record)
}

pub fn verify_installed_model(db: &Database, model_id: &str) -> AppResult<serde_json::Value> {
    let record = db
        .get_audio_model(model_id)?
        .ok_or_else(|| AppError::NotFound(format!("Model '{model_id}' not installed")))?;
    let p = PathBuf::from(&record.install_path);
    if !p.exists() {
        db.update_audio_model_status(model_id, "missing_files")?;
        return Ok(serde_json::json!({ "ok": false, "status": "missing_files", "issues": ["Install path does not exist"] }));
    }
    let manifest: serde_json::Value =
        serde_json::from_str(&record.sha256_manifest_json).unwrap_or_default();
    let mut issues = Vec::new();
    if let Some(obj) = manifest.as_object() {
        for (rel, expected_val) in obj {
            let fp = p.join(rel);
            if !fp.is_file() {
                issues.push(format!("Missing file: {rel}"));
                continue;
            }
            if let Some(expected) = expected_val.as_str() {
                if let Ok(actual) = sha256_file(&fp) {
                    if !actual.eq_ignore_ascii_case(expected) {
                        issues.push(format!("Checksum mismatch: {rel}"));
                    }
                }
            }
        }
    }
    let status = if issues.is_empty() { "ready" } else { "corrupted" };
    db.update_audio_model_status(model_id, status)?;
    Ok(serde_json::json!({
        "ok": issues.is_empty(),
        "status": status,
        "issues": issues,
        "sizeBytes": dir_size_bytes(&p),
    }))
}

fn has_model_artifact(path: &Path) -> bool {
    let exts = ["onnx", "bin", "gguf", "safetensors", "pt", "pth"];
    if path.is_file() {
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
        return exts.contains(&ext.as_str()) || name == "config.json";
    }
    let Ok(entries) = fs::read_dir(path) else { return false };
    for e in entries.flatten() {
        let ep = e.path();
        if ep.is_dir() && has_model_artifact(&ep) {
            return true;
        }
        if ep.is_file() {
            let name = ep.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let ext = ep.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
            if exts.contains(&ext.as_str()) || name == "config.json" {
                return true;
            }
        }
    }
    false
}

fn copy_tree(src: &Path, dst: &Path) -> AppResult<()> {
    if src.is_file() {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(src, dst)?;
        return Ok(());
    }
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let sp = entry.path();
        let dp = dst.join(entry.file_name());
        if fs::symlink_metadata(&sp)?.file_type().is_symlink() {
            continue;
        }
        if sp.is_dir() {
            copy_tree(&sp, &dp)?;
        } else {
            fs::copy(&sp, &dp)?;
        }
    }
    Ok(())
}
