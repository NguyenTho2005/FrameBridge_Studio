use super::{resolve_profile_bin, sanitize_env_overrides, AgentInvocationRequest, BuiltCliCommand};
use crate::error::AppResult;

pub fn build_command(req: &AgentInvocationRequest) -> AppResult<BuiltCliCommand> {
    let executable = resolve_profile_bin(&req.profile, "")?;
    let project_str = req.project_dir.to_string_lossy().into_owned();
    let model_str = req.model_id.as_deref().unwrap_or("").trim().to_string();
    let prompt_file_str = req
        .prompt_file_path
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();

    let mut args = Vec::new();
    let mut used_prompt_placeholder = false;

    for raw_arg in &req.profile.args {
        if raw_arg.contains("{prompt}") {
            used_prompt_placeholder = true;
        }
        let expanded = expand_arg(
            raw_arg,
            &[
                ("{prompt}", &req.prompt),
                ("{project_dir}", &project_str),
                ("{model}", &model_str),
                ("{prompt_file}", &prompt_file_str),
                (
                    "{session}",
                    req.external_session_id.as_deref().unwrap_or(""),
                ),
            ],
        );
        args.push(expanded);
    }

    if !model_str.is_empty() {
        if let Some(ref flag) = req.profile.model_arg_flag {
            if !flag.trim().is_empty() && !args.iter().any(|a| a == flag) {
                args.push(flag.clone());
                args.push(model_str);
            }
        }
    }

    if let Some(options) = &req.profile.adapter_options {
        if !options.attachment_args.is_empty() {
            for attachment in &req.attachments {
                if attachment.trim().is_empty() {
                    continue;
                }
                for template in &options.attachment_args {
                    args.push(expand_arg(template, &[("{attachment}", attachment)]));
                }
            }
        }
    }

    if let Some((flag, session)) = req
        .profile
        .adapter_options
        .as_ref()
        .and_then(|options| options.session_arg.as_ref())
        .zip(req.external_session_id.as_ref())
    {
        args.extend([flag.clone(), session.clone()]);
    }

    let stdin_payload = match req.profile.input_mode.as_str() {
        "stdin" => Some(req.prompt.clone()),
        "prompt_file" => {
            if !prompt_file_str.is_empty() && !args.iter().any(|a| a == &prompt_file_str) {
                args.push(prompt_file_str);
            }
            None
        }
        _ => {
            if !used_prompt_placeholder {
                args.push(req.prompt.clone());
            }
            None
        }
    };

    Ok(BuiltCliCommand {
        executable,
        args,
        stdin_payload,
        extra_env: sanitize_env_overrides(&req.profile, &req.project_dir),
    })
}

// Substitute only placeholders from the template, never placeholders in user input.
fn expand_arg(template: &str, placeholders: &[(&str, &str)]) -> String {
    let mut remaining = template;
    let mut output = String::new();
    while let Some((offset, key, value)) = placeholders
        .iter()
        .filter_map(|(key, value)| remaining.find(key).map(|offset| (offset, *key, *value)))
        .min_by_key(|(offset, _, _)| *offset)
    {
        output.push_str(&remaining[..offset]);
        output.push_str(value);
        remaining = &remaining[offset + key.len()..];
    }
    output.push_str(remaining);
    output
}

pub fn launch_command(req: &AgentInvocationRequest) -> AppResult<BuiltCliCommand> {
    Ok(BuiltCliCommand {
        executable: resolve_profile_bin(&req.profile, "")?,
        args: req.profile.args.clone(),
        stdin_payload: None,
        extra_env: sanitize_env_overrides(&req.profile, &req.project_dir),
    })
}
