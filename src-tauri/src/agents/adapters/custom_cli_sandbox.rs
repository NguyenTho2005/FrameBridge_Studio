//! Filesystem boundary for non-interactive Custom CLI children on Linux.
use super::cli_std_process;
use crate::error::{AppError, AppResult};
use std::path::Path;
use std::process::Command;

pub(super) fn command(
    executable: &Path,
    workspace: Option<&Path>,
    writable: bool,
    runtime_files: &[&Path],
) -> AppResult<Command> {
    let bubblewrap = Path::new("/usr/bin/bwrap");
    if !bubblewrap.is_file() {
        return Err(AppError::Unavailable(
            "Custom CLI requires Bubblewrap on Linux (install the bubblewrap package).".into(),
        ));
    }

    let mut cmd = cli_std_process("custom_cli", bubblewrap);
    cmd.args([
        "--unshare-user",
        "--disable-userns",
        "--unshare-pid",
        "--unshare-ipc",
        "--unshare-uts",
        "--new-session",
        "--die-with-parent",
        "--cap-drop",
        "ALL",
        "--proc",
        "/proc",
        "--dev",
        "/dev",
        "--tmpfs",
        "/tmp",
        "--ro-bind",
        "/usr",
        "/usr",
    ]);
    for name in ["/bin", "/sbin", "/lib", "/lib32", "/lib64"] {
        let path = Path::new(name);
        if let Ok(target) = path.read_link() {
            cmd.arg("--symlink").arg(target).arg(path);
        } else if path.is_dir() {
            cmd.args(["--ro-bind", name, name]);
        }
    }
    for name in [
        "/etc/resolv.conf",
        "/etc/hosts",
        "/etc/nsswitch.conf",
        "/etc/ssl/certs",
    ] {
        if let Ok(source) = Path::new(name).canonicalize() {
            cmd.arg("--ro-bind").arg(source).arg(name);
        }
    }

    // Mount only the trusted workspace. Probes have no workspace mount.
    if let Some(path) = workspace {
        let root = crate::paths::validate_existing_dir(path)?;
        let system_root = [
            "/usr", "/etc", "/dev", "/proc", "/sys", "/run", "/bin", "/lib",
        ]
        .iter()
        .any(|prefix| root.starts_with(prefix));
        let covers_home = dirs::home_dir()
            .and_then(|home| home.canonicalize().ok())
            .is_some_and(|home| home.starts_with(&root));
        if system_root
            || covers_home
            || [
                "/", "/tmp", "/var", "/var/tmp", "/home", "/opt", "/mnt", "/media", "/srv",
            ]
            .iter()
            .any(|blocked| root == Path::new(blocked))
        {
            return Err(AppError::PermissionDenied(
                "Select a specific project directory for the Custom CLI sandbox.".into(),
            ));
        }
        cmd.arg(if writable { "--bind" } else { "--ro-bind" })
            .arg(&root)
            .arg(path)
            .arg("--chdir")
            .arg(path);
    } else {
        cmd.args(["--chdir", "/tmp"]);
    }

    // Never interpret user arguments as mount grants. Only the executable and
    // the app's own per-run prompt/config files can be mounted separately.
    let binary = executable.canonicalize()?;
    if !binary.is_file() {
        return Err(AppError::Validation(
            "Custom CLI executable must be a file.".into(),
        ));
    }
    if !binary.starts_with("/usr") {
        cmd.arg("--ro-bind").arg(&binary).arg(&binary);
    }
    for path in runtime_files {
        let source = path.canonicalize()?;
        if !source.is_file() {
            return Err(AppError::Validation("Sandbox input must be a file.".into()));
        }
        cmd.arg("--ro-bind").arg(source).arg(path);
    }
    cmd.args([
        "--dir",
        "/run/framebridge-home",
        "--setenv",
        "HOME",
        "/run/framebridge-home",
        "--setenv",
        "XDG_CONFIG_HOME",
        "/run/framebridge-home/.config",
        "--setenv",
        "XDG_DATA_HOME",
        "/run/framebridge-home/.local/share",
        "--setenv",
        "XDG_CACHE_HOME",
        "/run/framebridge-home/.cache",
        "--setenv",
        "TMPDIR",
        "/tmp",
    ]);
    if workspace.is_none() {
        cmd.args(["--setenv", "PWD", "/tmp"]);
    }
    cmd.arg("--").arg(binary);
    Ok(cmd)
}
