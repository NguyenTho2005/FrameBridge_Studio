use super::{
    detect_awaiting_permission, detect_permission_denied, parse_plain_line, resolve_profile_bin,
    sanitize_env_overrides, AgentInvocationRequest, BuiltCliCommand, ParsedAgentLine,
};
use crate::error::{AppError, AppResult};
use serde_json::{json, Value};

// Append mandatory restrictions after user-supplied rules. OpenCode 2 defaults
// to allowing external directories. Shell commands can also access paths that
// aren't visible to the provider's file tool checks.
pub(super) fn restrict_opencode_config(raw: Option<&str>) -> AppResult<String> {
    let invalid = || AppError::Validation("Invalid OpenCode inline permissions".into());
    let mut config = match raw {
        Some(s) if !s.trim().is_empty() => {
            serde_json::from_str::<Value>(s).map_err(|_| invalid())?
        }
        _ => json!({}),
    };
    let rules = config
        .as_object_mut()
        .ok_or_else(invalid)?
        .entry("permissions")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or_else(invalid)?;
    for action in ["external_directory", "shell"] {
        rules.push(json!({"action":action, "resource":"*", "effect":"deny"}));
    }
    Ok(config.to_string())
}

pub(super) fn restricted_env(
    req: &AgentInvocationRequest,
) -> AppResult<std::collections::BTreeMap<String, String>> {
    let mut env = sanitize_env_overrides(&req.profile, &req.project_dir);
    let key = "OPENCODE_CONFIG_CONTENT";
    let raw = env.remove(key).or_else(|| std::env::var(key).ok());
    env.insert(key.to_owned(), restrict_opencode_config(raw.as_deref())?);
    Ok(env)
}

pub fn build_command(req: &AgentInvocationRequest) -> AppResult<BuiltCliCommand> {
    let executable = resolve_profile_bin(&req.profile, "opencode")?;
    let mut args = vec![
        "run".to_string(),
        "--format".to_string(),
        "json".to_string(),
    ];

    if let Some(ref m) = req.model_id {
        if !m.trim().is_empty() {
            let flag = req.profile.model_arg_flag.as_deref().unwrap_or("-m");
            args.push(flag.to_string());
            args.push(m.trim().to_string());
        }
    }

    if let Some(ref sid) = req.external_session_id {
        if !sid.trim().is_empty() {
            args.push("-s".to_string());
            args.push(sid.trim().to_string());
        }
    }

    for att in &req.attachments {
        if !att.trim().is_empty() {
            args.push("-f".to_string());
            args.push(att.clone());
        }
    }

    for extra in &req.profile.args {
        if !extra.trim().is_empty() {
            args.push(extra.clone());
        }
    }

    args.push("--".to_string());
    args.push(req.prompt.clone());

    Ok(BuiltCliCommand {
        executable,
        args,
        stdin_payload: None,
        extra_env: if req.full_access {
            sanitize_env_overrides(&req.profile, &req.project_dir)
        } else {
            restricted_env(req)?
        },
    })
}

pub fn parse_line(line: &str) -> Vec<ParsedAgentLine> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return vec![];
    }
    let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) else {
        return parse_plain_line(line);
    };

    let mut events = Vec::new();
    if let Some(sid) = val
        .get("sessionID")
        .or_else(|| val.get("session_id"))
        .and_then(|v| v.as_str())
    {
        events.push(ParsedAgentLine::SessionId(sid.to_string()));
    }

    let kind = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
    match kind {
        "text" => {
            if let Some(text) = val
                .get("part")
                .and_then(|p| p.get("text"))
                .and_then(|v| v.as_str())
                .or_else(|| val.get("text").and_then(|v| v.as_str()))
            {
                events.push(ParsedAgentLine::TextDelta(text.to_string()));
            }
        }
        "tool_use" | "tool" => {
            let tool_name = val
                .get("part")
                .and_then(|p| p.get("tool"))
                .and_then(|v| v.as_str())
                .unwrap_or("tool");
            let status = val
                .get("part")
                .and_then(|p| p.get("state"))
                .and_then(|s| s.get("status"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if status == "completed" {
                events.push(ParsedAgentLine::ToolResult(tool_name.into()));
            } else {
                events.push(ParsedAgentLine::ToolCall(format!("{tool_name} {status}")));
            }
            if detect_permission_denied(trimmed) {
                events.push(ParsedAgentLine::PermissionDenied(trimmed.to_string()));
            } else if detect_awaiting_permission(trimmed) {
                events.push(ParsedAgentLine::AwaitingPermission(trimmed.to_string()));
            }
        }
        "step_finish" => {
            if let Some(usage) = val.pointer("/part/tokens") {
                events.push(ParsedAgentLine::Usage(usage.clone()));
            }
        }
        "permission" | "permission_asked" => {
            events.push(ParsedAgentLine::AwaitingPermission(trimmed.to_string()));
        }
        "error" => {
            let msg = val
                .get("error")
                .and_then(|e| {
                    e.get("message")
                        .or_else(|| e.get("data").and_then(|d| d.get("message")))
                        .or(Some(e))
                })
                .and_then(|v| v.as_str())
                .unwrap_or(trimmed);
            if detect_permission_denied(msg) {
                events.push(ParsedAgentLine::PermissionDenied(msg.to_string()));
            } else {
                events.push(ParsedAgentLine::Error(msg.to_string()));
            }
        }
        _ => {
            if let Some(text) = val
                .get("part")
                .and_then(|p| p.get("text"))
                .and_then(|v| v.as_str())
            {
                events.push(ParsedAgentLine::TextDelta(text.to_string()));
            } else {
                events.push(ParsedAgentLine::Log(trimmed.to_string()));
            }
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surfaces_provider_error_without_exposing_structured_event_ids() {
        let events = parse_line(
            r#"{"type":"error","sessionID":"session","error":{"type":"provider.no-route","message":"Model unavailable: provider/example"}}"#,
        );
        assert!(events.iter().any(|event| matches!(
            event, ParsedAgentLine::Error(message) if message == "Model unavailable: provider/example"
        )));
    }
}
