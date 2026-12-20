use super::{resolve_profile_bin, sanitize_env_overrides, AgentInvocationRequest, BuiltCliCommand};
use crate::error::{AppError, AppResult};

pub fn build_command(req: &AgentInvocationRequest) -> AppResult<BuiltCliCommand> {
    let executable = resolve_profile_bin(&req.profile, "xkcode")?;
    if executable.file_name().and_then(|name| name.to_str()) != Some("xkcode") {
        return Err(AppError::Unavailable(
            "Select the xKCode (xkcode) executable, or open this executable in the terminal".into(),
        ));
    }
    if req.model_id.as_deref().is_some_and(|id| !id.is_empty()) {
        return Err(AppError::Validation(
            "This xKCode adapter uses the agent default. Select models with /model in the terminal.".into(),
        ));
    }
    let mut args = vec![
        "--mode".into(),
        if req.mode.expects_changes() {
            "edit"
        } else {
            "plan"
        }
        .into(),
        "--no-color".into(),
    ];
    for attachment in &req.attachments {
        args.extend(["--attach".into(), attachment.clone()]);
    }
    args.extend(["-p".into(), req.prompt.clone()]);
    Ok(BuiltCliCommand {
        executable,
        args,
        stdin_payload: None,
        extra_env: sanitize_env_overrides(&req.profile, &req.project_dir),
    })
}
