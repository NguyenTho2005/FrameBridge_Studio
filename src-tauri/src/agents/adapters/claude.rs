use super::{
    parse_stream_json_common, resolve_profile_bin, sanitize_env_overrides, AgentInvocationRequest,
    BuiltCliCommand, ParsedAgentLine,
};
use crate::error::AppResult;

pub fn build_command(req: &AgentInvocationRequest) -> AppResult<BuiltCliCommand> {
    let executable = resolve_profile_bin(&req.profile, "claude")?;
    let mut args = vec![
        "-p".to_string(),
        req.prompt.clone(),
        "--output-format".to_string(),
        "stream-json".to_string(),
        "--verbose".to_string(),
        "--add-dir".to_string(),
        req.project_dir.to_string_lossy().into_owned(),
    ];

    if req.full_access && !matches!(req.mode, super::TaskMode::Plan | super::TaskMode::Review) {
        args.push("--dangerously-skip-permissions".into());
    } else if !req.mode.expects_changes() {
        args.extend(["--permission-mode".into(), "plan".into()]);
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
            args.push("--resume".to_string());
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
    parse_stream_json_common(line)
}
