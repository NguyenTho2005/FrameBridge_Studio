use crate::error::{AppError, AppResult};
use crate::paths::{ensure_within_root, validate_clean_subpath, APP_SLUG};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

/// Isolated directory layout for the NLE Video Editor.
/// Never modifies or shares tables/caches with existing FrameBridge workspaces.
#[derive(Debug, Clone)]
pub struct NlePaths {
    pub root_data_dir: PathBuf,
    pub db_path: PathBuf,
    pub projects_dir: PathBuf,
    pub templates_dir: PathBuf,
    pub plugins_dir: PathBuf,
    pub ai_models_dir: PathBuf,
    pub cache_root: PathBuf,
    pub thumbnails_dir: PathBuf,
    pub waveforms_dir: PathBuf,
    pub previews_dir: PathBuf,
    pub proxies_dir: PathBuf,
    pub staging_dir: PathBuf,
}

impl NlePaths {
    pub fn resolve(app_data_dir: &Path) -> AppResult<Self> {
        let cache_base = dirs::cache_dir().unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("/tmp"))
                .join(".cache")
        });
        Self::from_roots(
            app_data_dir.join("video-editor"),
            cache_base.join(APP_SLUG).join("video-editor"),
        )
    }

    pub fn from_roots(root_data_dir: PathBuf, cache_root: PathBuf) -> AppResult<Self> {
        let projects_dir = root_data_dir.join("projects");
        let templates_dir = root_data_dir.join("templates");
        let plugins_dir = root_data_dir.join("plugins");
        let ai_models_dir = root_data_dir.join("ai-models");

        let thumbnails_dir = cache_root.join("thumbnails");
        let waveforms_dir = cache_root.join("waveforms");
        let previews_dir = cache_root.join("previews");
        let proxies_dir = cache_root.join("proxies");
        let staging_dir = cache_root.join("staging");

        for dir in [
            &root_data_dir,
            &projects_dir,
            &templates_dir,
            &plugins_dir,
            &ai_models_dir,
            &cache_root,
            &thumbnails_dir,
            &waveforms_dir,
            &previews_dir,
            &proxies_dir,
            &staging_dir,
        ] {
            fs::create_dir_all(dir)?;
        }

        Ok(Self {
            db_path: root_data_dir.join("nle.db"),
            root_data_dir,
            projects_dir,
            templates_dir,
            plugins_dir,
            ai_models_dir,
            cache_root,
            thumbnails_dir,
            waveforms_dir,
            previews_dir,
            proxies_dir,
            staging_dir,
        })
    }

    pub fn project_dir(&self, project_id: &str) -> AppResult<PathBuf> {
        let rel = validate_clean_subpath(project_id)?;
        let dir = self.projects_dir.join(rel);
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    pub fn project_recovery_path(&self, project_id: &str) -> AppResult<PathBuf> {
        Ok(self.project_dir(project_id)?.join("recovery.fbnle.json"))
    }
}

/// Allowlist of canonical file paths that the lazy `NleMediaTransport` is permitted to stream.
/// Prevents arbitrary local filesystem reads through the loopback media endpoint.
#[derive(Debug, Default)]
pub struct NlePathAllowlist {
    allowed_files: RwLock<HashSet<PathBuf>>,
}

impl NlePathAllowlist {
    pub fn allow(&self, path: &Path) {
        if let Ok(canon) = fs::canonicalize(path) {
            if let Ok(mut guard) = self.allowed_files.write() {
                guard.insert(canon);
            }
        }
    }

    pub fn allow_many<I, P>(&self, paths: I)
    where
        I: IntoIterator<Item = P>,
        P: AsRef<Path>,
    {
        if let Ok(mut guard) = self.allowed_files.write() {
            for p in paths {
                if let Ok(canon) = fs::canonicalize(p.as_ref()) {
                    guard.insert(canon);
                }
            }
        }
    }

    pub fn is_authorized(&self, candidate: &Path, nle_paths: &NlePaths) -> Result<PathBuf, (u16, &'static str)> {
        let canon = fs::canonicalize(candidate).map_err(|_| (404, "Media file not found"))?;
        if !canon.is_file() {
            return Err((404, "Media target is not a file"));
        }

        // Always allow files inside NLE caches (thumbnails, previews, proxies) or NLE project dirs.
        for root in [&nle_paths.cache_root, &nle_paths.projects_dir] {
            if let Ok(canon_root) = fs::canonicalize(root) {
                if canon.starts_with(&canon_root) {
                    return Ok(canon);
                }
            }
        }

        // Explicitly registered external NLE source assets.
        if let Ok(guard) = self.allowed_files.read() {
            if guard.contains(&canon) {
                return Ok(canon);
            }
        }

        Err((403, "Access denied outside authorized NLE media paths"))
    }
}

pub fn validate_plugin_entry_path(plugin_dir: &Path, entry_rel: &str) -> AppResult<PathBuf> {
    let rel = validate_clean_subpath(entry_rel)?;
    let full = plugin_dir.join(rel);
    ensure_within_root(plugin_dir, &full)
}

pub fn escape_ffmpeg_filter_path(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "\\\\")
        .replace(':', "\\:")
        .replace('\'', "\\'")
        .replace('[', "\\[")
        .replace(']', "\\]")
        .replace(',', "\\,")
        .replace(';', "\\;")
}

pub fn validate_safe_output_path(path: &Path) -> AppResult<PathBuf> {
    if path.as_os_str().is_empty() {
        return Err(AppError::InvalidPath("Output path cannot be empty".into()));
    }
    if path.to_string_lossy().contains('\0') {
        return Err(AppError::InvalidPath("Output path contains null byte".into()));
    }
    if !path.is_absolute() {
        return Err(AppError::InvalidPath("Output path must be absolute".into()));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    Ok(path.to_path_buf())
}
