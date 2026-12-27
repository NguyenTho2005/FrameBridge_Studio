use crate::agents::discovery::run_quick;
use crate::db::models::AgentProfile;
use crate::paths::{resolve_executable, SecretStore};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use std::time::Instant;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredModel {
    pub id: String,
    pub name: String,
    pub provider: Option<String>,
    pub is_default: bool,
    pub context_window: Option<u64>,
    pub source: String,
    #[serde(default)]
    pub reasoning_efforts: Vec<String>, // "cli" | "api" | "config" | "manual"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDiscoveryResult {
    pub status: String, // "ok" | "auth_required" | "unsupported" | "error"
    pub models: Vec<DiscoveredModel>,
    pub default_model: Option<String>,
    pub message: Option<String>,
    pub fetched_at: String,
}

type CatalogSlot = Arc<tokio::sync::Mutex<Option<(Instant, ModelDiscoveryResult)>>>;
static CATALOGS: OnceLock<Mutex<HashMap<String, CatalogSlot>>> = OnceLock::new();

pub fn invalidate_catalog(profile_id: &str) {
    if let Some(cache) = CATALOGS.get() {
        cache
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(profile_id);
    }
}

pub async fn catalog_for_profile(
    profile: &AgentProfile,
    secrets: &SecretStore,
    refresh: bool,
) -> ModelDiscoveryResult {
    let slot = {
        let mut cache = CATALOGS
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if cache.len() >= 128 && !cache.contains_key(&profile.id) {
            cache.clear();
        }
        cache.entry(profile.id.clone()).or_default().clone()
    };
    let mut cached = slot.lock().await;
    if !refresh {
        if let Some((_, result)) = cached
            .as_ref()
            .filter(|(time, _)| time.elapsed() < Duration::from_secs(300))
        {
            return result.clone();
        }
    }
    let result = discover_models_for_profile(profile, secrets, refresh).await;
    *cached = Some((Instant::now(), result.clone()));
    result
}

pub async fn discover_models_for_profile(
    profile: &AgentProfile,
    secrets: &SecretStore,
    refresh: bool,
) -> ModelDiscoveryResult {
    let mut result = match profile.adapter_kind.as_str() {
        "opencode" => discover_opencode_models(profile, refresh).await,
        "gemini" => discover_gemini_models(profile).await,
        "custom_http" => discover_http_models(profile, secrets, None).await,
        "codex" => discover_codex_models(profile).await,
        "claude" => discover_config_only_models(
            "Claude Code",
            read_claude_default_model().or_else(|| profile.default_model.clone()),
            "Claude Code does not expose a non-interactive model-listing CLI command. Use the configured default model, add manual model IDs, or run `claude` in the integrated terminal.",
        ),
        "agy" => discover_agy_models(profile).await,
        "custom_rpc" if profile.adapter_options.as_ref().and_then(|options| options.rpc.as_ref()).and_then(|rpc| rpc.models_method.as_ref()).is_some() =>
            discover_custom_models(profile, true).await,
        "custom_cli" | "custom_pty" if profile.adapter_options.as_ref().is_some_and(|opts| !opts.models_args.is_empty()) =>
            discover_custom_models(profile, false).await,
        _ => discover_config_only_models(
            &profile.name,
            profile.default_model.clone(),
            "This agent profile does not expose automatic model discovery. Add manual model IDs or leave blank to use the agent's default model.",
        ),
    };

    merge_manual_and_default_models(&mut result, profile);
    result
}

async fn discover_custom_models(profile: &AgentProfile, rpc: bool) -> ModelDiscoveryResult {
    let mut result = discover_config_only_models(
        &profile.name,
        profile.default_model.clone(),
        "Adapter catalog unavailable",
    );
    let values = if rpc {
        crate::agents::adapters::declarative::list_models(profile)
            .await
            .map_err(|error| error.to_string())
    } else {
        let executable = crate::agents::adapters::resolve_profile_bin(profile, "");
        let options = profile.adapter_options.clone().unwrap_or_default();
        let profile = profile.clone();
        tokio::task::spawn_blocking(move || {
            let args: Vec<_> = options.models_args.iter().map(String::as_str).collect();
            let output = crate::agents::discovery::run_profile_probe(
                &profile.adapter_kind, Some(&profile),
                &executable.map_err(|error| error.to_string())?,
                &args,
                options.working_directory.as_deref().map(Path::new),
                Duration::from_secs(15),
            )
            .ok_or("Adapter catalog command did not complete")?;
            if !output.success {
                return Err(first_meaningful_line(&output.stderr)
                    .unwrap_or_else(|| "Catalog command failed".into()));
            }
            Ok(serde_json::from_str(&output.stdout).unwrap_or_else(|_| {
                serde_json::json!(output
                    .stdout
                    .lines()
                    .filter(|line| !line.trim().is_empty())
                    .map(str::trim)
                    .collect::<Vec<_>>())
            }))
        })
        .await
        .unwrap_or_else(|error| Err(error.to_string()))
    };
    match values {
        Ok(value) => {
            let values = value.as_array().or_else(|| value["data"].as_array());
            result.models = values
                .into_iter()
                .flatten()
                .filter_map(|entry| {
                    let id = entry.as_str().or_else(|| entry["id"].as_str())?;
                    Some(DiscoveredModel {
                        id: id.into(),
                        name: entry["name"].as_str().unwrap_or(id).into(),
                        provider: entry["provider"].as_str().map(str::to_owned),
                        is_default: entry["isDefault"] == true,
                        context_window: None,
                        source: if rpc { "rpc" } else { "cli" }.into(),
                        reasoning_efforts: vec![],
                    })
                })
                .collect();
            result.status = "ok".into();
            result.message = None;
        }
        Err(error) => {
            result.status = "error".into();
            result.message = Some(error);
        }
    }
    result
}

async fn discover_codex_models(profile: &AgentProfile) -> ModelDiscoveryResult {
    let catalog = crate::agents::adapters::codex_rpc::list_models(profile).await;
    let mut result = discover_config_only_models(
        "Codex",
        read_codex_default_model().or_else(|| profile.default_model.clone()),
        "Catalog access does not establish permission to invoke a model.",
    );
    match catalog {
        Ok(models) => {
            result.models = models
                .into_iter()
                .filter_map(|model| {
                    let id = model["model"].as_str().or_else(|| model["id"].as_str())?;
                    Some(DiscoveredModel {
                        id: id.into(),
                        name: model["displayName"].as_str().unwrap_or(id).into(),
                        provider: Some("Codex".into()),
                        is_default: model["isDefault"] == true,
                        context_window: None,
                        source: "rpc".into(),
                        reasoning_efforts: model["supportedReasoningEfforts"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|effort| {
                                effort["reasoningEffort"].as_str().map(str::to_owned)
                            })
                            .collect(),
                    })
                })
                .collect();
            if result.default_model.is_none() {
                result.default_model = result
                    .models
                    .iter()
                    .find(|model| model.is_default)
                    .map(|model| model.id.clone());
            }
            result.status = "ok".into();
            result.message =
                Some("Catalog entries require a successful turn to verify access.".into());
        }
        Err(error) => {
            result.status = "error".into();
            result.message = Some(error.to_string());
        }
    }
    result
}

fn parse_agy_catalog(text: &str) -> Vec<DiscoveredModel> {
    text.lines()
        .filter_map(|line| {
            let (id, name) = line.split_once('\t')?;
            let (id, name) = (id.trim(), name.trim());
            if id.is_empty() || name.is_empty() || id.chars().any(char::is_whitespace) {
                return None;
            }
            Some(DiscoveredModel {
                id: id.into(),
                name: name.into(),
                provider: Some("Antigravity".into()),
                is_default: false,
                context_window: None,
                source: "cli".into(),
                reasoning_efforts: vec![],
            })
        })
        .collect()
}

async fn discover_agy_models(profile: &AgentProfile) -> ModelDiscoveryResult {
    let mut result = discover_config_only_models(
        "Antigravity",
        profile.default_model.clone(),
        "Could not read the Antigravity catalog.",
    );
    result.status = "error".into();
    let Ok(bin) = crate::agents::adapters::resolve_profile_bin(profile, "agy") else {
        return result;
    };
    if let Ok(Some(output)) = tokio::task::spawn_blocking(move || {
        run_quick(&bin, &["--no-server", "models"], Duration::from_secs(20))
    })
    .await
    {
        if output.success {
            result.models = parse_agy_catalog(&output.stdout);
            if !result.models.is_empty() {
                result.status = "ok".into();
                result.message = None;
            }
        } else {
            let combined = format!("{}\n{}", output.stderr, output.stdout);
            if is_auth_failure_text(&combined) {
                result.status = "auth_required".into();
            }
            result.message = first_meaningful_line(&combined).or(result.message);
        }
    }
    result
}

async fn discover_opencode_models(profile: &AgentProfile, refresh: bool) -> ModelDiscoveryResult {
    let bin = profile
        .executable_path
        .as_deref()
        .and_then(resolve_executable)
        .or_else(|| resolve_executable("opencode"));
    let Some(bin) = bin else {
        return ModelDiscoveryResult {
            status: "error".into(),
            models: Vec::new(),
            default_model: profile.default_model.clone(),
            message: Some(
                "OpenCode executable not found. Configure its path in Agent Settings.".into(),
            ),
            fetched_at: Utc::now().to_rfc3339(),
        };
    };

    let res = tokio::task::spawn_blocking(move || {
        let args: Vec<&str> = if refresh {
            vec!["models", "--refresh"]
        } else {
            vec!["models"]
        };
        run_quick(&bin, &args, Duration::from_secs(12))
    })
    .await
    .ok()
    .flatten();

    let Some(output) = res else {
        return ModelDiscoveryResult {
            status: "error".into(),
            models: Vec::new(),
            default_model: profile.default_model.clone(),
            message: Some("Timed out or failed while executing `opencode models`.".into()),
            fetched_at: Utc::now().to_rfc3339(),
        };
    };

    let combined = format!("{}\n{}", output.stdout, output.stderr);
    if is_auth_failure_text(&combined) {
        return ModelDiscoveryResult {
            status: "auth_required".into(),
            models: Vec::new(),
            default_model: profile.default_model.clone(),
            message: Some(
                "OpenCode requires provider authentication. Open the integrated terminal and run `opencode providers` or `opencode` to authenticate."
                    .into(),
            ),
            fetched_at: Utc::now().to_rfc3339(),
        };
    }

    let models = parse_opencode_models_output(&output.stdout);
    if models.is_empty() && !output.success {
        return ModelDiscoveryResult {
            status: "error".into(),
            models,
            default_model: profile.default_model.clone(),
            message: Some(
                first_meaningful_line(&combined)
                    .unwrap_or_else(|| "OpenCode `models` command returned no models.".into()),
            ),
            fetched_at: Utc::now().to_rfc3339(),
        };
    }

    let default_model = read_opencode_default_model().or_else(|| profile.default_model.clone());
    let msg = if models.is_empty() {
        Some("OpenCode returned an empty model list. Connect a provider via `opencode providers` in the integrated terminal or add a manual model ID.".into())
    } else {
        None
    };

    ModelDiscoveryResult {
        status: "ok".into(),
        models,
        default_model,
        message: msg,
        fetched_at: Utc::now().to_rfc3339(),
    }
}

async fn discover_gemini_models(profile: &AgentProfile) -> ModelDiscoveryResult {
    let bin = profile
        .executable_path
        .as_deref()
        .and_then(resolve_executable)
        .or_else(|| resolve_executable("gemini"));
    let Some(bin) = bin else {
        return ModelDiscoveryResult {
            status: "error".into(),
            models: Vec::new(),
            default_model: profile.default_model.clone(),
            message: Some("Gemini CLI executable not found.".into()),
            fetched_at: Utc::now().to_rfc3339(),
        };
    };

    let res = tokio::task::spawn_blocking(move || {
        run_quick(&bin, &["--list-models"], Duration::from_secs(12))
    })
    .await
    .ok()
    .flatten();

    let Some(output) = res else {
        return ModelDiscoveryResult {
            status: "error".into(),
            models: Vec::new(),
            default_model: profile.default_model.clone(),
            message: Some("Timed out or failed while executing `gemini --list-models`.".into()),
            fetched_at: Utc::now().to_rfc3339(),
        };
    };

    let combined = format!("{}\n{}", output.stdout, output.stderr);
    if is_auth_failure_text(&combined) {
        return ModelDiscoveryResult {
            status: "auth_required".into(),
            models: Vec::new(),
            default_model: profile.default_model.clone(),
            message: Some(
                "Gemini CLI authentication required. Launch `gemini` in the integrated terminal to complete sign-in or set GEMINI_API_KEY."
                    .into(),
            ),
            fetched_at: Utc::now().to_rfc3339(),
        };
    }

    let models = parse_gemini_models_output(&output.stdout);
    if models.is_empty() && !output.success {
        return ModelDiscoveryResult {
            status: "unsupported".into(),
            models: Vec::new(),
            default_model: profile.default_model.clone(),
            message: Some(
                first_meaningful_line(&combined).unwrap_or_else(|| {
                    "Gemini CLI `--list-models` did not return models. Use agent default or manual model ID.".into()
                }),
            ),
            fetched_at: Utc::now().to_rfc3339(),
        };
    }

    ModelDiscoveryResult {
        status: "ok".into(),
        models,
        default_model: profile.default_model.clone(),
        message: None,
        fetched_at: Utc::now().to_rfc3339(),
    }
}

pub(crate) async fn discover_http_models(
    profile: &AgentProfile,
    secrets: &SecretStore,
    override_token: Option<&str>,
) -> ModelDiscoveryResult {
    let Some(ref endpoint) = profile.endpoint_url else {
        return ModelDiscoveryResult {
            status: "error".into(),
            models: Vec::new(),
            default_model: profile.default_model.clone(),
            message: Some("No API endpoint URL configured for this HTTP agent.".into()),
            fetched_at: Utc::now().to_rfc3339(),
        };
    };

    let path = profile
        .adapter_options
        .as_ref()
        .and_then(|options| options.models_path.as_deref())
        .unwrap_or("models");
    let url = match crate::agents::adapters::custom_http::endpoint(endpoint, path) {
        Ok(url) => url,
        Err(error) => {
            let mut result = discover_config_only_models(
                &profile.name,
                profile.default_model.clone(),
                &error.to_string(),
            );
            result.status = "error".into();
            return result;
        }
    };
    let token = override_token
        .filter(|key| !key.trim().is_empty())
        .map(str::to_owned)
        .or_else(|| {
            profile
                .secret_ref
                .as_deref()
                .and_then(|k| secrets.get(k).ok().flatten())
        });

    let client = match reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return ModelDiscoveryResult {
                status: "error".into(),
                models: Vec::new(),
                default_model: profile.default_model.clone(),
                message: Some(format!("HTTP client initialization error: {e}")),
                fetched_at: Utc::now().to_rfc3339(),
            };
        }
    };

    let mut req = client.get(url.clone());
    if let Some(ref key) = token {
        req = req.bearer_auth(key);
    }

    match req.send().await {
        Ok(resp) => {
            let status_code = resp.status();
            if status_code.as_u16() == 401 || status_code.as_u16() == 403 {
                return ModelDiscoveryResult {
                    status: "auth_required".into(),
                    models: Vec::new(),
                    default_model: profile.default_model.clone(),
                    message: Some(format!(
                        "Endpoint returned HTTP {status_code}: check API key."
                    )),
                    fetched_at: Utc::now().to_rfc3339(),
                };
            }
            if !status_code.is_success() {
                return ModelDiscoveryResult {
                    status: "error".into(),
                    models: Vec::new(),
                    default_model: profile.default_model.clone(),
                    message: Some(format!("Endpoint returned HTTP {status_code} for {url}")),
                    fetched_at: Utc::now().to_rfc3339(),
                };
            }
            match resp.json::<serde_json::Value>().await {
                Ok(json) => {
                    let mut models = Vec::new();
                    if let Some(arr) = json.get("data").and_then(|v| v.as_array()) {
                        for item in arr {
                            if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                                let provider = item
                                    .get("owned_by")
                                    .and_then(|v| v.as_str())
                                    .map(|s| s.to_string())
                                    .or_else(|| id.split_once('/').map(|(p, _)| p.to_string()));
                                models.push(DiscoveredModel {
                                    id: id.to_string(),
                                    name: id.to_string(),
                                    provider,
                                    is_default: false,
                                    context_window: item
                                        .get("context_length")
                                        .and_then(|v| v.as_u64()),
                                    source: "api".into(),
                                    reasoning_efforts: vec![],
                                });
                            }
                        }
                    }
                    ModelDiscoveryResult {
                        status: "ok".into(),
                        models,
                        default_model: profile.default_model.clone(),
                        message: None,
                        fetched_at: Utc::now().to_rfc3339(),
                    }
                }
                Err(e) => ModelDiscoveryResult {
                    status: "error".into(),
                    models: Vec::new(),
                    default_model: profile.default_model.clone(),
                    message: Some(format!("Invalid JSON response from {url}: {e}")),
                    fetched_at: Utc::now().to_rfc3339(),
                },
            }
        }
        Err(e) => ModelDiscoveryResult {
            status: "error".into(),
            models: Vec::new(),
            default_model: profile.default_model.clone(),
            message: Some(format!("Failed to connect to {url}: {e}")),
            fetched_at: Utc::now().to_rfc3339(),
        },
    }
}

fn discover_config_only_models(
    _label: &str,
    default_model: Option<String>,
    explanation: &str,
) -> ModelDiscoveryResult {
    let mut models = Vec::new();
    if let Some(ref def) = default_model {
        let provider = def.split_once('/').map(|(p, _)| p.to_string());
        models.push(DiscoveredModel {
            id: def.clone(),
            name: def.clone(),
            provider,
            is_default: true,
            context_window: None,
            source: "config".into(),
            reasoning_efforts: vec![],
        });
    }
    ModelDiscoveryResult {
        status: "unsupported".into(),
        models,
        default_model,
        message: Some(explanation.to_string()),
        fetched_at: Utc::now().to_rfc3339(),
    }
}

fn merge_manual_and_default_models(result: &mut ModelDiscoveryResult, profile: &AgentProfile) {
    let mut seen: HashSet<String> = result.models.iter().map(|m| m.id.clone()).collect();

    if let Some(ref def_id) = result.default_model {
        for m in &mut result.models {
            if &m.id == def_id {
                m.is_default = true;
            }
        }
        if !def_id.trim().is_empty() && !seen.contains(def_id) {
            let provider = def_id.split_once('/').map(|(p, _)| p.to_string());
            result.models.insert(
                0,
                DiscoveredModel {
                    id: def_id.clone(),
                    name: def_id.clone(),
                    provider,
                    is_default: true,
                    context_window: None,
                    source: "config".into(),
                    reasoning_efforts: vec![],
                },
            );
            seen.insert(def_id.clone());
        }
    }

    for manual_id in &profile.manual_models {
        let trimmed = manual_id.trim();
        if trimmed.is_empty() || seen.contains(trimmed) {
            continue;
        }
        let provider = trimmed.split_once('/').map(|(p, _)| p.to_string());
        result.models.push(DiscoveredModel {
            id: trimmed.to_string(),
            name: trimmed.to_string(),
            provider,
            is_default: result.default_model.as_deref() == Some(trimmed),
            context_window: None,
            source: "manual".into(),
            reasoning_efforts: vec![],
        });
        seen.insert(trimmed.to_string());
    }
}

pub fn parse_opencode_models_output(stdout: &str) -> Vec<DiscoveredModel> {
    let mut models = Vec::new();
    let mut seen = HashSet::new();

    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("EROFS:")
            || trimmed.starts_with("INFO")
            || trimmed.starts_with("DEBUG")
            || trimmed.starts_with("WARN")
            || trimmed.starts_with("ERROR")
        {
            continue;
        }
        // opencode models emits lines like `provider/model-id` (or with trailing description/columns)
        let first_token = trimmed.split_whitespace().next().unwrap_or("");
        if first_token.contains('/')
            && !first_token.starts_with('/')
            && !first_token.contains("://")
            && seen.insert(first_token.to_string())
        {
            let (provider, name) = first_token
                .split_once('/')
                .map(|(p, n)| (Some(p.to_string()), n.to_string()))
                .unwrap_or((None, first_token.to_string()));
            models.push(DiscoveredModel {
                id: first_token.to_string(),
                name,
                provider,
                is_default: false,
                context_window: None,
                source: "cli".into(),
                reasoning_efforts: vec![],
            });
        }
    }
    models
}

pub fn parse_gemini_models_output(stdout: &str) -> Vec<DiscoveredModel> {
    let mut models = Vec::new();
    let mut seen = HashSet::new();
    for line in stdout.lines() {
        let trimmed = line
            .trim()
            .trim_start_matches('-')
            .trim_start_matches('*')
            .trim();
        if trimmed.is_empty() {
            continue;
        }
        let token = trimmed.split_whitespace().next().unwrap_or("");
        if (token == "auto" || token.starts_with("gemini-")) && seen.insert(token.to_string()) {
            models.push(DiscoveredModel {
                id: token.to_string(),
                name: trimmed
                    .split_once(" (")
                    .and_then(|(_, label)| label.strip_suffix(')'))
                    .unwrap_or(token)
                    .into(),
                provider: Some("google".into()),
                is_default: token == "auto",
                context_window: None,
                source: "cli".into(),
                reasoning_efforts: vec![],
            });
        }
    }
    models
}

fn is_auth_failure_text(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("not authenticated")
        || lower.contains("authentication required")
        || lower.contains("please login")
        || lower.contains("api key missing")
        || lower.contains("unauthorized")
        || lower.contains("invalid api key")
        || lower.contains("run `codex login`")
}

fn first_meaningful_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("at "))
        .map(|s| s.chars().take(240).collect())
}

fn read_opencode_default_model() -> Option<String> {
    let home = dirs::home_dir()?;
    for candidate in [
        home.join(".config/opencode/opencode.json"),
        home.join(".config/opencode/config.json"),
    ] {
        if let Some(m) = read_json_string_field(&candidate, "model") {
            return Some(m);
        }
    }
    None
}

fn read_codex_default_model() -> Option<String> {
    let path = dirs::home_dir()?.join(".codex/config.toml");
    let raw = fs::read_to_string(path).ok()?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some((key, value)) = trimmed
            .split_once('=')
            .filter(|(key, _)| key.trim() == "model")
        {
            let _ = key;
            let val = value.trim().trim_matches('"').trim_matches('\'');
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

fn read_claude_default_model() -> Option<String> {
    let home = dirs::home_dir()?;
    read_json_string_field(&home.join(".claude/settings.json"), "model")
}

fn read_json_string_field(path: &Path, key: &str) -> Option<String> {
    let raw = fs::read_to_string(path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    val.get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_opencode_models_without_noise() {
        let sample = "
INFO loading providers
anthropic/claude-sonnet-4-5
openai/gpt-4.1
google/gemini-2.5-pro
/some/filesystem/path
";
        let models = parse_opencode_models_output(sample);
        assert_eq!(models.len(), 3);
        assert_eq!(models[0].provider.as_deref(), Some("anthropic"));
        assert_eq!(models[1].id, "openai/gpt-4.1");
    }

    #[test]
    fn unsupported_discovery_returns_honest_status_and_manual_models() {
        let profile = AgentProfile {
            deadline_policy: None,
            adapter_options: None,
            id: "p1".into(),
            name: "Codex".into(),
            adapter_kind: "codex".into(),
            executable_path: None,
            args: vec![],
            input_mode: "arg".into(),
            model_arg_flag: Some("-m".into()),
            env: Default::default(),
            working_dir_override: None,
            timeout_secs: 300,
            endpoint_url: None,
            secret_ref: None,
            has_secret: false,
            default_model: None,
            last_used_model: None,
            manual_models: vec!["o4-mini".into()],
            is_default: false,
            created_at: "".into(),
            updated_at: "".into(),
        };
        let mut res = discover_config_only_models("Codex", None, "unsupported");
        merge_manual_and_default_models(&mut res, &profile);
        assert_eq!(res.status, "unsupported");
        assert_eq!(res.models.len(), 1);
        assert_eq!(res.models[0].id, "o4-mini");
        assert_eq!(res.models[0].source, "manual");
    }
}
