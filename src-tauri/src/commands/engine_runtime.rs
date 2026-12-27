//! Explicit, app-local install. No project-controlled package name, registry or command.
use crate::{
    audio_studio::storage::available_disk_bytes,
    engines::remotion::{browser, VERSION},
    error::{AppError, AppResult},
    paths::{build_enriched_path, resolve_executable},
    state::AppState,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Mutex,
    time::Duration,
};
use tauri::State;
use tokio::sync::watch;

const MANIFEST: &str = include_str!("../engines/remotion-runtime/package.json");
const LOCK: &str = include_str!("../engines/remotion-runtime/package-lock.json");
static INSTALL: Mutex<Option<watch::Sender<bool>>> = Mutex::new(None);
struct Guard(PathBuf);
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
        INSTALL.lock().unwrap().take();
    }
}

fn managed(dir: &Path) -> bool {
    !dir.is_symlink()
        && fs::read_to_string(dir.join(".framebridge-remotion"))
            .ok()
            .as_deref()
            == Some(VERSION)
}

#[tauri::command]
pub fn remotion_plan(state: State<'_, AppState>) -> serde_json::Value {
    let dir = state.paths.custom_engines_dir.join("remotion/current");
    let size_bytes = if managed(&dir) {
        Some(crate::audio_studio::storage::dir_size_bytes(&dir))
    } else {
        None
    };
    serde_json::json!({"version":VERSION,"available":available_disk_bytes(&dir),
        "managed":managed(&dir),"installing":INSTALL.lock().unwrap().is_some(),
        "sizeBytes":size_bytes,
        "node":resolve_executable("node"),"npm":resolve_executable("npm"),"browser":browser()})
}

#[tauri::command]
pub fn cancel_remotion_install() {
    if let Some(tx) = INSTALL.lock().unwrap().as_ref() {
        let _ = tx.send(true);
    }
}

async fn run(
    bin: &Path,
    args: &[&str],
    stage: &Path,
    cancel: &mut watch::Receiver<bool>,
) -> AppResult<()> {
    let mut cmd = tokio::process::Command::new(bin);
    cmd.current_dir(stage)
        .args(args)
        .env("PATH", build_enriched_path())
        .env("NPM_CONFIG_USERCONFIG", crate::platform::npm_null_config())
        .env("NPM_CONFIG_GLOBALCONFIG", stage.join("empty.npmrc"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    crate::platform::configure_bg_tokio_command(&mut cmd);
    tokio::select! {
        _=cancel.wait_for(|v|*v)=>Err(AppError::Process("Installation cancelled".into())),
        status=tokio::time::timeout(Duration::from_secs(600),cmd.status())=>{
            let status=status.map_err(|_|AppError::Process("Installation timed out".into()))??;
            if !status.success(){return Err(AppError::Process(format!("{} exited with {status}",bin.display())));}
            Ok(())
        }
    }
}

#[tauri::command]
pub async fn manage_remotion(state: State<'_, AppState>, action: String) -> AppResult<()> {
    let dir = state.paths.custom_engines_dir.join("remotion");
    if dir.is_symlink() {
        return Err(AppError::InvalidPath("Linked engine directory".into()));
    }
    fs::create_dir_all(&dir)?;
    let active = dir.join("current");
    let staging = dir.join(format!(".install-{}", uuid::Uuid::new_v4()));
    let (tx, mut cancel) = watch::channel(false);
    {
        let mut slot = INSTALL.lock().unwrap();
        if slot.is_some() {
            return Err(AppError::Conflict("Installation already running".into()));
        }
        *slot = Some(tx);
    }
    let _guard = Guard(staging.clone());
    let in_use = || -> AppResult<bool> {
        for p in state.db.list_projects(true, None)? {
            if p.engine_id == "remotion"
                && (state.agent_runs.is_project_active(&p.id)
                    || state.db.has_active_render_job(&p.id)?)
            {
                return Ok(true);
            }
        }
        Ok(false)
    };
    if active.is_symlink() || (active.exists() && !managed(&active)) {
        return Err(AppError::PermissionDenied(
            "Only FrameBridge-managed installations can be changed".into(),
        ));
    }
    if action == "remove" && managed(&active) {
        if in_use()? {
            return Err(AppError::Conflict("Remotion is in use".into()));
        }
        fs::rename(&active, &staging)?;
        return Ok(());
    }
    if !matches!(action.as_str(), "install" | "repair" | "update")
        || (action == "install" && active.exists())
        || (action == "update" && !managed(&active))
    {
        return Err(AppError::Validation("Invalid engine action".into()));
    }
    if action == "update" && in_use()? {
        return Err(AppError::Conflict("Remotion is currently rendering; update blocked".into()));
    }
    let npm = resolve_executable("npm").ok_or_else(|| AppError::Unavailable("npm".into()))?;
    if resolve_executable("node").is_none() || browser().is_none() {
        return Err(AppError::Unavailable(
            "Node.js and Chromium required".into(),
        ));
    }
    if available_disk_bytes(&dir) < 1024 * 1024 * 1024 {
        return Err(AppError::Unavailable(
            "Need 1 GiB free for installation".into(),
        ));
    }
    fs::create_dir(&staging)?;
    fs::write(staging.join("package.json"), MANIFEST)?;
    fs::write(staging.join("package-lock.json"), LOCK)?;
    fs::write(staging.join("empty.npmrc"), "")?;
    run(
        &npm,
        &[
            "ci",
            "--ignore-scripts",
            "--no-fund",
            "--no-audit",
            "--registry=https://registry.npmjs.org/",
        ],
        &staging,
        &mut cancel,
    )
    .await?;
    let cli_name = if cfg!(windows) {
        "remotion.cmd"
    } else {
        "remotion"
    };
    let cli = staging.join("node_modules/.bin").join(cli_name);
    run(&cli, &["versions"], &staging, &mut cancel).await?;
    fs::write(staging.join(".framebridge-remotion"), VERSION)?;
    if *cancel.borrow() || in_use()? {
        return Err(AppError::Conflict(
            "Installation cancelled or engine in use".into(),
        ));
    }
    let old = dir.join(format!(".previous-{}", uuid::Uuid::new_v4()));
    let repair = managed(&active);
    if repair {
        fs::rename(&active, &old)?;
    }
    if let Err(err) = fs::rename(&staging, &active) {
        if repair {
            fs::rename(&old, &active)?;
        }
        return Err(err.into());
    }
    if repair {
        fs::remove_dir_all(old)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pinned_registry_and_integrity() {
        let lock: serde_json::Value = serde_json::from_str(LOCK).unwrap();
        let packages = lock["packages"].as_object().unwrap();
        for (name, pkg) in packages {
            if name.is_empty() {
                continue;
            }
            assert!(pkg["resolved"]
                .as_str()
                .unwrap()
                .starts_with("https://registry.npmjs.org/"));
            assert!(pkg["integrity"].as_str().unwrap().starts_with("sha512-"));
        }
        for name in ["node_modules/remotion", "node_modules/@remotion/cli"] {
            assert_eq!(packages[name]["version"], VERSION);
        }
    }
}
