use crate::error::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const APP_SLUG: &str = "framebridge-rust-studio";
pub const APP_ID: &str = "io.framebridge.ruststudio";

/// Tauri's AppImage AppRun exports PYTHONHOME/PYTHONPATH pointing into the
/// mounted AppDir. External Python-based agents and terminals launched from
/// FrameBridge must inherit the host Python configuration instead.
pub fn appimage_python_env_needs_scrub(
    appdir: Option<&std::ffi::OsStr>,
    pythonhome: Option<&std::ffi::OsStr>,
    pythonpath: Option<&std::ffi::OsStr>,
) -> (bool, bool) {
    let Some(appdir) = appdir else {
        return (false, false);
    };
    let appdir = appdir.to_string_lossy();
    if appdir.is_empty() {
        return (false, false);
    }
    let polluted = |value: Option<&std::ffi::OsStr>| {
        value.is_some_and(|v| v.to_string_lossy().contains(appdir.as_ref()))
    };
    (polluted(pythonhome), polluted(pythonpath))
}

/// Isolated XDG directories for FrameBridge Studio Rust Edition.
/// Never shares state with HyperFrames Studio, RAEA Studio, or legacy FrameBridge.
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub config_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub audio_data_dir: PathBuf,
    pub audio_cache_dir: PathBuf,
    pub db_path: PathBuf,
    pub backups_dir: PathBuf,
    pub projects_dir: PathBuf,
    pub previews_dir: PathBuf,
    pub snapshots_dir: PathBuf,
    pub secrets_path: PathBuf,
    pub custom_engines_dir: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> AppResult<Self> {
        let data_base = dirs::data_local_dir().unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("/tmp"))
                .join(".local/share")
        });
        let config_base = dirs::config_dir().unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("/tmp"))
                .join(".config")
        });
        let cache_base = dirs::cache_dir().unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("/tmp"))
                .join(".cache")
        });
        let data_dir = data_base.join(APP_SLUG);
        let config_dir = config_base.join(APP_SLUG);
        let cache_dir = cache_base.join(APP_SLUG);
        Self::from_roots_with_cache(data_dir, config_dir, cache_dir)
    }

    pub fn from_roots(data_dir: PathBuf, config_dir: PathBuf) -> AppResult<Self> {
        let cache_dir = data_dir.parent().unwrap_or(&data_dir).join("cache");
        Self::from_roots_with_cache(data_dir, config_dir, cache_dir)
    }

    pub fn from_roots_with_cache(
        data_dir: PathBuf,
        config_dir: PathBuf,
        cache_dir: PathBuf,
    ) -> AppResult<Self> {
        let backups_dir = data_dir.join("backups");
        let projects_dir = data_dir.join("projects");
        let previews_dir = data_dir.join("previews");
        let snapshots_dir = data_dir.join("snapshots");
        let audio_data_dir = data_dir.join("audio");
        let audio_cache_dir = cache_dir.join("audio");
        let custom_engines_dir = config_dir.join("engines");

        for dir in [
            &data_dir,
            &config_dir,
            &backups_dir,
            &projects_dir,
            &previews_dir,
            &snapshots_dir,
            &custom_engines_dir,
        ] {
            fs::create_dir_all(dir)?;
        }

        Ok(Self {
            db_path: data_dir.join("framebridge.db"),
            secrets_path: config_dir.join("secrets.json"),
            data_dir,
            config_dir,
            cache_dir,
            audio_data_dir,
            audio_cache_dir,
            backups_dir,
            projects_dir,
            previews_dir,
            snapshots_dir,
            custom_engines_dir,
        })
    }
}

/// Canonicalize a directory path and verify it exists and is a directory.
pub fn validate_existing_dir(path: &Path) -> AppResult<PathBuf> {
    if path.as_os_str().is_empty() {
        return Err(AppError::InvalidPath("Path cannot be empty".into()));
    }
    let canonical = fs::canonicalize(path)
        .map_err(|e| AppError::InvalidPath(format!("Cannot resolve '{}': {e}", path.display())))?;
    if !canonical.is_dir() {
        return Err(AppError::InvalidPath(format!(
            "'{}' is not a directory",
            canonical.display()
        )));
    }
    Ok(canonical)
}

/// Validate a target path before creation (rejects `..` traversal and null bytes).
pub fn validate_clean_subpath(rel: &str) -> AppResult<PathBuf> {
    if rel.contains('\0') {
        return Err(AppError::InvalidPath("Null byte in path".into()));
    }
    let p = Path::new(rel);
    if p.is_absolute() {
        return Err(AppError::InvalidPath(
            "Relative subpath required, got absolute path".into(),
        ));
    }
    for comp in p.components() {
        match comp {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(AppError::InvalidPath(format!(
                    "Path traversal segment disallowed: {rel}"
                )));
            }
            _ => {}
        }
    }
    Ok(p.to_path_buf())
}

/// Ensures `candidate` resolves inside `root` (prevents symlink escape / traversal).
pub fn ensure_within_root(root: &Path, candidate: &Path) -> AppResult<PathBuf> {
    let canon_root = fs::canonicalize(root).map_err(|e| {
        AppError::InvalidPath(format!("Cannot resolve root '{}': {e}", root.display()))
    })?;
    let canon_cand = fs::canonicalize(candidate).map_err(|e| {
        AppError::InvalidPath(format!(
            "Cannot resolve path '{}': {e}",
            candidate.display()
        ))
    })?;
    if canon_cand == canon_root || canon_cand.starts_with(&canon_root) {
        Ok(canon_cand)
    } else {
        Err(AppError::PermissionDenied(format!(
            "Access denied outside allowed root: {}",
            canon_cand.display()
        )))
    }
}

/// Sanitize a project name for filesystem directory creation.
pub fn slugify_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut last_dash = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "untitled-project".to_string()
    } else {
        trimmed
    }
}

/// Builds a PATH string suitable for GUI-launched Linux desktop apps where
/// `~/.local/bin`, `~/.cargo/bin`, `~/.nvm/versions/node/*/bin`, `~/.bun/bin`, etc.
/// may not be present in systemd/desktop session `PATH`.
pub fn build_enriched_path() -> String {
    static CACHED_PATH: OnceLock<String> = OnceLock::new();
    CACHED_PATH
        .get_or_init(|| {
            let mut dirs_vec: Vec<PathBuf> = Vec::new();
            let mut seen: HashSet<PathBuf> = HashSet::new();
            let mut push_dir = |p: PathBuf| {
                if p.is_dir() && seen.insert(p.clone()) {
                    dirs_vec.push(p);
                }
            };

            if let Some(home) = dirs::home_dir() {
                for rel in [
                    ".local/bin",
                    ".config/HyperFrames/agent-cli/bin",
                    ".cargo/bin",
                    ".bun/bin",
                    ".opencode/bin",
                    ".xkcode/bin",
                    ".volta/bin",
                    ".raea/bin",
                    ".gemini/antigravity-cli/bin",
                    ".local/share/pnpm",
                ] {
                    push_dir(home.join(rel));
                }

                // Latest nvm node bin if installed
                let nvm_dir = home.join(".nvm/versions/node");
                if let Ok(entries) = fs::read_dir(&nvm_dir) {
                    let mut versions: Vec<PathBuf> = entries
                        .flatten()
                        .map(|e| e.path().join("bin"))
                        .filter(|p| p.is_dir())
                        .collect();
                    versions.sort();
                    versions.reverse();
                    for v in versions {
                        push_dir(v);
                    }
                }
            }

            if let Ok(current) = std::env::var("PATH") {
                for p in std::env::split_paths(&current) {
                    push_dir(p);
                }
            }

            // Probe login shell PATH with a strict short timeout so GUI launches inherit user rc paths
            if let Some(shell_path) = probe_login_shell_path() {
                for p in std::env::split_paths(&shell_path) {
                    push_dir(p);
                }
            }

            for sys in ["/usr/local/bin", "/usr/bin", "/bin"] {
                push_dir(PathBuf::from(sys));
            }

            std::env::join_paths(dirs_vec)
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|_| std::env::var("PATH").unwrap_or_default())
        })
        .clone()
}

fn probe_login_shell_path() -> Option<String> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".into());
    let mut child = Command::new(shell)
        .args(["-lc", "printf '%s' \"$PATH\""])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_millis(1200);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() {
                    let out = child.wait_with_output().ok()?;
                    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    return if s.is_empty() { None } else { Some(s) };
                }
                return None;
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => return None,
        }
    }
}

/// Resolve an executable name or explicit path using the enriched PATH.
pub fn resolve_executable(cmd_or_path: &str) -> Option<PathBuf> {
    let trimmed = cmd_or_path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let p = Path::new(trimmed);
    if p.components().count() > 1 {
        return is_executable_file(p).then(|| p.to_path_buf());
    }
    let enriched = build_enriched_path();
    for dir in std::env::split_paths(&enriched) {
        let candidate = dir.join(trimmed);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    if let Ok(meta) = fs::metadata(path) {
        if meta.is_file() {
            let mode = meta.permissions().mode();
            return mode & 0o111 != 0;
        }
    }
    false
}

/// Local 0600 secret storage for user-configured custom HTTP API keys.
/// Secrets are never serialized to the frontend or written to logs.
#[derive(Debug, Clone)]
pub struct SecretStore {
    path: PathBuf,
    lock: std::sync::Arc<Mutex<()>>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct SecretFile {
    secrets: BTreeMap<String, String>,
}

impl SecretStore {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            lock: std::sync::Arc::new(Mutex::new(())),
        }
    }

    pub fn set(&self, key_ref: &str, secret_value: &str) -> AppResult<()> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| AppError::Internal("Secret lock poisoned".into()))?;
        let mut data = self.read_file_unlocked()?;
        if secret_value.trim().is_empty() {
            data.secrets.remove(key_ref);
        } else {
            data.secrets
                .insert(key_ref.to_string(), secret_value.to_string());
        }
        self.write_file_unlocked(&data)
    }

    pub fn get(&self, key_ref: &str) -> AppResult<Option<String>> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| AppError::Internal("Secret lock poisoned".into()))?;
        let data = self.read_file_unlocked()?;
        Ok(data.secrets.get(key_ref).cloned())
    }

    pub fn has(&self, key_ref: &str) -> bool {
        self.get(key_ref).ok().flatten().is_some()
    }

    pub fn delete(&self, key_ref: &str) -> AppResult<()> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| AppError::Internal("Secret lock poisoned".into()))?;
        let mut data = self.read_file_unlocked()?;
        data.secrets.remove(key_ref);
        self.write_file_unlocked(&data)
    }

    fn read_file_unlocked(&self) -> AppResult<SecretFile> {
        if !self.path.exists() {
            return Ok(SecretFile::default());
        }
        let raw = fs::read_to_string(&self.path)?;
        if raw.trim().is_empty() {
            return Ok(SecretFile::default());
        }
        Ok(serde_json::from_str(&raw)?)
    }

    fn write_file_unlocked(&self, data: &SecretFile) -> AppResult<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(data)?;
        fs::write(&self.path, json)?;
        let perms = fs::Permissions::from_mode(0o600);
        fs::set_permissions(&self.path, perms)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_path_traversal() {
        assert!(validate_clean_subpath("../etc/passwd").is_err());
        assert!(validate_clean_subpath("/abs/path").is_err());
        assert!(validate_clean_subpath("assets/clip.mp4").is_ok());
    }

    #[test]
    fn enforces_root_containment() {
        let tmp = std::env::temp_dir().join(format!("fb_root_test_{}", uuid::Uuid::new_v4()));
        let sub = tmp.join("assets");
        let outside = std::env::temp_dir();
        fs::create_dir_all(&sub).unwrap();
        let file_in = sub.join("test.txt");
        fs::write(&file_in, "ok").unwrap();

        assert!(ensure_within_root(&tmp, &file_in).is_ok());
        assert!(ensure_within_root(&tmp, &outside).is_err());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn appimage_python_environment_is_scrubbed_only_when_polluted() {
        use std::ffi::OsStr;
        let appdir = OsStr::new("/tmp/appimage_extracted_abc");
        let home = OsStr::new("/tmp/appimage_extracted_abc/usr/");
        let path = OsStr::new("/tmp/appimage_extracted_abc/usr/share/pyshared/:/tmp/appimage_extracted_abc");
        assert_eq!(appimage_python_env_needs_scrub(Some(appdir), Some(home), Some(path)), (true, true));
        assert_eq!(appimage_python_env_needs_scrub(Some(appdir), Some(OsStr::new("/usr")), None), (false, false));
        assert_eq!(appimage_python_env_needs_scrub(None, Some(home), Some(path)), (false, false));
        assert_eq!(appimage_python_env_needs_scrub(Some(appdir), None, None), (false, false));
    }

    #[test]
    fn secret_store_permissions_are_0600() {
        let tmp = std::env::temp_dir().join(format!("fb_sec_test_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let store = SecretStore::new(tmp.join("secrets.json"));
        store.set("profile-1", "sk-test-12345").unwrap();
        let mode = fs::metadata(tmp.join("secrets.json"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(
            store.get("profile-1").unwrap().as_deref(),
            Some("sk-test-12345")
        );
        let _ = fs::remove_dir_all(&tmp);
    }
}
