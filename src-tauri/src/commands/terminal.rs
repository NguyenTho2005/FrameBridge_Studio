use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::terminal::TerminalTabInfo;
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub fn terminal_create_tab(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: Option<String>,
    tab_id: Option<String>,
    title: Option<String>,
    rows: Option<u16>,
    cols: Option<u16>,
    initial_command: Option<String>,
    agent_profile_id: Option<String>,
    agent_kind: Option<String>,
) -> AppResult<TerminalTabInfo> {
    let cwd = if let Some(pid) = project_id {
        let proj = state
            .db
            .get_project(&pid)?
            .ok_or_else(|| AppError::NotFound(format!("Project '{pid}' not found")))?;
        PathBuf::from(proj.root_path)
    } else {
        state.paths.projects_dir.clone()
    };

    let launch = if let Some(profile_id) = agent_profile_id {
        let profile = state
            .db
            .get_agent_profile(&profile_id, &state.secrets)?
            .ok_or_else(|| AppError::NotFound("Agent profile was deleted".into()))?;
        if profile.adapter_kind == "custom_http" {
            return Err(AppError::Unavailable(
                "HTTP agents have no terminal executable".into(),
            ));
        }
        let executable = crate::agents::adapters::resolve_profile_bin(
            &profile,
            crate::commands::agents::default_bin_for_kind(&profile.adapter_kind),
        )?;
        let args = profile
            .adapter_options
            .as_ref()
            .map(|options| options.terminal_args.clone())
            .filter(|args| !args.is_empty())
            .unwrap_or_else(|| {
                if profile.adapter_kind == "custom_pty" {
                    profile.args.clone()
                } else {
                    vec![]
                }
            });
        Some(crate::agents::adapters::BuiltCliCommand {
            executable,
            args,
            stdin_payload: None,
            extra_env: crate::agents::adapters::sanitize_env_overrides(&profile, &cwd),
        })
    } else if let Some(kind) = agent_kind {
        let name = crate::commands::agents::default_bin_for_kind(&kind);
        let executable = crate::paths::resolve_executable(name)
            .ok_or_else(|| AppError::Unavailable(format!("Executable {name} was not found")))?;
        Some(crate::agents::adapters::BuiltCliCommand {
            executable,
            args: vec![],
            stdin_payload: None,
            extra_env: Default::default(),
        })
    } else {
        None
    };
    let app_out = app.clone();
    let app_exit = app.clone();
    state.terminals.create_tab_with_command(
        tab_id,
        title,
        &cwd,
        rows.unwrap_or(24),
        cols.unwrap_or(100),
        initial_command,
        launch,
        move |ev| {
            let _ = app_out.emit("terminal:output", &ev);
        },
        move |ev| {
            let _ = app_exit.emit("terminal:exit", &ev);
        },
    )
}

#[tauri::command]
pub fn terminal_write(state: State<'_, AppState>, tab_id: String, data: String) -> AppResult<()> {
    state.terminals.write(&tab_id, data.as_bytes())
}

#[tauri::command]
pub fn terminal_resize(
    state: State<'_, AppState>,
    tab_id: String,
    rows: u16,
    cols: u16,
) -> AppResult<()> {
    state.terminals.resize(&tab_id, rows, cols)
}

#[tauri::command]
pub fn terminal_close_tab(state: State<'_, AppState>, tab_id: String) -> AppResult<()> {
    state.terminals.close_tab(&tab_id)
}

#[tauri::command]
pub fn terminal_list_tabs(state: State<'_, AppState>) -> AppResult<Vec<TerminalTabInfo>> {
    state.terminals.list_tabs()
}
