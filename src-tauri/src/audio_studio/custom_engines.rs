//! Custom Audio Engine Manifest loader & validator (zero rebuild required).
//! Never executes arbitrary install scripts or shell strings.
use super::types::CustomAudioEngineManifest;
use crate::error::{AppError, AppResult};
use std::fs;
use std::path::Path;

pub const CUSTOM_AUDIO_ENGINE_SCHEMA: &str = "1.0";

pub fn custom_engines_dir(config_dir: &Path) -> std::path::PathBuf {
    config_dir.join("audio-engines")
}

pub fn validate_custom_engine(m: &CustomAudioEngineManifest) -> AppResult<()> {
    if m.schema_version.trim() != CUSTOM_AUDIO_ENGINE_SCHEMA {
        return Err(AppError::Validation(format!(
            "Unsupported schemaVersion '{}'; expected '{CUSTOM_AUDIO_ENGINE_SCHEMA}'",
            m.schema_version
        )));
    }
    if m.id.trim().is_empty() || m.name.trim().is_empty() {
        return Err(AppError::Validation("Engine id and name are required.".into()));
    }
    if !matches!(m.transport.as_str(), "cli" | "http" | "json_rpc" | "mcp") {
        return Err(AppError::Validation(format!(
            "Unsupported transport '{}'. Use cli | http | json_rpc | mcp",
            m.transport
        )));
    }
    if let Some(ref exe) = m.executable_path {
        if exe.contains([';', '|', '&', '`', '\n', '\0']) {
            return Err(AppError::Validation("Invalid shell metacharacters in executablePath.".into()));
        }
    }
    if let Some(ref url) = m.endpoint_url {
        if !url.trim().is_empty() {
            let parsed = reqwest::Url::parse(url.trim())
                .map_err(|e| AppError::Validation(format!("Invalid endpointUrl: {e}")))?;
            if !matches!(parsed.scheme(), "http" | "https") {
                return Err(AppError::Validation("endpointUrl must use http:// or https://".into()));
            }
        }
    }
    if m.transport == "http" && m.endpoint_url.as_deref().unwrap_or("").trim().is_empty() {
        return Err(AppError::Validation("HTTP custom engine requires endpointUrl.".into()));
    }
    if matches!(m.transport.as_str(), "cli" | "mcp" | "json_rpc")
        && m.executable_path.as_deref().unwrap_or("").trim().is_empty()
    {
        return Err(AppError::Validation("CLI/RPC/MCP custom engine requires executablePath.".into()));
    }
    if m.timeout_secs == 0 || m.timeout_secs > 1800 {
        return Err(AppError::Validation("timeoutSecs must be between 1 and 1800.".into()));
    }
    Ok(())
}

pub fn list_custom_engines(config_dir: &Path) -> Vec<CustomAudioEngineManifest> {
    let dir = custom_engines_dir(config_dir);
    let Ok(entries) = fs::read_dir(dir) else {
        return vec![];
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&p) else { continue };
        let Ok(m) = serde_json::from_str::<CustomAudioEngineManifest>(&raw) else { continue };
        if validate_custom_engine(&m).is_ok() {
            out.push(m);
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub fn import_custom_engine(config_dir: &Path, raw_json: &str) -> AppResult<CustomAudioEngineManifest> {
    let m: CustomAudioEngineManifest = serde_json::from_str(raw_json)
        .map_err(|e| AppError::Validation(format!("Invalid custom engine manifest JSON: {e}")))?;
    validate_custom_engine(&m)?;
    let dir = custom_engines_dir(config_dir);
    fs::create_dir_all(&dir)?;
    let safe_id: String = m
        .id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let dst = dir.join(format!("{safe_id}.json"));
    fs::write(dst, serde_json::to_string_pretty(&m)?)?;
    Ok(m)
}

pub fn delete_custom_engine(config_dir: &Path, id: &str) -> AppResult<bool> {
    let dir = custom_engines_dir(config_dir);
    let safe_id: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let p = dir.join(format!("{safe_id}.json"));
    if p.is_file() {
        fs::remove_file(p)?;
        return Ok(true);
    }
    Ok(false)
}
