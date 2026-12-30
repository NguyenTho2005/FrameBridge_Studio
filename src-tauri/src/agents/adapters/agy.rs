use super::{
    resolve_profile_bin, sanitize_env_overrides, AgentInvocationRequest, BuiltCliCommand,
    ParsedAgentLine,
};
use crate::error::AppResult;

pub fn build_command(req: &AgentInvocationRequest) -> AppResult<BuiltCliCommand> {
    let executable = resolve_profile_bin(&req.profile, "agy")?;
    let mut args = vec![
        "-p".to_string(),
        req.prompt.clone(),
        "--output-format".to_string(),
        "stream-json".to_string(),
        "--no-server".to_string(),
    ];

    if req.full_access && !matches!(req.mode, super::TaskMode::Plan | super::TaskMode::Review) {
        args.extend(["--mode".into(), "auto".into()]);
    } else {
        if !req.mode.expects_changes() {
            args.extend(["--mode".into(), "plan".into()]);
        }
        if !req.mode.uses_project_context() {
            args.push("--disable-slash-commands".into());
        }
    }

    if let Some(effort) = req.reasoning_effort.as_deref() {
        if !matches!(effort, "none" | "low" | "medium" | "high" | "xhigh" | "max") {
            return Err(crate::error::AppError::Validation(
                "Unsupported Antigravity reasoning effort".into(),
            ));
        }
        args.extend(["--effort".into(), effort.into()]);
    }

    if let Some(ref m) = req.model_id {
        if !m.trim().is_empty() {
            let flag = req.profile.model_arg_flag.as_deref().unwrap_or("--model");
            args.push(flag.to_string());
            args.push(m.trim().to_string());
        }
    }

    if let Some(ref sid) = req.external_session_id {
        if !sid.trim().is_empty() {
            args.push("--conversation".to_string());
            args.push(sid.trim().to_string());
        }
    }

    for extra in &req.profile.args {
        if !extra.trim().is_empty() {
            args.push(extra.clone());
        }
    }

    Ok(BuiltCliCommand {
        executable,
        args,
        stdin_payload: None,
        extra_env: sanitize_env_overrides(&req.profile, &req.project_dir),
    })
}

pub fn parse_line(line: &str) -> Vec<ParsedAgentLine> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
        return vec![ParsedAgentLine::Log(line.into())];
    };
    let mut events = Vec::new();
    let result = match value.get("event").and_then(|v| v.as_str()) {
        Some("init") => {
            if let Some(id) = value["conversation_id"].as_str() {
                events.push(ParsedAgentLine::SessionId(id.into()));
            }
            return events;
        }
        Some("step_update") => {
            let step = &value["step_update"];
            if step["step_type"] == "agent_response" {
                if let Some(text) = step["text_delta"].as_str() {
                    events.push(ParsedAgentLine::TextDelta(text.into()));
                }
            } else if let Some(tool) = step["tool_name"].as_str() {
                events.push(if step["state"] == "DONE" {
                    ParsedAgentLine::ToolResult(tool.into())
                } else {
                    ParsedAgentLine::ToolCall(tool.into())
                });
            }
            return events;
        }
        Some("result") => &value["result"],
        None if value.get("status").is_some() => &value,
        _ => return events,
    };
    if let Some(id) = result["conversation_id"].as_str() {
        events.push(ParsedAgentLine::SessionId(id.into()));
    }
    if let Some(usage) = result.get("usage") {
        events.push(ParsedAgentLine::Usage(usage.clone()));
    }
    if result["status"] == "SUCCESS" {
        if let Some(text) = result["response"].as_str().filter(|text| !text.is_empty()) {
            events.push(ParsedAgentLine::AssistantMessage(text.into()));
        }
    } else {
        events.push(ParsedAgentLine::Error(
            result["error"]
                .as_str()
                .unwrap_or("Antigravity did not complete the turn")
                .into(),
        ));
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_assistant_delta_from_antigravity_step() {
        assert!(matches!(
            parse_line(r#"{"event":"step_update","step_update":{"step_type":"agent_response","state":"DONE","text_delta":"Xin chào"}}"#).as_slice(),
            [ParsedAgentLine::TextDelta(text)] if text == "Xin chào"
        ));
    }

    #[test]
    fn reads_plain_json_result_and_session() {
        let events =
            parse_line(r#"{"conversation_id":"abc","status":"SUCCESS","response":"Xin chào"}"#);
        assert!(events
            .iter()
            .any(|event| matches!(event, ParsedAgentLine::SessionId(id) if id == "abc")));
        assert!(events.iter().any(
            |event| matches!(event, ParsedAgentLine::AssistantMessage(text) if text == "Xin chào")
        ));
    }
}
