pub mod acp;
pub mod agy;
pub mod claude;
pub mod codex;
pub mod codex_rpc;
pub mod contract;
pub mod custom_cli;
#[cfg(target_os = "linux")]
mod custom_cli_sandbox;
pub mod custom_http;
pub mod declarative;
pub mod gemini;
pub mod opencode;
pub mod rpc;
pub mod xkiro;

use crate::db::models::AgentProfile;
use crate::error::AppResult;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskMode {
    #[default]
    Chat,
    Plan,
    Generate,
    Edit,
    Review,
}

impl TaskMode {
    pub fn expects_changes(self) -> bool {
        matches!(self, Self::Generate | Self::Edit)
    }

    pub fn uses_project_context(self) -> bool {
        !matches!(self, Self::Chat)
    }
}

#[derive(Debug, Clone)]
pub struct AgentInvocationRequest {
    pub profile: AgentProfile,
    pub mode: TaskMode,
    pub full_access: bool,
    pub project_dir: PathBuf,
    pub prompt: String,
    pub history: Vec<(String, String)>,
    pub model_id: Option<String>,
    pub reasoning_effort: Option<String>,
    pub attachments: Vec<String>,
    pub external_session_id: Option<String>,
    pub prompt_file_path: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct BuiltCliCommand {
    pub executable: PathBuf,
    pub args: Vec<String>,
    pub stdin_payload: Option<String>,
    pub extra_env: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
pub enum ParsedAgentLine {
    Reconnecting(u8),
    Recovering,
    TextDelta(String),
    AssistantMessage(String),
    ToolCall(String),
    ToolResult(String),
    Progress(String),
    Usage(serde_json::Value),
    Log(String),
    SessionId(String),
    AwaitingPermission(String),
    Approval { id: String, detail: String },
    PermissionDenied(String),
    Error(String),
}

fn reconnect_delay(attempt: u8) -> std::time::Duration {
    let jitter = u64::from(uuid::Uuid::new_v4().as_bytes()[0]);
    std::time::Duration::from_millis((500 << attempt.min(2)) + jitter)
}

pub fn build_cli_command(req: &AgentInvocationRequest) -> AppResult<BuiltCliCommand> {
    match req.profile.adapter_kind.as_str() {
        "opencode" => opencode::build_command(req),
        "codex" => codex::build_command(req),
        "claude" => claude::build_command(req),
        "gemini" => gemini::build_command(req),
        "agy" => agy::build_command(req),
        "xkiro" => xkiro::build_command(req),
        "custom_cli" => custom_cli::build_command(req),
        other => Err(crate::error::AppError::Validation(format!(
            "Adapter '{other}' does not use CLI command builder"
        ))),
    }
}

pub fn parse_agent_stdout_line(adapter_kind: &str, line: &str) -> Vec<ParsedAgentLine> {
    match adapter_kind {
        "opencode" => opencode::parse_line(line),
        "codex" => codex::parse_line(line),
        "claude" => claude::parse_line(line),
        "gemini" => gemini::parse_line(line),
        "agy" => agy::parse_line(line),
        _ => parse_plain_line(line),
    }
}

pub fn parse_plain_line(line: &str) -> Vec<ParsedAgentLine> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return vec![];
    }
    if detect_permission_denied(trimmed) {
        return vec![ParsedAgentLine::PermissionDenied(trimmed.to_string())];
    }
    if detect_awaiting_permission(trimmed) {
        return vec![ParsedAgentLine::AwaitingPermission(trimmed.to_string())];
    }
    vec![ParsedAgentLine::TextDelta(format!("{line}\n"))]
}

pub fn detect_permission_denied(text: &str) -> bool {
    let l = text.to_lowercase();
    l.contains("permission denied")
        || l.contains("approval denied")
        || l.contains("tool call rejected")
        || l.contains("user denied")
        || l.contains("operation not permitted")
        || l.contains("not allowed to access")
}

pub fn detect_awaiting_permission(text: &str) -> bool {
    let l = text.to_lowercase();
    l.contains("awaiting permission")
        || l.contains("permission required")
        || l.contains("requires approval")
        || l.contains("allow tool")
        || l.contains("approve this action")
}

/// Shared stream-json parser for Claude / Gemini / Agy JSONL streams.
pub fn parse_stream_json_common(line: &str) -> Vec<ParsedAgentLine> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return vec![];
    }
    let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) else {
        return vec![ParsedAgentLine::Log(line.into())];
    };

    let mut events = Vec::new();
    if let Some(sid) = val
        .get("session_id")
        .or_else(|| val.get("sessionId"))
        .or_else(|| val.get("conversation_id"))
        .and_then(|v| v.as_str())
    {
        events.push(ParsedAgentLine::SessionId(sid.to_string()));
    }

    let kind = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
    match kind {
        "error" => {
            let msg = val
                .get("error")
                .and_then(|e| e.get("message").or(Some(e)))
                .and_then(|v| v.as_str())
                .unwrap_or(trimmed);
            if detect_permission_denied(msg) {
                events.push(ParsedAgentLine::PermissionDenied(msg.to_string()));
            } else {
                events.push(ParsedAgentLine::Error(msg.to_string()));
            }
        }
        "permission_request" | "approval_request" => {
            events.push(ParsedAgentLine::AwaitingPermission(trimmed.to_string()));
        }
        "assistant" | "content_block_delta" | "message"
            if val
                .get("role")
                .and_then(|role| role.as_str())
                .is_none_or(|role| role == "assistant") =>
        {
            if let Some(text) = extract_nested_text(&val) {
                events.push(ParsedAgentLine::TextDelta(text));
            }
        }
        "result" => {
            if let Some(usage) = val.get("usage").or_else(|| val.get("stats")) {
                events.push(ParsedAgentLine::Usage(usage.clone()));
            }
            if val["is_error"] == true || val["status"] == "error" {
                let msg = val["result"]
                    .as_str()
                    .or_else(|| val["error"]["message"].as_str())
                    .unwrap_or("Agent reported an unsuccessful turn");
                events.push(ParsedAgentLine::Error(msg.into()));
            } else if let Some(text) = val["result"].as_str().filter(|text| !text.is_empty()) {
                events.push(ParsedAgentLine::AssistantMessage(text.into()));
            }
        }
        "tool_use" | "tool_result" => {
            let name = val["tool_name"].as_str().unwrap_or("tool");
            events.push(if kind == "tool_use" {
                ParsedAgentLine::ToolCall(name.into())
            } else {
                ParsedAgentLine::ToolResult(name.into())
            });
        }
        _ => {}
    }

    events
}

pub fn extract_nested_text(val: &serde_json::Value) -> Option<String> {
    if let Some(s) = val.get("text").and_then(|v| v.as_str()) {
        return Some(s.to_string());
    }
    if let Some(s) = val
        .get("delta")
        .and_then(|d| d.get("text"))
        .and_then(|v| v.as_str())
    {
        return Some(s.to_string());
    }
    if let Some(s) = val.get("content").and_then(|v| v.as_str()) {
        return Some(s.to_string());
    }
    if let Some(arr) = val
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(|c| c.as_array())
        .or_else(|| val.get("content").and_then(|c| c.as_array()))
    {
        let mut buf = String::new();
        for item in arr {
            if item.get("type").and_then(|t| t.as_str()) == Some("text") {
                if let Some(t) = item.get("text").and_then(|v| v.as_str()) {
                    buf.push_str(t);
                }
            }
        }
        if !buf.is_empty() {
            return Some(buf);
        }
    }
    None
}

pub fn resolve_profile_bin(profile: &AgentProfile, fallback: &str) -> AppResult<PathBuf> {
    let candidate = profile
        .executable_path
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(fallback);
    crate::paths::resolve_executable(candidate).ok_or_else(|| {
        crate::error::AppError::Unavailable(format!(
            "Executable '{candidate}' for agent '{}' could not be resolved",
            profile.name
        ))
    })
}

/// Build the child process before applying the profile's explicit environment.
pub fn cli_process(
    request: &AgentInvocationRequest,
    executable: &Path,
    broker_config: Option<&Path>,
) -> AppResult<tokio::process::Command> {
    #[cfg(target_os = "linux")]
    if request.profile.adapter_kind == "custom_cli" {
        let runtime_files: Vec<_> = request.prompt_file_path.as_deref()
            .into_iter().chain(broker_config).collect();
        return Ok(custom_cli_sandbox::command(
            executable, Some(&request.project_dir), request.mode.expects_changes(),
            &runtime_files,
        )?.into());
    }
    let _ = broker_config;
    Ok(cli_std_process(&request.profile.adapter_kind, executable).into())
}

pub(crate) fn cli_probe_process(kind: &str, executable: &Path) -> AppResult<std::process::Command> {
    #[cfg(target_os = "linux")]
    if kind == "custom_cli" {
        return custom_cli_sandbox::command(executable, None, false, &[]);
    }
    Ok(cli_std_process(kind, executable))
}

pub(crate) fn cli_std_process(kind: &str, executable: &Path) -> std::process::Command {
    let mut command = std::process::Command::new(executable);
    if kind == "custom_cli" {
        command.env_clear();
        // Keep shell/runtime essentials. Profile mappings can opt in to credentials.
        for key in [
            "HOME", "USERPROFILE", "SYSTEMROOT", "WINDIR", "COMSPEC", "PATHEXT",
            "APPDATA", "LOCALAPPDATA", "XDG_CONFIG_HOME", "XDG_DATA_HOME",
            "XDG_CACHE_HOME", "TEMP", "TMP", "TMPDIR", "LANG", "LC_ALL", "LC_CTYPE",
        ] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
    }
    command
}

pub fn sanitize_env_overrides(
    profile: &AgentProfile,
    project_dir: &Path,
) -> BTreeMap<String, String> {
    let mut env = profile.env.clone();
    if let Some(options) = &profile.adapter_options {
        for (target, source) in &options.environment {
            if let Ok(value) = std::env::var(source) {
                env.insert(target.clone(), value);
            }
        }
    }
    env.insert(
        "PWD".to_string(),
        project_dir.to_string_lossy().into_owned(),
    );
    env.insert("PATH".to_string(), crate::paths::build_enriched_path());
    #[cfg(target_os = "linux")]
    if profile.adapter_kind == "custom_cli" {
        // Bubblewrap starts before isolation. Do not pass loader overrides to it.
        env.retain(|key, _| {
            !key.starts_with("LD_") && !matches!(
                key.as_str(),
                "GCONV_PATH" | "GLIBC_TUNABLES" | "LOCPATH" | "MALLOC_TRACE"
            )
        });
    }
    if !env.contains_key("HYPERFRAMES_CACHE_DIR") {
        if let Some((k, v)) = crate::engines::hyperframes::HyperFramesAdapter::resolved_cache_dir_env() {
            env.insert(k, v);
        }
    }
    env
}
