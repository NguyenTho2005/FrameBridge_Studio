use super::{
    detect_permission_denied, resolve_profile_bin, sanitize_env_overrides, AgentInvocationRequest,
    BuiltCliCommand, ParsedAgentLine,
};
use crate::error::AppResult;

pub fn build_command(req: &AgentInvocationRequest) -> AppResult<BuiltCliCommand> {
    let executable = resolve_profile_bin(&req.profile, "codex")?;
    let mut args = vec!["exec".into()];
    if req.external_session_id.is_some() {
        args.push("resume".into());
    } else {
        args.extend([
            "-C".into(),
            req.project_dir.to_string_lossy().into_owned(),
            "--sandbox".into(),
            if req.full_access
                && !matches!(req.mode, super::TaskMode::Plan | super::TaskMode::Review)
            {
                "danger-full-access"
            } else if req.mode.expects_changes() {
                "workspace-write"
            } else {
                "read-only"
            }
            .into(),
        ]);
    }
    args.extend(["--json".into(), "--skip-git-repo-check".into()]);

    if let Some(ref m) = req.model_id {
        if !m.trim().is_empty() {
            let flag = req.profile.model_arg_flag.as_deref().unwrap_or("-m");
            args.push(flag.to_string());
            args.push(m.trim().to_string());
        }
    }

    for att in &req.attachments {
        let lower = att.to_ascii_lowercase();
        if lower.ends_with(".png")
            || lower.ends_with(".jpg")
            || lower.ends_with(".jpeg")
            || lower.ends_with(".webp")
        {
            args.push("-i".to_string());
            args.push(att.clone());
        }
    }

    for extra in &req.profile.args {
        if !extra.trim().is_empty() {
            args.push(extra.clone());
        }
    }

    args.push("--".into());
    if let Some(session) = &req.external_session_id {
        args.push(session.clone());
    }
    args.push(req.prompt.clone());

    Ok(BuiltCliCommand {
        executable,
        args,
        stdin_payload: None,
        extra_env: sanitize_env_overrides(&req.profile, &req.project_dir),
    })
}

pub fn parse_line(line: &str) -> Vec<ParsedAgentLine> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return vec![];
    }
    let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) else {
        return vec![ParsedAgentLine::Log(line.into())];
    };

    let mut events = Vec::new();
    if let Some(tid) = val.get("thread_id").and_then(|v| v.as_str()) {
        events.push(ParsedAgentLine::SessionId(tid.to_string()));
    }
    let kind = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
    match kind {
        "item.completed" | "item.updated" => {
            if let Some(item) = val.get("item") {
                let item_type = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
                if item_type == "agent_message" || item_type == "message" {
                    if let Some(text) = item.get("text").and_then(|v| v.as_str()) {
                        events.push(ParsedAgentLine::TextDelta(format!("{text}\n")));
                    }
                } else {
                    events.push(ParsedAgentLine::Log(format!("[codex:{item_type}]")));
                }
            }
        }
        "error" | "turn.failed" => {
            let msg = val
                .get("message")
                .or_else(|| val.get("error").and_then(|e| e.get("message")))
                .and_then(|v| v.as_str())
                .unwrap_or(trimmed);
            if detect_permission_denied(msg) {
                events.push(ParsedAgentLine::PermissionDenied(msg.to_string()));
            } else {
                events.push(ParsedAgentLine::Error(msg.to_string()));
            }
        }
        "turn.completed" => {
            if let Some(usage) = val.get("usage") {
                events.push(ParsedAgentLine::Usage(usage.clone()));
            }
        }
        _ => {}
    }
    events
}
