//! Honest local TTS provider discovery (never assumes localhost:8000, never downloads models).
use super::types::{
    TtsCapabilities, TtsDiscoveredProvider, TtsProviderConfig, TtsProviderManifest,
    TTS_MANIFEST_SCHEMA_VERSION,
};
use crate::error::{AppError, AppResult};
use crate::paths::resolve_executable;
use std::fs;
use std::path::{Path, PathBuf};

/// Validates a custom TTS provider manifest before saving or executing.
/// Rejects shell injection tokens in executable names and enforces schema version.
pub fn validate_provider_manifest(manifest: &TtsProviderManifest) -> AppResult<()> {
    if manifest.schema_version.trim() != TTS_MANIFEST_SCHEMA_VERSION {
        return Err(AppError::Validation(format!(
            "Unsupported TTS manifest schema_version '{}'; expected '{TTS_MANIFEST_SCHEMA_VERSION}'",
            manifest.schema_version
        )));
    }
    if manifest.name.trim().is_empty() {
        return Err(AppError::Validation("Provider manifest name is required".into()));
    }
    let kind = manifest.provider_type.trim().to_ascii_lowercase();
    let allowed = [
        "zerotts", "zero_tts", "zero-tts", "edge_tts", "edge-tts", "edgetts",
        "piper", "kokoro", "custom_cli", "custom_http", "http", "rest", "skill",
    ];
    if !allowed.contains(&kind.as_str()) {
        return Err(AppError::Validation(format!(
            "Unsupported providerType '{}'. Supported: zerotts, edge_tts, piper, kokoro, custom_cli, custom_http, skill",
            manifest.provider_type
        )));
    }
    if let Some(ref url) = manifest.endpoint_url {
        if !url.trim().is_empty() {
            let parsed = reqwest::Url::parse(url.trim())
                .map_err(|e| AppError::Validation(format!("Invalid endpointUrl '{url}': {e}")))?;
            if !matches!(parsed.scheme(), "http" | "https") {
                return Err(AppError::Validation("endpointUrl must use http:// or https://".into()));
            }
        }
    }
    if let Some(ref exe) = manifest.executable_path {
        if exe.contains([';', '|', '&', '`', '\n', '\0']) {
            return Err(AppError::Validation("Invalid characters in executablePath".into()));
        }
    }
    if kind == "custom_http" && manifest.endpoint_url.as_deref().unwrap_or("").trim().is_empty() {
        return Err(AppError::Validation("custom_http provider requires endpointUrl".into()));
    }
    if kind == "custom_cli" && manifest.executable_path.as_deref().unwrap_or("").trim().is_empty() {
        return Err(AppError::Validation("custom_cli provider requires executablePath".into()));
    }
    if manifest.timeout_secs == 0 || manifest.timeout_secs > 1800 {
        return Err(AppError::Validation("timeoutSecs must be between 1 and 1800".into()));
    }
    Ok(())
}

pub fn discover_local_providers(config_dir: &Path) -> Vec<TtsDiscoveredProvider> {
    let mut found = Vec::new();
    found.push(discover_zerotts());
    found.push(discover_edge_tts());
    found.push(discover_piper());
    found.push(discover_kokoro());
    found.extend(discover_manifest_providers(&config_dir.join("tts-providers")));
    found
}

fn discover_zerotts() -> TtsDiscoveredProvider {
    let env_url = std::env::var("ZEROTTS_URL")
        .or_else(|_| std::env::var("FRAMEBRIDGE_ZEROTTS_URL"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let cli_bin = ["zerotts", "zero-tts", "zero_tts"]
        .iter()
        .find_map(|name| resolve_executable(name));

    let running_proc = find_running_process_matching(&["zerotts", "zero-tts", "zero_tts"]);
    let skill_script = dirs::home_dir()
        .map(|h| h.join(".agents/skills/coded-diorama-shorts/scripts/generate_voice_sync.py"))
        .filter(|p| p.is_file());

    let (status, detail, installed, running) = if cli_bin.is_some() {
        (
            "ready",
            format!("ZeroTTS CLI detected at {}", cli_bin.as_ref().unwrap().display()),
            true,
            false,
        )
    } else if let Some(ref url) = env_url {
        (
            "stopped",
            format!("ZeroTTS endpoint configured via environment ({url}); run Test Connection to verify."),
            true,
            running_proc.is_some(),
        )
    } else if let Some(proc_info) = running_proc {
        (
            "running",
            format!("ZeroTTS process detected ({proc_info}); configure its actual local API URL manually."),
            true,
            true,
        )
    } else if let Some(ref script) = skill_script {
        (
            "not_installed",
            format!(
                "No local ZeroTTS executable, process, or configured endpoint found on this machine. Skill reference exists at {} (expects an external server). Configure executable path, project directory, or local API URL manually.",
                script.display()
            ),
            false,
            false,
        )
    } else {
        (
            "not_installed",
            "No local ZeroTTS executable, process, or configured endpoint found on this machine. Configure manually via executable path, project directory, or local API URL.".into(),
            false,
            false,
        )
    };

    TtsDiscoveredProvider {
        id: "builtin-zerotts".into(),
        name: "ZeroTTS".into(),
        provider_type: "zerotts".into(),
        status: status.into(),
        executable_path: cli_bin.map(|p| p.to_string_lossy().into_owned()),
        endpoint_url: env_url,
        working_dir: None,
        model_path: None,
        detail,
        capabilities: TtsCapabilities {
            installed,
            running,
            supports_voice_discovery: true,
            supports_language_discovery: false,
            supports_model_discovery: false,
            supports_vietnamese: true,
            supports_speed: true,
            supports_pitch: true,
            supports_volume: true,
            supports_timestamps: true,
            timestamp_source: "tts_native".into(),
            supports_streaming: false,
            supports_cancellation: true,
            supports_service_control: true,
            requires_network: false,
            output_formats: vec!["wav".into(), "mp3".into()],
            notes: vec!["Never assumes localhost:8000; probes configured endpoint or CLI directly.".into()],
        },
    }
}

fn discover_edge_tts() -> TtsDiscoveredProvider {
    let bin = resolve_executable("edge-tts");
    let installed = bin.is_some();
    TtsDiscoveredProvider {
        id: "builtin-edge-tts".into(),
        name: "Edge TTS".into(),
        provider_type: "edge_tts".into(),
        status: if installed { "ready".into() } else { "not_installed".into() },
        executable_path: bin.as_ref().map(|p| p.to_string_lossy().into_owned()),
        endpoint_url: None,
        working_dir: None,
        model_path: None,
        detail: if let Some(ref p) = bin {
            format!("Installed at {} (online Microsoft neural voices incl. vi-VN-HoaiMyNeural, vi-VN-NamMinhNeural; real VTT word/cue timing).", p.display())
        } else {
            "edge-tts CLI not found on PATH or ~/.local/bin.".into()
        },
        capabilities: TtsCapabilities {
            installed,
            running: installed,
            supports_voice_discovery: installed,
            supports_language_discovery: installed,
            supports_model_discovery: false,
            supports_vietnamese: true,
            supports_speed: true,
            supports_pitch: true,
            supports_volume: true,
            supports_timestamps: true,
            timestamp_source: "vtt_cue".into(),
            supports_streaming: false,
            supports_cancellation: true,
            supports_service_control: false,
            requires_network: true,
            output_formats: vec!["mp3".into(), "wav".into(), "ogg".into()],
            notes: vec!["Requires internet connection to synthesize speech.".into()],
        },
    }
}

fn discover_piper() -> TtsDiscoveredProvider {
    let bin = resolve_executable("piper");
    let model_hint = find_first_file_with_ext(
        &[
            dirs::data_local_dir().map(|d| d.join("app.concat.editor/tts-models")),
            dirs::data_local_dir().map(|d| d.join("piper")),
            dirs::home_dir().map(|h| h.join(".local/share/piper")),
        ],
        "onnx",
    );
    let (status, detail) = match (&bin, &model_hint) {
        (Some(b), Some(m)) => ("ready", format!("Piper at {} with model {}", b.display(), m.display())),
        (Some(b), None) => ("missing_model", format!("Piper binary at {} found, but no .onnx voice model detected.", b.display())),
        (None, Some(m)) => ("not_installed", format!("Model {} found, but piper binary is missing.", m.display())),
        (None, None) => ("not_installed", "Piper binary and .onnx voice models not installed.".into()),
    };
    TtsDiscoveredProvider {
        id: "builtin-piper".into(),
        name: "Piper TTS".into(),
        provider_type: "piper".into(),
        status: status.into(),
        executable_path: bin.map(|p| p.to_string_lossy().into_owned()),
        endpoint_url: None,
        working_dir: None,
        model_path: model_hint.map(|p| p.to_string_lossy().into_owned()),
        detail,
        capabilities: TtsCapabilities {
            installed: bin_and_model(status),
            running: false,
            supports_voice_discovery: false,
            supports_language_discovery: false,
            supports_model_discovery: true,
            supports_vietnamese: true,
            supports_speed: true,
            supports_pitch: false,
            supports_volume: false,
            supports_timestamps: false,
            timestamp_source: "none".into(),
            supports_streaming: false,
            supports_cancellation: true,
            supports_service_control: false,
            requires_network: false,
            output_formats: vec!["wav".into(), "mp3".into()],
            notes: vec!["Requires a user-installed Piper binary and .onnx model (never auto-downloaded).".into()],
        },
    }
}

fn discover_kokoro() -> TtsDiscoveredProvider {
    let bin = resolve_executable("kokoro");
    let script = dirs::home_dir()
        .map(|h| h.join("lemo-opuscar/core/tts/tts.py"))
        .filter(|p| p.is_file());
    let model = script
        .as_ref()
        .and_then(|s| s.parent())
        .map(|d| d.join("kokoro-v1.0.onnx"))
        .filter(|p| p.is_file());
    let (status, detail, exe, wd) = if let Some(b) = bin {
        ("ready", format!("Kokoro CLI detected at {}", b.display()), Some(b), None)
    } else if let (Some(s), Some(m)) = (&script, &model) {
        (
            "ready",
            format!("Kokoro script {} and model {} detected.", s.display(), m.display()),
            Some(s.clone()),
            s.parent().map(Path::to_path_buf),
        )
    } else if let Some(s) = &script {
        (
            "missing_model",
            format!("Kokoro script found at {}, but kokoro-v1.0.onnx model is not installed (never auto-downloaded).", s.display()),
            Some(s.clone()),
            s.parent().map(Path::to_path_buf),
        )
    } else {
        ("not_installed", "Kokoro TTS not installed locally.".into(), None, None)
    };
    TtsDiscoveredProvider {
        id: "builtin-kokoro".into(),
        name: "Kokoro TTS".into(),
        provider_type: "kokoro".into(),
        status: status.into(),
        executable_path: exe.map(|p| p.to_string_lossy().into_owned()),
        endpoint_url: None,
        working_dir: wd.map(|p| p.to_string_lossy().into_owned()),
        model_path: model.map(|p| p.to_string_lossy().into_owned()),
        detail,
        capabilities: TtsCapabilities {
            installed: status == "ready",
            running: false,
            supports_voice_discovery: false,
            supports_language_discovery: false,
            supports_model_discovery: false,
            supports_vietnamese: false,
            supports_speed: true,
            supports_pitch: false,
            supports_volume: false,
            supports_timestamps: false,
            timestamp_source: "none".into(),
            supports_streaming: false,
            supports_cancellation: true,
            supports_service_control: false,
            requires_network: false,
            output_formats: vec!["wav".into(), "mp3".into()],
            notes: vec!["Offline Kokoro supports English/CJK models; Vietnamese is not claimed.".into()],
        },
    }
}

pub fn load_manifest_config_by_id(config_dir: &Path, provider_id: &str) -> Option<TtsProviderConfig> {
    let dir = config_dir.join("tts-providers");
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&p) else { continue };
        let Ok(manifest) = serde_json::from_str::<TtsProviderManifest>(&raw) else { continue };
        if validate_provider_manifest(&manifest).is_err() {
            continue;
        }
        let stem_id = format!(
            "manifest-{}",
            p.file_stem().and_then(|s| s.to_str()).unwrap_or("custom")
        );
        let id = manifest.id.as_deref().unwrap_or(&stem_id);
        if id == provider_id {
            return manifest_to_config(&manifest).ok();
        }
    }
    None
}

pub fn discover_manifest_providers(dir: &Path) -> Vec<TtsDiscoveredProvider> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&p) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_str::<TtsProviderManifest>(&raw) else {
            continue;
        };
        if validate_provider_manifest(&manifest).is_err() {
            continue;
        }
        let id = manifest.id.clone().unwrap_or_else(|| {
            format!(
                "manifest-{}",
                p.file_stem().and_then(|s| s.to_str()).unwrap_or("custom")
            )
        });
        let exe_ok = manifest
            .executable_path
            .as_deref()
            .is_some_and(|e| resolve_executable(e).is_some() || Path::new(e).is_file());
        let http_ok = manifest
            .endpoint_url
            .as_deref()
            .is_some_and(|u| !u.trim().is_empty());
        let status = if exe_ok || http_ok { "manifest" } else { "not_installed" };
        out.push(TtsDiscoveredProvider {
            id,
            name: manifest.name,
            provider_type: manifest.provider_type,
            status: status.into(),
            executable_path: manifest.executable_path,
            endpoint_url: manifest.endpoint_url,
            working_dir: manifest.working_dir,
            model_path: manifest.model_path,
            detail: format!("Loaded from custom manifest {}", p.display()),
            capabilities: manifest.capabilities.unwrap_or_default(),
        });
    }
    out
}

pub fn manifest_to_config(manifest: &TtsProviderManifest) -> AppResult<TtsProviderConfig> {
    validate_provider_manifest(manifest)?;
    let now = chrono::Utc::now().to_rfc3339();
    Ok(TtsProviderConfig {
        id: manifest
            .id
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
        name: manifest.name.trim().into(),
        provider_type: manifest.provider_type.trim().to_ascii_lowercase(),
        schema_version: manifest.schema_version.clone(),
        endpoint_url: manifest.endpoint_url.clone(),
        executable_path: manifest.executable_path.clone(),
        working_dir: manifest.working_dir.clone(),
        args_template: manifest.args_template.clone(),
        voice_list_args: manifest.voice_list_args.clone(),
        model_path: manifest.model_path.clone(),
        start_command: manifest.start_command.clone(),
        stop_command: manifest.stop_command.clone(),
        start_stop_approved: false,
        external_transfer_approved: false,
        voice_clone_consent: false,
        timeout_secs: manifest.timeout_secs,
        default_voice: manifest.default_voice.clone(),
        default_language: manifest.default_language.clone(),
        output_format: manifest.output_format.clone(),
        extra_headers: manifest.extra_headers.clone(),
        auth_header: manifest.auth_header.clone(),
        secret_ref: None,
        has_secret: false,
        is_default: false,
        enabled: true,
        created_at: now.clone(),
        updated_at: now,
    })
}

fn bin_and_model(status: &str) -> bool {
    status == "ready"
}

fn find_running_process_matching(needles: &[&str]) -> Option<String> {
    let entries = fs::read_dir("/proc").ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let pid_str = name.to_string_lossy();
        if !pid_str.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(cmdline) = fs::read(entry.path().join("cmdline")) else {
            continue;
        };
        let text = String::from_utf8_lossy(&cmdline).replace('\0', " ");
        let lower = text.to_ascii_lowercase();
        if needles.iter().any(|n| lower.contains(n))
            && !lower.contains("framebridge")
            && !lower.contains("grep")
        {
            return Some(format!("pid {pid_str}"));
        }
    }
    None
}

fn find_first_file_with_ext(dirs_list: &[Option<PathBuf>], ext: &str) -> Option<PathBuf> {
    for dir_opt in dirs_list {
        let Some(dir) = dir_opt else { continue };
        let Ok(entries) = fs::read_dir(dir) else { continue };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some(ext) {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_and_rejects_bad_manifests() {
        let ok = TtsProviderManifest {
            schema_version: "1.0".into(),
            id: Some("custom-1".into()),
            name: "My Local TTS".into(),
            provider_type: "custom_cli".into(),
            endpoint_url: None,
            executable_path: Some("/usr/bin/my-tts".into()),
            working_dir: None,
            args_template: vec!["--text".into(), "{text}".into(), "--out".into(), "{output}".into()],
            voice_list_args: vec![],
            model_path: None,
            start_command: vec![],
            stop_command: vec![],
            timeout_secs: 60,
            default_voice: Some("vi-1".into()),
            default_language: "vi-VN".into(),
            output_format: "wav".into(),
            auth_header: None,
            extra_headers: Default::default(),
            capabilities: None,
        };
        assert!(validate_provider_manifest(&ok).is_ok());

        let mut bad_ver = ok.clone();
        bad_ver.schema_version = "9.9".into();
        assert!(validate_provider_manifest(&bad_ver).is_err());

        let mut bad_cmd = ok.clone();
        bad_cmd.executable_path = Some("/bin/sh; rm -rf /".into());
        assert!(validate_provider_manifest(&bad_cmd).is_err());

        let mut bad_url = ok;
        bad_url.provider_type = "custom_http".into();
        bad_url.endpoint_url = Some("file:///etc/passwd".into());
        assert!(validate_provider_manifest(&bad_url).is_err());
    }
}
