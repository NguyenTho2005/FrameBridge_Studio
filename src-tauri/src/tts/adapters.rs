//! Concrete TTS provider adapters (ZeroTTS HTTP/CLI, Edge TTS, Piper, Kokoro, Custom CLI, Custom HTTP).
//! Uses controlled native subprocess execution and reqwest without loading models at startup.
use super::types::{
    TtsCapabilities, TtsConnectionTestResult, TtsProviderConfig, TtsProviderType, TtsVoice,
    TtsWordTiming,
};
use crate::error::{AppError, AppResult};
use crate::paths::{resolve_executable, SecretStore};
use base64::Engine;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::process::Command;
use tokio::sync::watch;

pub struct RawSynthOutput {
    pub audio_path: PathBuf,
    pub format: String,
    pub timing_source: String,
    pub words: Vec<TtsWordTiming>,
}

pub async fn test_connection(
    cfg: &TtsProviderConfig,
    secrets: &SecretStore,
) -> TtsConnectionTestResult {
    let start = Instant::now();
    let kind = TtsProviderType::parse(&cfg.provider_type);
    let caps = probe_capabilities(cfg, secrets).await;
    let voices = list_voices(cfg, secrets).await.unwrap_or_default();
    let latency_ms = start.elapsed().as_millis() as u64;

    match kind {
        TtsProviderType::Zerotts | TtsProviderType::CustomHttp => {
            if let Some(ref url) = cfg.endpoint_url.as_ref().filter(|u| !u.trim().is_empty()) {
                let client = reqwest::Client::builder()
                    .timeout(Duration::from_secs(6))
                    .redirect(reqwest::redirect::Policy::none())
                    .build();
                if let Ok(client) = client {
                    let base = url.trim().trim_end_matches('/');
                    let mut last_err = String::new();
                    for ep in ["/health", "/api/health", "/voices", "/api/voices", "/v1/models", ""] {
                        let full = format!("{base}{ep}");
                        let mut req = client.get(&full);
                        req = apply_auth(req, cfg, secrets);
                        match req.send().await {
                            Ok(r) if r.status().is_success() || (ep.is_empty() && r.status().as_u16() < 500) => {
                                let mut c = caps;
                                c.installed = true;
                                c.running = true;
                                return TtsConnectionTestResult {
                                    ok: true,
                                    status: "connected".into(),
                                    message: format!("Connected to {full} (HTTP {}).", r.status()),
                                    latency_ms: start.elapsed().as_millis() as u64,
                                    capabilities: c,
                                    voices_count: voices.len(),
                                };
                            }
                            Ok(r) => last_err = format!("HTTP {} at {full}", r.status()),
                            Err(e) => last_err = format!("{e} at {full}"),
                        }
                    }
                    return TtsConnectionTestResult {
                        ok: false,
                        status: "unreachable".into(),
                        message: format!("Unable to reach TTS endpoint {url}: {last_err}"),
                        latency_ms: start.elapsed().as_millis() as u64,
                        capabilities: caps,
                        voices_count: 0,
                    };
                }
            }
            if let Some(ref exe) = cfg.executable_path.as_ref().filter(|e| !e.trim().is_empty()) {
                let found = resolve_executable(exe).is_some() || Path::new(exe).is_file();
                return TtsConnectionTestResult {
                    ok: found,
                    status: if found { "ready".into() } else { "not_installed".into() },
                    message: if found {
                        format!("CLI executable found at {exe}.")
                    } else {
                        format!("CLI executable '{exe}' not found or not executable.")
                    },
                    latency_ms,
                    capabilities: caps,
                    voices_count: voices.len(),
                };
            }
            TtsConnectionTestResult {
                ok: false,
                status: "not_configured".into(),
                message: "Configure an executable path or local API URL first.".into(),
                latency_ms,
                capabilities: caps,
                voices_count: 0,
            }
        }
        TtsProviderType::EdgeTts => {
            let bin = resolve_bin(cfg, "edge-tts");
            match bin {
                Some(path) => TtsConnectionTestResult {
                    ok: !voices.is_empty(),
                    status: if !voices.is_empty() { "ready".into() } else { "error".into() },
                    message: if !voices.is_empty() {
                        format!("Edge TTS at {} responded with {} voices.", path.display(), voices.len())
                    } else {
                        format!("Edge TTS found at {}, but voice listing returned empty (check network).", path.display())
                    },
                    latency_ms: start.elapsed().as_millis() as u64,
                    capabilities: caps,
                    voices_count: voices.len(),
                },
                None => TtsConnectionTestResult {
                    ok: false,
                    status: "not_installed".into(),
                    message: "edge-tts executable not found.".into(),
                    latency_ms,
                    capabilities: caps,
                    voices_count: 0,
                },
            }
        }
        TtsProviderType::Piper => {
            let bin = resolve_bin(cfg, "piper");
            let model_ok = cfg
                .model_path
                .as_deref()
                .is_some_and(|m| Path::new(m).is_file());
            let ok = bin.is_some() && model_ok;
            TtsConnectionTestResult {
                ok,
                status: if ok {
                    "ready".into()
                } else if bin.is_some() {
                    "missing_model".into()
                } else {
                    "not_installed".into()
                },
                message: match (bin, model_ok) {
                    (Some(b), true) => format!("Piper ready ({}).", b.display()),
                    (Some(_), false) => "Piper binary found, but modelPath (.onnx) is missing.".into(),
                    (None, _) => "Piper executable not found.".into(),
                },
                latency_ms,
                capabilities: caps,
                voices_count: voices.len(),
            }
        }
        TtsProviderType::Kokoro => {
            let exe = cfg
                .executable_path
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from)
                .filter(|p| p.is_file())
                .or_else(|| resolve_executable("kokoro"));
            let ok = exe.is_some();
            TtsConnectionTestResult {
                ok,
                status: if ok { "ready".into() } else { "not_installed".into() },
                message: if let Some(ref p) = exe {
                    format!("Kokoro executable/script found at {}.", p.display())
                } else {
                    "Kokoro executable/script not found.".into()
                },
                latency_ms,
                capabilities: caps,
                voices_count: voices.len(),
            }
        }
        TtsProviderType::CustomCli | TtsProviderType::Skill => {
            let exe = cfg
                .executable_path
                .as_deref()
                .and_then(|e| resolve_executable(e).or_else(|| Path::new(e).is_file().then(|| PathBuf::from(e))));
            let ok = exe.is_some();
            TtsConnectionTestResult {
                ok,
                status: if ok { "ready".into() } else { "not_installed".into() },
                message: if let Some(ref p) = exe {
                    format!("Custom CLI ready at {}.", p.display())
                } else {
                    "Configured executablePath not found.".into()
                },
                latency_ms,
                capabilities: caps,
                voices_count: voices.len(),
            }
        }
    }
}

pub async fn probe_capabilities(
    cfg: &TtsProviderConfig,
    _secrets: &SecretStore,
) -> TtsCapabilities {
    match TtsProviderType::parse(&cfg.provider_type) {
        TtsProviderType::Zerotts => TtsCapabilities {
            installed: cfg.executable_path.as_deref().is_some_and(|e| !e.is_empty())
                || cfg.endpoint_url.as_deref().is_some_and(|u| !u.is_empty()),
            running: false,
            supports_voice_discovery: cfg.endpoint_url.as_deref().is_some_and(|u| !u.is_empty())
                || !cfg.voice_list_args.is_empty(),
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
            supports_service_control: !cfg.start_command.is_empty(),
            requires_network: false,
            output_formats: vec!["wav".into(), "mp3".into()],
            notes: vec!["ZeroTTS adapter supports local HTTP service and direct CLI modes.".into()],
        },
        TtsProviderType::EdgeTts => {
            let installed = resolve_bin(cfg, "edge-tts").is_some();
            TtsCapabilities {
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
                notes: vec!["Uses installed edge-tts CLI; outputs real VTT cue/word boundaries.".into()],
            }
        }
        TtsProviderType::Piper => TtsCapabilities {
            installed: resolve_bin(cfg, "piper").is_some()
                && cfg.model_path.as_deref().is_some_and(|m| Path::new(m).is_file()),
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
            notes: vec!["Local Piper ONNX inference; no pitch/timestamp support claimed.".into()],
        },
        TtsProviderType::Kokoro => TtsCapabilities {
            installed: cfg.executable_path.as_deref().is_some_and(|p| Path::new(p).is_file())
                || resolve_executable("kokoro").is_some(),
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
            notes: vec!["Local Kokoro TTS; Vietnamese not supported by default weights.".into()],
        },
        TtsProviderType::CustomHttp => TtsCapabilities {
            installed: cfg.endpoint_url.as_deref().is_some_and(|u| !u.is_empty()),
            running: false,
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
            supports_service_control: !cfg.start_command.is_empty(),
            requires_network: !is_loopback(cfg.endpoint_url.as_deref().unwrap_or("")),
            output_formats: vec!["wav".into(), "mp3".into()],
            notes: vec!["Custom HTTP TTS API adapter (JSON or raw audio response).".into()],
        },
        TtsProviderType::CustomCli | TtsProviderType::Skill => TtsCapabilities {
            installed: cfg.executable_path.as_deref().is_some_and(|e| resolve_executable(e).is_some() || Path::new(e).is_file()),
            running: false,
            supports_voice_discovery: !cfg.voice_list_args.is_empty(),
            supports_language_discovery: false,
            supports_model_discovery: false,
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
            output_formats: vec![cfg.output_format.clone()],
            notes: vec!["Manifest-configured CLI adapter (no arbitrary shell execution).".into()],
        },
    }
}

pub async fn list_voices(
    cfg: &TtsProviderConfig,
    secrets: &SecretStore,
) -> AppResult<Vec<TtsVoice>> {
    match TtsProviderType::parse(&cfg.provider_type) {
        TtsProviderType::EdgeTts => list_edge_tts_voices(cfg).await,
        TtsProviderType::Zerotts | TtsProviderType::CustomHttp => {
            if let Some(ref url) = cfg.endpoint_url.as_ref().filter(|u| !u.trim().is_empty()) {
                return list_http_voices(url, cfg, secrets).await;
            }
            if !cfg.voice_list_args.is_empty() {
                return list_cli_voices(cfg).await;
            }
            Ok(vec![])
        }
        TtsProviderType::Piper => {
            if let Some(ref m) = cfg.model_path.as_ref().filter(|p| Path::new(p).is_file()) {
                let name = Path::new(m)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("piper-model")
                    .to_string();
                return Ok(vec![TtsVoice {
                    id: m.to_string(),
                    name,
                    language: cfg.default_language.clone(),
                    gender: None,
                    style: None,
                    local: true,
                }]);
            }
            Ok(vec![])
        }
        TtsProviderType::CustomCli | TtsProviderType::Skill | TtsProviderType::Kokoro => {
            if !cfg.voice_list_args.is_empty() {
                return list_cli_voices(cfg).await;
            }
            Ok(cfg
                .default_voice
                .as_ref()
                .filter(|v| !v.trim().is_empty())
                .map(|v| {
                    vec![TtsVoice {
                        id: v.clone(),
                        name: v.clone(),
                        language: cfg.default_language.clone(),
                        gender: None,
                        style: None,
                        local: true,
                    }]
                })
                .unwrap_or_default())
        }
    }
}

async fn list_edge_tts_voices(cfg: &TtsProviderConfig) -> AppResult<Vec<TtsVoice>> {
    let bin = resolve_bin(cfg, "edge-tts")
        .ok_or_else(|| AppError::Unavailable("edge-tts is not installed".into()))?;
    let out = tokio::time::timeout(
        Duration::from_secs(15),
        Command::new(bin)
            .arg("--list-voices")
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| AppError::Process("edge-tts --list-voices timed out".into()))??;
    if !out.status.success() {
        return Err(AppError::Process(format!(
            "edge-tts --list-voices failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut voices = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("Name") || trimmed.starts_with("---") {
            continue;
        }
        let cols: Vec<&str> = trimmed.split_whitespace().collect();
        if cols.len() < 2 {
            continue;
        }
        let id = cols[0];
        let lang = id.split('-').take(2).collect::<Vec<_>>().join("-");
        voices.push(TtsVoice {
            id: id.into(),
            name: id.into(),
            language: lang,
            gender: Some(cols[1].into()),
            style: cols.get(3).map(|s| (*s).into()),
            local: false,
        });
    }
    voices.sort_by_key(|v| (!v.language.to_ascii_lowercase().starts_with("vi"), v.id.clone()));
    Ok(voices)
}

async fn list_http_voices(
    base_url: &str,
    cfg: &TtsProviderConfig,
    secrets: &SecretStore,
) -> AppResult<Vec<TtsVoice>> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| AppError::Process(e.to_string()))?;
    let base = base_url.trim().trim_end_matches('/');
    for ep in ["/voices", "/api/voices", "/v1/audio/voices", "/v1/voices"] {
        let url = format!("{base}{ep}");
        let mut req = client.get(&url);
        req = apply_auth(req, cfg, secrets);
        let Ok(resp) = req.send().await else { continue };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(json) = resp.json::<serde_json::Value>().await else {
            continue;
        };
        let arr = json
            .as_array()
            .or_else(|| json.get("voices").and_then(|v| v.as_array()))
            .or_else(|| json.get("data").and_then(|v| v.as_array()));
        if let Some(items) = arr {
            let voices = items
                .iter()
                .filter_map(|item| {
                    if let Some(s) = item.as_str() {
                        return Some(TtsVoice {
                            id: s.into(),
                            name: s.into(),
                            language: cfg.default_language.clone(),
                            gender: None,
                            style: None,
                            local: is_loopback(base_url),
                        });
                    }
                    let id = item
                        .get("id")
                        .or_else(|| item.get("voice"))
                        .or_else(|| item.get("name"))
                        .and_then(|v| v.as_str())?;
                    let name = item.get("name").and_then(|v| v.as_str()).unwrap_or(id);
                    let lang = item
                        .get("language")
                        .or_else(|| item.get("lang"))
                        .and_then(|v| v.as_str())
                        .unwrap_or(&cfg.default_language);
                    Some(TtsVoice {
                        id: id.into(),
                        name: name.into(),
                        language: lang.into(),
                        gender: item.get("gender").and_then(|v| v.as_str()).map(String::from),
                        style: item.get("style").and_then(|v| v.as_str()).map(String::from),
                        local: is_loopback(base_url),
                    })
                })
                .collect();
            return Ok(voices);
        }
    }
    Ok(vec![])
}

async fn list_cli_voices(cfg: &TtsProviderConfig) -> AppResult<Vec<TtsVoice>> {
    let exe = cfg
        .executable_path
        .as_deref()
        .and_then(|e| resolve_executable(e).or_else(|| Path::new(e).is_file().then(|| PathBuf::from(e))))
        .ok_or_else(|| AppError::Unavailable("CLI executable not found".into()))?;
    let mut cmd = Command::new(exe);
    cmd.args(&cfg.voice_list_args).stdin(Stdio::null()).kill_on_drop(true);
    if let Some(ref wd) = cfg.working_dir.as_ref().filter(|w| !w.trim().is_empty()) {
        cmd.current_dir(wd);
    }
    let out = tokio::time::timeout(Duration::from_secs(12), cmd.output())
        .await
        .map_err(|_| AppError::Process("Voice discovery CLI timed out".into()))??;
    if !out.status.success() {
        return Ok(vec![]);
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    if let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw) {
        if let Some(arr) = json.as_array().or_else(|| json.get("voices").and_then(|v| v.as_array())) {
            return Ok(arr
                .iter()
                .filter_map(|item| {
                    let id = item.as_str().or_else(|| item.get("id").and_then(|v| v.as_str()))?;
                    let name = item.get("name").and_then(|v| v.as_str()).unwrap_or(id);
                    let lang = item.get("language").and_then(|v| v.as_str()).unwrap_or(&cfg.default_language);
                    Some(TtsVoice {
                        id: id.into(),
                        name: name.into(),
                        language: lang.into(),
                        gender: item.get("gender").and_then(|v| v.as_str()).map(String::from),
                        style: None,
                        local: true,
                    })
                })
                .collect());
        }
    }
    Ok(raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|id| TtsVoice {
            id: id.into(),
            name: id.into(),
            language: cfg.default_language.clone(),
            gender: None,
            style: None,
            local: true,
        })
        .collect())
}

#[allow(clippy::too_many_arguments)]
pub async fn synthesize(
    cfg: &TtsProviderConfig,
    secrets: &SecretStore,
    text: &str,
    voice: &str,
    language: &str,
    speed: f64,
    pitch: f64,
    volume: f64,
    target_format: &str,
    out_path: &Path,
    cancel_rx: &mut watch::Receiver<bool>,
) -> AppResult<RawSynthOutput> {
    if text.trim().is_empty() {
        return Err(AppError::Validation("Narration text cannot be empty".into()));
    }
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let kind = TtsProviderType::parse(&cfg.provider_type);
    if matches!(kind, TtsProviderType::CustomHttp)
        && !is_loopback(cfg.endpoint_url.as_deref().unwrap_or(""))
        && !cfg.external_transfer_approved
    {
        return Err(AppError::PermissionDenied(
            "External HTTP TTS provider requires user approval before transmitting narration text.".into(),
        ));
    }

    match kind {
        TtsProviderType::Zerotts | TtsProviderType::CustomHttp => {
            if let Some(ref url) = cfg.endpoint_url.as_ref().filter(|u| !u.trim().is_empty()) {
                synth_http(url, cfg, secrets, text, voice, language, speed, pitch, volume, target_format, out_path, cancel_rx).await
            } else {
                synth_cli(cfg, text, voice, language, speed, pitch, volume, target_format, out_path, cancel_rx).await
            }
        }
        TtsProviderType::EdgeTts => {
            synth_edge_tts(cfg, text, voice, speed, pitch, volume, target_format, out_path, cancel_rx).await
        }
        TtsProviderType::Piper => {
            synth_piper(cfg, text, speed, target_format, out_path, cancel_rx).await
        }
        TtsProviderType::CustomCli | TtsProviderType::Skill | TtsProviderType::Kokoro => {
            synth_cli(cfg, text, voice, language, speed, pitch, volume, target_format, out_path, cancel_rx).await
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn synth_http(
    base_url: &str,
    cfg: &TtsProviderConfig,
    secrets: &SecretStore,
    text: &str,
    voice: &str,
    language: &str,
    speed: f64,
    pitch: f64,
    volume: f64,
    target_format: &str,
    out_path: &Path,
    cancel_rx: &mut watch::Receiver<bool>,
) -> AppResult<RawSynthOutput> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(cfg.timeout_secs.clamp(5, 600)))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| AppError::Process(e.to_string()))?;

    let base = base_url.trim().trim_end_matches('/');
    let payload = serde_json::json!({
        "text": text,
        "input": text,
        "voice": voice,
        "language": language,
        "speed": speed.clamp(0.5, 2.0),
        "pitch": pitch,
        "volume": volume,
        "format": target_format,
        "response_format": target_format,
        "return_timestamps": true,
    });

    // Respect exact endpoint path if user passed one (e.g. http://host:port/tts), otherwise probe standard ZeroTTS routes.
    let parsed = reqwest::Url::parse(base)
        .map_err(|e| AppError::Validation(format!("Invalid TTS URL: {e}")))?;
    let candidates: Vec<String> = if parsed.path() != "/" && !parsed.path().is_empty() {
        vec![base.to_string()]
    } else {
        ["/tts", "/api/tts", "/synthesize", "/v1/audio/speech"]
            .iter()
            .map(|ep| format!("{base}{ep}"))
            .collect()
    };

    let mut last_err = String::new();
    for url in candidates {
        if *cancel_rx.borrow() {
            return Err(AppError::Process("TTS synthesis cancelled".into()));
        }
        let mut req = client.post(&url).json(&payload);
        req = apply_auth(req, cfg, secrets);
        let resp = tokio::select! {
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    return Err(AppError::Process("TTS synthesis cancelled".into()));
                }
                continue;
            }
            res = req.send() => res,
        };
        match resp {
            Ok(r) if r.status().as_u16() == 404 => {
                last_err = format!("404 at {url}");
                continue;
            }
            Ok(r) if !r.status().is_success() => {
                let code = r.status();
                let body = r.text().await.unwrap_or_default();
                return Err(AppError::Process(format!(
                    "TTS server error HTTP {code} from {url}: {}",
                    body.chars().take(300).collect::<String>()
                )));
            }
            Ok(r) => {
                let ctype = r
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let bytes = r.bytes().await.map_err(|e| AppError::Process(e.to_string()))?;
                if ctype.contains("application/json") || bytes.first() == Some(&b'{') {
                    let data: serde_json::Value = serde_json::from_slice(&bytes)
                        .map_err(|e| AppError::Process(format!("Invalid JSON TTS response: {e}")))?;
                    let raw_ext = data
                        .get("format")
                        .and_then(|v| v.as_str())
                        .unwrap_or(if target_format == "mp3" { "mp3" } else { "wav" });
                    let temp_path = out_path.with_extension(format!("raw.{raw_ext}"));
                    if let Some(b64) = data
                        .get("audio_base64")
                        .or_else(|| data.get("audio"))
                        .and_then(|v| v.as_str())
                    {
                        let decoded = base64::engine::general_purpose::STANDARD
                            .decode(b64.trim())
                            .map_err(|e| AppError::Process(format!("Invalid base64 audio: {e}")))?;
                        fs::write(&temp_path, decoded)?;
                    } else if let Some(src_path) = data.get("audio_path").and_then(|v| v.as_str()) {
                        let p = Path::new(src_path);
                        if !p.is_file() {
                            return Err(AppError::NotFound(format!("TTS audio_path not found: {src_path}")));
                        }
                        fs::copy(p, &temp_path)?;
                    } else {
                        return Err(AppError::Process("JSON TTS response missing audio_base64/audio/audio_path".into()));
                    }
                    let words = parse_json_words(&data);
                    let timing_source = if words.is_empty() { "none" } else { "tts_native" }.into();
                    let final_path = ensure_audio_format(&temp_path, out_path, target_format)?;
                    return Ok(RawSynthOutput {
                        audio_path: final_path,
                        format: target_format.into(),
                        timing_source,
                        words,
                    });
                } else {
                    let raw_ext = if ctype.contains("mpeg") || ctype.contains("mp3") {
                        "mp3"
                    } else if ctype.contains("ogg") {
                        "ogg"
                    } else {
                        "wav"
                    };
                    let temp_path = out_path.with_extension(format!("raw.{raw_ext}"));
                    fs::write(&temp_path, &bytes)?;
                    let final_path = ensure_audio_format(&temp_path, out_path, target_format)?;
                    return Ok(RawSynthOutput {
                        audio_path: final_path,
                        format: target_format.into(),
                        timing_source: "none".into(),
                        words: vec![],
                    });
                }
            }
            Err(e) => {
                last_err = format!("{e} at {url}");
                break;
            }
        }
    }
    Err(AppError::Unavailable(format!(
        "Failed to synthesize via TTS endpoint {base_url}: {last_err}"
    )))
}

#[allow(clippy::too_many_arguments)]
async fn synth_edge_tts(
    cfg: &TtsProviderConfig,
    text: &str,
    voice: &str,
    speed: f64,
    pitch: f64,
    volume: f64,
    target_format: &str,
    out_path: &Path,
    cancel_rx: &mut watch::Receiver<bool>,
) -> AppResult<RawSynthOutput> {
    let bin = resolve_bin(cfg, "edge-tts")
        .ok_or_else(|| AppError::Unavailable("edge-tts is not installed".into()))?;
    use std::os::unix::fs::DirBuilderExt;
    let work_dir = out_path.with_file_name(format!(".edge-{}", uuid::Uuid::new_v4()));
    fs::DirBuilder::new().mode(0o700).create(&work_dir)?;
    let work_dir = EdgeTemporaryDirectory(work_dir);
    let mp3_path = work_dir.0.join("speech.mp3");
    let vtt_path = work_dir.0.join("speech.vtt");
    let chosen_voice = if voice.trim().is_empty() {
        "vi-VN-HoaiMyNeural"
    } else {
        voice.trim()
    };
    let rate_pct = ((speed.clamp(0.5, 2.0) - 1.0) * 100.0).round() as i32;
    let rate_arg = format!("--rate={}{}%", if rate_pct >= 0 { "+" } else { "" }, rate_pct);
    let pitch_hz = pitch.round() as i32;
    let pitch_arg = format!("--pitch={}{}Hz", if pitch_hz >= 0 { "+" } else { "" }, pitch_hz);
    let vol_pct = ((volume.clamp(0.0, 2.0) - 1.0) * 100.0).round() as i32;
    let vol_arg = format!("--volume={}{}%", if vol_pct >= 0 { "+" } else { "" }, vol_pct);

    let timeout_secs = cfg.timeout_secs.clamp(10, 60);
    const MAX_ATTEMPTS: u32 = 5;
    for attempt in 1..=MAX_ATTEMPTS {
        let _ = fs::remove_file(&mp3_path);
        let _ = fs::remove_file(&vtt_path);
        let mut cmd = Command::new(&bin);
        cmd.args([
            &format!("--voice={chosen_voice}"),
            &format!("--text={text}"),
            &rate_arg,
            &pitch_arg,
            &vol_arg,
            "--write-media",
        ])
        .arg(&mp3_path)
        .arg("--write-subtitles")
        .arg(&vtt_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

        match run_cancellable_command(cmd, timeout_secs, cancel_rx, "edge-tts").await {
            Ok(()) => break,
            Err(err)
                if attempt < MAX_ATTEMPTS
                    && !*cancel_rx.borrow()
                    && is_transient_edge_error(&err) =>
            {
                let backoff = Duration::from_millis(350 * u64::from(attempt));
                tokio::select! {
                    _ = tokio::time::sleep(backoff) => {}
                    _ = cancel_rx.changed() => {
                        if *cancel_rx.borrow() {
                            return Err(AppError::Process("TTS synthesis cancelled".into()));
                        }
                    }
                }
            }
            Err(err) => return Err(err),
        }
    }
    let words = fs::read_to_string(&vtt_path)
        .map(|raw| parse_edge_vtt_timings(&raw))
        .unwrap_or_default();
    let staged_audio = work_dir.0.join("converted").with_extension(target_format);
    let final_path = ensure_audio_format(&mp3_path, &staged_audio, target_format)?;
    fs::rename(final_path, out_path)?;
    let timing_source = if words.is_empty() { "none" } else { "vtt_cue" }.into();
    Ok(RawSynthOutput {
        audio_path: out_path.to_path_buf(),
        format: target_format.into(),
        timing_source,
        words,
    })
}

async fn synth_piper(
    cfg: &TtsProviderConfig,
    text: &str,
    speed: f64,
    target_format: &str,
    out_path: &Path,
    cancel_rx: &mut watch::Receiver<bool>,
) -> AppResult<RawSynthOutput> {
    let bin = resolve_bin(cfg, "piper")
        .ok_or_else(|| AppError::Unavailable("piper executable is not installed".into()))?;
    let model = cfg
        .model_path
        .as_deref()
        .filter(|m| Path::new(m).is_file())
        .ok_or_else(|| AppError::Unavailable("Piper .onnx model path is missing or not found".into()))?;
    let wav_path = out_path.with_extension("piper.wav");
    let length_scale = (1.0 / speed.clamp(0.5, 2.0)).clamp(0.5, 2.0);
    let mut cmd = Command::new(bin);
    cmd.args(["--model", model, "--length-scale", &format!("{length_scale:.2}"), "--output_file"])
        .arg(&wav_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        use tokio::io::AsyncWriteExt;
        stdin.write_all(text.as_bytes()).await?;
    }
    wait_cancellable_child(child, cfg.timeout_secs.clamp(10, 300), cancel_rx, "piper").await?;
    let final_path = ensure_audio_format(&wav_path, out_path, target_format)?;
    Ok(RawSynthOutput {
        audio_path: final_path,
        format: target_format.into(),
        timing_source: "none".into(),
        words: vec![],
    })
}

struct EdgeTemporaryDirectory(PathBuf);

impl Drop for EdgeTemporaryDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[allow(clippy::too_many_arguments)]
async fn synth_cli(
    cfg: &TtsProviderConfig,
    text: &str,
    voice: &str,
    language: &str,
    speed: f64,
    pitch: f64,
    volume: f64,
    target_format: &str,
    out_path: &Path,
    cancel_rx: &mut watch::Receiver<bool>,
) -> AppResult<RawSynthOutput> {
    let exe_raw = cfg
        .executable_path
        .as_deref()
        .filter(|e| !e.trim().is_empty())
        .ok_or_else(|| AppError::Unavailable("TTS executablePath is not configured".into()))?;
    let exe = resolve_executable(exe_raw)
        .or_else(|| Path::new(exe_raw).is_file().then(|| PathBuf::from(exe_raw)))
        .ok_or_else(|| AppError::Unavailable(format!("TTS executable '{exe_raw}' not found")))?;

    let temp_out = out_path.with_extension(format!("cli.{}", cfg.output_format));
    let out_str = temp_out.to_string_lossy().into_owned();
    let speed_s = format!("{speed:.2}");
    let pitch_s = format!("{pitch:.1}");
    let vol_s = format!("{volume:.2}");
    let args: Vec<String> = if cfg.args_template.is_empty() {
        vec!["--text".into(), text.into(), "--voice".into(), voice.into(), "--output".into(), out_str.clone()]
    } else {
        cfg.args_template
            .iter()
            .map(|a| {
                a.replace("{text}", text)
                    .replace("{voice}", voice)
                    .replace("{lang}", language)
                    .replace("{language}", language)
                    .replace("{speed}", &speed_s)
                    .replace("{pitch}", &pitch_s)
                    .replace("{volume}", &vol_s)
                    .replace("{output}", &out_str)
                    .replace("{model}", cfg.model_path.as_deref().unwrap_or(""))
            })
            .collect()
    };

    let mut cmd = Command::new(exe);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(ref wd) = cfg.working_dir.as_ref().filter(|w| !w.trim().is_empty()) {
        cmd.current_dir(wd);
    }
    run_cancellable_command(cmd, cfg.timeout_secs.clamp(5, 600), cancel_rx, &cfg.name).await?;
    if !temp_out.is_file() {
        return Err(AppError::Process(format!(
            "TTS command '{}' succeeded but did not produce expected file {}",
            cfg.name,
            temp_out.display()
        )));
    }
    let final_path = ensure_audio_format(&temp_out, out_path, target_format)?;
    Ok(RawSynthOutput {
        audio_path: final_path,
        format: target_format.into(),
        timing_source: "none".into(),
        words: vec![],
    })
}

fn is_transient_edge_error(err: &AppError) -> bool {
    let msg = match err {
        AppError::Process(msg) | AppError::Unavailable(msg) => msg.to_ascii_lowercase(),
        _ => return false,
    };
    if [
        "not installed",
        "cancel",
        "401",
        "403",
        "unauthorized",
        "forbidden",
        "permission",
        "invalid voice",
        "no voice",
    ]
    .iter()
    .any(|blocked| msg.contains(blocked))
    {
        return false;
    }
    [
        "noaudioreceived",
        "timed out",
        "timeout",
        "clientconnector",
        "connection",
        "reset",
        "serverdisconnected",
        "wsserverhandshake",
        "429",
        "502",
        "503",
        "504",
        "eof",
        "broken pipe",
    ]
    .iter()
    .any(|marker| msg.contains(marker))
}

async fn run_cancellable_command(
    mut cmd: Command,
    timeout_secs: u64,
    cancel_rx: &mut watch::Receiver<bool>,
    label: &str,
) -> AppResult<()> {
    let child = cmd.spawn()?;
    wait_cancellable_child(child, timeout_secs, cancel_rx, label).await
}

async fn wait_cancellable_child(
    mut child: tokio::process::Child,
    timeout_secs: u64,
    cancel_rx: &mut watch::Receiver<bool>,
    label: &str,
) -> AppResult<()> {
    let stderr_task = child.stderr.take().map(|mut err| {
        tokio::spawn(async move {
            let mut chunk = [0u8; 1024];
            let mut tail = Vec::with_capacity(1024);
            loop {
                match tokio::io::AsyncReadExt::read(&mut err, &mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let keep = 1024usize;
                        if n >= keep {
                            tail.clear();
                            tail.extend_from_slice(&chunk[n - keep..n]);
                        } else {
                            let overflow = (tail.len() + n).saturating_sub(keep);
                            if overflow > 0 {
                                tail.drain(..overflow);
                            }
                            tail.extend_from_slice(&chunk[..n]);
                        }
                    }
                }
            }
            String::from_utf8_lossy(&tail).trim().to_string()
        })
    });
    let deadline = tokio::time::sleep(Duration::from_secs(timeout_secs));
    tokio::pin!(deadline);
    let status = tokio::select! {
        _ = &mut deadline => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(AppError::Process(format!("TTS provider '{label}' timed out after {timeout_secs}s")));
        }
        _ = cancel_rx.changed() => {
            if *cancel_rx.borrow() {
                let _ = child.kill().await;
                let _ = child.wait().await;
                return Err(AppError::Process("TTS synthesis cancelled".into()));
            }
            child.wait().await?
        }
        res = child.wait() => res?,
    };
    if !status.success() {
        let stderr_tail = match stderr_task {
            Some(task) => task.await.unwrap_or_default(),
            None => String::new(),
        };
        let detail = if stderr_tail.is_empty() {
            String::new()
        } else {
            format!(": {stderr_tail}")
        };
        return Err(AppError::Process(format!(
            "TTS provider '{label}' exited with status {status}{detail}"
        )));
    }
    Ok(())
}

pub fn ensure_audio_format(src: &Path, dst: &Path, target_format: &str) -> AppResult<PathBuf> {
    let src_ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let target = target_format.trim().to_ascii_lowercase();
    if src_ext == target {
        if src != dst {
            fs::rename(src, dst).or_else(|_| {
                fs::copy(src, dst)?;
                let _ = fs::remove_file(src);
                Ok::<(), std::io::Error>(())
            })?;
        }
        return Ok(dst.to_path_buf());
    }
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("ffmpeg required to convert TTS audio format".into()))?;
    let mut cmd = std::process::Command::new(ffmpeg);
    cmd.args(["-v", "error", "-y", "-i"]).arg(src);
    match target.as_str() {
        "wav" => {
            cmd.args(["-ar", "24000", "-ac", "1", "-c:a", "pcm_s16le"]);
        }
        "mp3" => {
            cmd.args(["-c:a", "libmp3lame", "-b:a", "128k"]);
        }
        "ogg" | "opus" => {
            cmd.args(["-c:a", "libopus", "-b:a", "96k"]);
        }
        _ => {}
    }
    let out = cmd.arg(dst).stdin(Stdio::null()).output()?;
    let _ = fs::remove_file(src);
    if !out.status.success() {
        return Err(AppError::Process(format!(
            "FFmpeg audio conversion failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(dst.to_path_buf())
}

pub fn parse_json_words(data: &serde_json::Value) -> Vec<TtsWordTiming> {
    let arr = data
        .get("words")
        .or_else(|| data.get("timestamps"))
        .and_then(|v| v.as_array());
    let Some(items) = arr else { return vec![] };
    items
        .iter()
        .filter_map(|w| {
            let word = w.get("word").or_else(|| w.get("text")).and_then(|v| v.as_str())?.trim();
            if word.is_empty() {
                return None;
            }
            let start_ms = w
                .get("start_ms")
                .and_then(|v| v.as_f64())
                .or_else(|| w.get("start").and_then(|v| v.as_f64()).map(|s| s * 1000.0))?
                .round() as i64;
            let end_ms = w
                .get("end_ms")
                .and_then(|v| v.as_f64())
                .or_else(|| w.get("end").and_then(|v| v.as_f64()).map(|s| s * 1000.0))?
                .round() as i64;
            Some(TtsWordTiming {
                word: word.into(),
                start_ms: start_ms.max(0),
                end_ms: end_ms.max(start_ms + 10),
                timing_source: "tts_native".into(),
            })
        })
        .collect()
}

/// Parses real timestamps emitted by `edge-tts --write-subtitles`.
/// Note: edge-tts emits SentenceBoundary or WordBoundary VTT cues; we never fabricate missing words.
pub fn parse_edge_vtt_timings(vtt: &str) -> Vec<TtsWordTiming> {
    let cues = crate::video_editor::subtitles::parse_vtt(vtt);
    cues.into_iter()
        .map(|c| TtsWordTiming {
            word: c.text.replace('\n', " ").trim().to_string(),
            start_ms: (c.start_us / 1000).max(0),
            end_ms: (c.end_us / 1000).max(c.start_us / 1000 + 10),
            timing_source: "vtt_cue".into(),
        })
        .filter(|w| !w.word.is_empty())
        .collect()
}

fn resolve_bin(cfg: &TtsProviderConfig, fallback: &str) -> Option<PathBuf> {
    if let Some(ref exe) = cfg.executable_path.as_ref().filter(|s| !s.trim().is_empty()) {
        if let Some(p) = resolve_executable(exe) {
            return Some(p);
        }
        let pb = PathBuf::from(exe);
        if pb.is_file() {
            return Some(pb);
        }
    }
    resolve_executable(fallback)
}

fn apply_auth(
    mut req: reqwest::RequestBuilder,
    cfg: &TtsProviderConfig,
    secrets: &SecretStore,
) -> reqwest::RequestBuilder {
    for (k, v) in &cfg.extra_headers {
        req = req.header(k, v);
    }
    if let Some(ref sref) = cfg.secret_ref {
        if let Ok(Some(token)) = secrets.get(sref) {
            if let Some(hdr) = cfg.auth_header.as_ref().filter(|h| !h.trim().is_empty()) {
                req = req.header(hdr.as_str(), token);
            } else {
                req = req.bearer_auth(token);
            }
        }
    }
    req
}

pub fn is_loopback(url: &str) -> bool {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
        .is_some_and(|h| h == "localhost" || h == "127.0.0.1" || h == "::1" || h == "[::1]")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn parses_edge_vtt_and_json_word_timings() {
        let vtt = "WEBVTT\n\n00:00:00.100 --> 00:00:00.450\nXin\n\n00:00:00.450 --> 00:00:00.900\nchào\n";
        let words = parse_edge_vtt_timings(vtt);
        assert_eq!(words.len(), 2);
        assert_eq!(words[0].word, "Xin");
        assert_eq!(words[0].start_ms, 100);
        assert_eq!(words[1].timing_source, "vtt_cue");

        let json = serde_json::json!({
            "words": [
                { "word": "Việt", "start_ms": 0, "end_ms": 220 },
                { "text": "Nam", "start": 0.22, "end": 0.55 }
            ]
        });
        let jw = parse_json_words(&json);
        assert_eq!(jw.len(), 2);
        assert_eq!(jw[0].timing_source, "tts_native");
        assert_eq!(jw[1].end_ms, 550);
    }

    #[tokio::test]
    async fn zerotts_http_protocol_roundtrip_and_cancellation() {
        // Explicit HTTP protocol test fixture (NOT live ZeroTTS host verification).
        if resolve_executable("ffmpeg").is_none() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("fb_ztts_proto_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("fixture.wav");
        std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=0.4", "-ar", "24000", "-ac", "1"])
            .arg(&wav).status().unwrap();
        let wav_b64 = base64::engine::general_purpose::STANDARD.encode(fs::read(&wav).unwrap());

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let body = serde_json::json!({
            "audio_base64": wav_b64,
            "format": "wav",
            "duration_ms": 400,
            "words": [
                { "word": "Xin", "start_ms": 0, "end_ms": 180 },
                { "word": "chào", "start_ms": 180, "end_ms": 400 }
            ]
        }).to_string();

        let srv = tokio::spawn(async move {
            for _ in 0..2 {
                let Ok((mut sock, _)) = listener.accept().await else { break };
                let mut buf = vec![0u8; 4096];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let (ct, payload) = if req.starts_with("GET /voices") {
                    ("application/json", r#"{"voices":[{"id":"quangminh","name":"Quang Minh","language":"vi-VN"}]}"#.to_string())
                } else if req.starts_with("POST /tts") {
                    ("application/json", body.clone())
                } else {
                    ("application/json", r#"{"ok":true}"#.to_string())
                };
                let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}", payload.len());
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        let secrets = SecretStore::new(dir.join("secrets.json"));
        let cfg = TtsProviderConfig {
            id: "z-proto".into(),
            name: "ZeroTTS Protocol Fixture".into(),
            provider_type: "zerotts".into(),
            schema_version: "1.0".into(),
            endpoint_url: Some(format!("http://127.0.0.1:{port}")),
            executable_path: None,
            working_dir: None,
            args_template: vec![],
            voice_list_args: vec![],
            model_path: None,
            start_command: vec![],
            stop_command: vec![],
            start_stop_approved: false,
            external_transfer_approved: false,
            voice_clone_consent: false,
            timeout_secs: 15,
            default_voice: Some("quangminh".into()),
            default_language: "vi-VN".into(),
            output_format: "wav".into(),
            extra_headers: Default::default(),
            auth_header: None,
            secret_ref: None,
            has_secret: false,
            is_default: false,
            enabled: true,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let voices = list_voices(&cfg, &secrets).await.unwrap();
        assert_eq!(voices[0].id, "quangminh");

        let (_tx, mut rx) = watch::channel(false);
        let out_wav = dir.join("out.wav");
        let res = synthesize(&cfg, &secrets, "Xin chào", "quangminh", "vi-VN", 1.0, 0.0, 1.0, "wav", &out_wav, &mut rx).await.unwrap();
        assert_eq!(res.timing_source, "tts_native");
        assert_eq!(res.words.len(), 2);
        assert!(res.audio_path.is_file());

        let _ = srv.await;
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    fn write_edge_script(dir: &Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("fake-edge-tts.sh");
        fs::write(&path, body).unwrap();
        let mut perms = fs::metadata(&path).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&path, perms).unwrap();
        path
    }

    #[cfg(unix)]
    fn edge_cfg(bin: &Path) -> TtsProviderConfig {
        TtsProviderConfig {
            id: "builtin-edge-tts".into(),
            name: "Edge TTS".into(),
            provider_type: "edge_tts".into(),
            schema_version: "1.0".into(),
            endpoint_url: None,
            executable_path: Some(bin.to_string_lossy().into_owned()),
            working_dir: None,
            args_template: vec![],
            voice_list_args: vec![],
            model_path: None,
            start_command: vec![],
            stop_command: vec![],
            start_stop_approved: false,
            external_transfer_approved: false,
            voice_clone_consent: false,
            timeout_secs: 15,
            default_voice: Some("vi-VN-HoaiMyNeural".into()),
            default_language: "vi-VN".into(),
            output_format: "wav".into(),
            extra_headers: Default::default(),
            auth_header: None,
            secret_ref: None,
            has_secret: false,
            is_default: false,
            enabled: true,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[cfg(unix)]
    #[test]
    fn edge_retry_classifier_rejects_auth_permission_and_permanent_errors() {
        for msg in [
            "HTTP 401 Unauthorized",
            "HTTP 403 Forbidden",
            "permission denied",
            "invalid voice foo-bar",
            "edge-tts is not installed",
            "TTS synthesis cancelled",
        ] {
            assert!(!is_transient_edge_error(&AppError::Process(msg.into())), "{msg}");
        }
        assert!(!is_transient_edge_error(&AppError::PermissionDenied("connection reset".into())));
        for msg in [
            "edge_tts.exceptions.NoAudioReceived: No audio was received",
            "HTTP 429 rate limited",
            "WSServerHandshakeError: 503",
            "request timed out",
        ] {
            assert!(is_transient_edge_error(&AppError::Process(msg.into())), "{msg}");
        }
    }

    #[tokio::test]
    async fn edge_tts_retries_transient_no_audio_and_succeeds() {
        if resolve_executable("ffmpeg").is_none() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("fb_edge_retry_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let counter = dir.join("count.txt");
        let sample = dir.join("sample.mp3");
        let st = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=0.4", "-c:a", "libmp3lame"])
            .arg(&sample)
            .status()
            .unwrap();
        assert!(st.success());
        let script = write_edge_script(
            &dir,
            &format!(
                "#!/bin/sh\n\
count=0\n\
[ -f '{counter}' ] && count=$(cat '{counter}')\n\
count=$((count + 1))\n\
echo $count > '{counter}'\n\
media=''\n\
prev=''\n\
for arg in \"$@\"; do\n\
  if [ \"$prev\" = '--write-media' ]; then media=\"$arg\"; fi\n\
  prev=\"$arg\"\n\
done\n\
if [ \"$count\" -lt 3 ]; then\n\
  echo 'edge_tts.exceptions.NoAudioReceived: No audio was received.' >&2\n\
  exit 1\n\
fi\n\
cp '{sample}' \"$media\"\n",
                counter = counter.display(),
                sample = sample.display(),
            ),
        );
        let cfg = edge_cfg(&script);
        let (_tx, mut rx) = watch::channel(false);
        let out_wav = dir.join("out.wav");
        let res = synth_edge_tts(&cfg, "Aeri thức giấc.", "vi-VN-HoaiMyNeural", 1.0, 0.0, 1.0, "wav", &out_wav, &mut rx).await.unwrap();
        assert!(res.audio_path.is_file());
        assert_eq!(fs::read_to_string(&counter).unwrap().trim(), "3");
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn edge_tts_stops_after_bounded_retries() {
        let dir = std::env::temp_dir().join(format!("fb_edge_bound_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let counter = dir.join("count.txt");
        let script = write_edge_script(
            &dir,
            &format!(
                "#!/bin/sh\n\
count=0\n\
[ -f '{counter}' ] && count=$(cat '{counter}')\n\
count=$((count + 1))\n\
echo $count > '{counter}'\n\
echo 'edge_tts.exceptions.NoAudioReceived: No audio was received.' >&2\n\
exit 1\n",
                counter = counter.display(),
            ),
        );
        let cfg = edge_cfg(&script);
        let (_tx, mut rx) = watch::channel(false);
        let out_wav = dir.join("out.wav");
        let err = synth_edge_tts(&cfg, "Aeri thức giấc.", "vi-VN-HoaiMyNeural", 1.0, 0.0, 1.0, "wav", &out_wav, &mut rx).await;
        assert!(err.is_err());
        assert_eq!(fs::read_to_string(&counter).unwrap().trim(), "5");
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn edge_tts_cancellation_aborts_retry_backoff() {
        let dir = std::env::temp_dir().join(format!("fb_edge_cancel_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let counter = dir.join("count.txt");
        let script = write_edge_script(
            &dir,
            &format!(
                "#!/bin/sh\n\
count=0\n\
[ -f '{counter}' ] && count=$(cat '{counter}')\n\
count=$((count + 1))\n\
echo $count > '{counter}'\n\
echo 'edge_tts.exceptions.NoAudioReceived: No audio was received.' >&2\n\
exit 1\n",
                counter = counter.display(),
            ),
        );
        let cfg = edge_cfg(&script);
        let (tx, mut rx) = watch::channel(false);
        let cancel_task = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(80)).await;
            let _ = tx.send(true);
        });
        let out_wav = dir.join("out.wav");
        let started = std::time::Instant::now();
        let err = synth_edge_tts(&cfg, "Aeri thức giấc.", "vi-VN-HoaiMyNeural", 1.0, 0.0, 1.0, "wav", &out_wav, &mut rx).await;
        let _ = cancel_task.await;
        let Err(err) = err else {
            panic!("expected cancellation error");
        };
        assert!(err.to_string().to_lowercase().contains("cancel"), "unexpected error: {err}");
        let count: u32 = fs::read_to_string(&counter).unwrap().trim().parse().unwrap();
        assert!(count < 5, "Expected cancel to stop retries before 5, got {count}");
        assert!(started.elapsed() < Duration::from_secs(3));
        let _ = fs::remove_dir_all(&dir);
    }
}
