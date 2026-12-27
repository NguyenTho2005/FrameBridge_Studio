use super::{
    find_latest_rendered_video, validation_details, CompositionInfo, EngineStatus,
    ValidationReport, VideoEngineAdapter,
};
use crate::agents::discovery::{probe_version, run_quick_in_env};
use crate::engines::media_probe::probe_media;
use crate::error::{AppError, AppResult};
use crate::paths::{build_enriched_path, resolve_executable};
use regex::Regex;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

const GSAP_PATH: &str = "assets/gsap-3.14.2.min.js";
const GSAP_INTEGRITY: &str =
    "sha384-sG0Hv1tP1lZCk9KQmrIbY/XNwi+OY84GQqhMscbnsoBFqAz8KNCil1kvfL3Hbbk2";
const GSAP: &[u8] = include_bytes!("../../vendor/gsap-3.14.2.min.js");

pub struct HyperFramesAdapter;

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HyperFramesCacheReport {
    pub cache_dir: String,
    pub valid: bool,
    pub repaired: bool,
    pub fallback_used: bool,
    pub browser_binary: Option<String>,
    pub reason: Option<String>,
}

fn find_chrome_binary_in(dir: &Path, depth: usize) -> Option<PathBuf> {
    if depth == 0 || !dir.is_dir() {
        return None;
    }
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if entry.file_type().is_ok_and(|ft| ft.is_file()) {
            let is_match = if cfg!(windows) {
                name_str.eq_ignore_ascii_case("chrome-headless-shell.exe")
            } else {
                name_str == "chrome-headless-shell"
            };
            if is_match && crate::paths::resolve_executable(&path.to_string_lossy()).is_some() {
                return Some(path);
            }
        } else if entry.file_type().is_ok_and(|ft| ft.is_dir()) {
            if let Some(found) = find_chrome_binary_in(&path, depth - 1) {
                return Some(found);
            }
        }
    }
    None
}

fn find_existing_browser(cache_dir: &Path) -> Option<String> {
    let mut roots = vec![cache_dir.join("chrome")];
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join(".cache/hyperframes/chrome"));
        roots.push(home.join(".config/HyperFrames/cli-browser"));
        #[cfg(target_os = "macos")]
        roots.push(home.join("Library/Application Support/HyperFrames/cli-browser"));
    }
    for root in roots {
        if let Some(found) = find_chrome_binary_in(&root, 4) {
            return Some(found.to_string_lossy().into_owned());
        }
    }
    None
}

#[cfg(unix)]
fn check_private_cache_unix(path: &Path, root: &Path) -> Result<(), String> {
    use std::collections::HashSet;
    use std::os::unix::fs::MetadataExt;

    let uid = unsafe { libc::geteuid() };

    fn is_within(child: &Path, parent: &Path) -> bool {
        child.starts_with(parent)
    }

    fn walk(
        target: &Path,
        top: &Path,
        uid: u32,
        links: &mut HashSet<PathBuf>,
    ) -> Result<(), String> {
        let mut cur = target.to_path_buf();
        loop {
            if let Ok(meta) = fs::symlink_metadata(&cur) {
                let ft = meta.file_type();
                let mode = meta.mode();
                let foreign_owner = meta.uid() != uid && meta.uid() != 0;
                let sticky_dir = ft.is_dir() && (mode & 0o1000) != 0;
                let writable_other =
                    !ft.is_symlink() && (mode & 0o022) != 0 && (is_within(&cur, top) || !sticky_dir);
                if foreign_owner || writable_other {
                    return Err(format!(
                        "{} can be changed by another user account (mode {:o}, uid {})",
                        cur.display(),
                        mode & 0o7777,
                        meta.uid()
                    ));
                }
                if ft.is_symlink() {
                    if !links.insert(cur.clone()) {
                        return Err(format!("Symlink loop detected at {}", cur.display()));
                    }
                    let raw = fs::read_link(&cur)
                        .map_err(|e| format!("Cannot read symlink {}: {e}", cur.display()))?;
                    let resolved = if raw.is_absolute() {
                        raw
                    } else {
                        cur.parent().unwrap_or(Path::new("/")).join(raw)
                    };
                    walk(&resolved, top, uid, links)?;
                    links.remove(&cur);
                }
            }
            let Some(parent) = cur.parent() else {
                break;
            };
            if parent == cur {
                break;
            }
            cur = parent.to_path_buf();
        }
        Ok(())
    }

    let top = if root.is_absolute() {
        root.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")).join(root)
    };
    let at = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")).join(path)
    };
    let mut links = HashSet::new();
    walk(&at, &top, uid, &mut links)?;
    if let (Ok(real_top), Ok(real_at)) = (fs::canonicalize(&top), fs::canonicalize(&at)) {
        if !is_within(&real_at, &real_top) {
            return Err(format!(
                "{} resolves outside cache root {}",
                at.display(),
                top.display()
            ));
        }
        let mut links2 = HashSet::new();
        walk(&real_at, &real_top, uid, &mut links2)?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn check_private_cache_unix(_path: &Path, _root: &Path) -> Result<(), String> {
    Ok(())
}

fn ensure_private_candidate(dir: &Path, create: bool) -> Result<(), String> {
    check_private_cache_unix(dir, dir)?;
    if create {
        if let Some(parent) = dir.parent() {
            if !parent.exists() {
                crate::platform::create_dir_private(parent)
                    .map_err(|e| format!("Cannot create {}: {e}", parent.display()))?;
            }
        }
        if !dir.exists() {
            crate::platform::create_dir_private(dir)
                .map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
        }
        check_private_cache_unix(dir, dir)?;
    }
    Ok(())
}

/// Resolve a private HyperFrames browser cache directory without modifying `/home`,
/// `$HOME`, `~/.cache`, or other applications' directories.
pub fn resolve_private_cache_dir(preferred: Option<&Path>) -> HyperFramesCacheReport {
    let mut first_error: Option<String> = None;
    let mut candidates: Vec<(PathBuf, bool, bool)> = Vec::new(); // (dir, is_fallback, create)

    if let Some(explicit) = std::env::var_os("HYPERFRAMES_CACHE_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
    {
        if explicit.is_absolute() {
            candidates.push((explicit, false, false));
        } else {
            first_error = Some("HYPERFRAMES_CACHE_DIR must be an absolute path".into());
        }
    }
    if let Some(home) = dirs::home_dir() {
        let default_hf = home.join(".cache/hyperframes");
        candidates.push((default_hf, false, false));
    }
    if let Some(pref) = preferred {
        candidates.push((pref.to_path_buf(), true, true));
    }
    #[cfg(unix)]
    {
        if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
        {
            candidates.push((runtime.join("framebridge-hyperframes-cache"), true, true));
        }
        let uid = unsafe { libc::geteuid() };
        candidates.push((
            PathBuf::from(format!("/tmp/framebridge-hf-cache-{uid}")),
            true,
            true,
        ));
    }

    for (dir, is_fallback, create) in candidates {
        let exists = dir.exists();
        match ensure_private_candidate(&dir, create && !exists || create) {
            Ok(()) => {
                // Re-check default non-created dir only counts as valid if it passes ancestors.
                let browser_binary = find_existing_browser(&dir);
                return HyperFramesCacheReport {
                    cache_dir: dir.to_string_lossy().into_owned(),
                    valid: true,
                    repaired: false,
                    fallback_used: is_fallback || first_error.is_some(),
                    browser_binary,
                    reason: first_error,
                };
            }
            Err(err) => {
                if first_error.is_none() {
                    first_error = Some(err);
                }
            }
        }
    }

    let fallback = preferred
        .map(PathBuf::from)
        .or_else(|| dirs::cache_dir().map(|c| c.join("framebridge-rust-studio/hyperframes")))
        .unwrap_or_else(|| std::env::temp_dir().join("framebridge-hyperframes-cache"));
    HyperFramesCacheReport {
        cache_dir: fallback.to_string_lossy().into_owned(),
        valid: false,
        repaired: false,
        fallback_used: false,
        browser_binary: None,
        reason: first_error.or_else(|| Some("No private cache directory available".into())),
    }
}

/// Safely tighten permissions to `0700` ONLY on FrameBridge-owned HyperFrames cache
/// directories. Never modifies `/home`, `$HOME`, `~/.cache`, or other apps' directories.
pub fn repair_private_cache_dir(preferred: Option<&Path>) -> AppResult<HyperFramesCacheReport> {
    let owned_dir = preferred
        .map(PathBuf::from)
        .or_else(|| dirs::cache_dir().map(|c| c.join("framebridge-rust-studio/hyperframes")));
    let mut repaired = false;

    #[cfg(unix)]
    if let Some(ref dir) = owned_dir {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::symlink_metadata(dir) {
            let uid = unsafe { libc::geteuid() };
            use std::os::unix::fs::MetadataExt;
            if meta.file_type().is_dir() && meta.uid() == uid && (meta.mode() & 0o077) != 0 {
                fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
                repaired = true;
            }
        }
    }

    let mut report = resolve_private_cache_dir(owned_dir.as_deref());
    report.repaired = repaired;
    Ok(report)
}

fn gsap_script() -> String {
    format!(r#"<script src="{GSAP_PATH}" integrity="{GSAP_INTEGRITY}"></script>"#)
}

/// Install a known dependency for a template or an explicitly requested source edit.
pub(crate) fn prepare_gsap(project_dir: &Path) -> AppResult<String> {
    let assets = project_dir.join("assets");
    fs::create_dir_all(&assets)?;
    if !fs::canonicalize(&assets)?.starts_with(fs::canonicalize(project_dir)?) {
        return Err(AppError::PermissionDenied(
            "HyperFrames assets directory resolves outside the project".into(),
        ));
    }
    let path = project_dir.join(GSAP_PATH);
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(mut file) => {
            if let Err(error) = file.write_all(GSAP) {
                let _ = fs::remove_file(&path);
                return Err(error.into());
            }
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => verify_gsap(&path)?,
        Err(error) => return Err(error.into()),
    }
    Ok(gsap_script())
}

fn verify_gsap(path: &Path) -> AppResult<()> {
    let file = crate::platform::open_file_nofollow(path, true)
        .map_err(|error| {
            AppError::Validation(format!(
                "Cannot read pinned GSAP {}: {error}",
                path.display()
            ))
        })?;
    if file.metadata()?.is_file() {
        let mut bytes = Vec::new();
        file.take(GSAP.len() as u64 + 1).read_to_end(&mut bytes)?;
        if bytes == GSAP {
            return Ok(());
        }
    }
    Err(AppError::Validation(format!(
        "Pinned GSAP integrity check failed for {}",
        path.display()
    )))
}

fn gsap_script_tag_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?is)<script\b[^>]*\bsrc\s*=\s*(?:"[^"]*"|'[^']*')[^>]*>\s*</script\s*>"#,
        )
        .expect("static GSAP script tag regex")
    })
}

fn script_src_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?is)\bsrc\s*=\s*(?:"([^"]*)"|'([^']*)')"#)
            .expect("static script src regex")
    })
}

fn gsap_core_filename_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?i)^gsap(?:-\d+(?:\.\d+)*)?(?:\.min)?\.js$"#)
            .expect("static GSAP core filename regex")
    })
}

fn script_src(tag: &str) -> Option<String> {
    let captures = script_src_regex().captures(tag)?;
    captures
        .get(1)
        .or_else(|| captures.get(2))
        .map(|value| value.as_str().trim().to_string())
}

fn is_gsap_core_src(src: &str) -> bool {
    let path = src.split(['?', '#']).next().unwrap_or(src);
    let filename = path.rsplit('/').next().unwrap_or(path);
    gsap_core_filename_regex().is_match(filename)
}

/// Ensure the pinned local GSAP asset exists and replace any remote, stale, or
/// non-canonical GSAP core script tag with the verified local tag. Returns true
/// when the entry HTML was modified.
pub(crate) fn ensure_project_gsap(project_dir: &Path, entry: &Path) -> AppResult<bool> {
    let pinned = prepare_gsap(project_dir)?;
    let root = fs::canonicalize(project_dir)?;
    let entry = fs::canonicalize(entry)?;
    if !entry.starts_with(&root) {
        return Err(AppError::PermissionDenied(
            "HyperFrames entry resolves outside the project".into(),
        ));
    }
    let raw = fs::read_to_string(&entry)?;
    let mut output = String::with_capacity(raw.len());
    let mut cursor = 0;
    let mut kept_pinned = false;
    for tag in gsap_script_tag_regex().find_iter(&raw) {
        let Some(src) = script_src(tag.as_str()) else {
            continue;
        };
        if !is_gsap_core_src(&src) {
            continue;
        }
        output.push_str(&raw[cursor..tag.start()]);
        if !kept_pinned {
            output.push_str(&pinned);
            kept_pinned = true;
        }
        cursor = tag.end();
    }
    output.push_str(&raw[cursor..]);
    if output != raw {
        fs::write(&entry, &output)?;
    }
    for tag in gsap_script_tag_regex().find_iter(&output) {
        if script_src(tag.as_str()).is_some_and(|src| is_gsap_core_src(&src))
            && tag.as_str().trim() != pinned.as_str()
        {
            return Err(AppError::Validation(format!(
                "Remote or unmanaged GSAP reference remains in {}",
                entry.display()
            )));
        }
    }
    Ok(output != raw)
}

impl HyperFramesAdapter {
    fn is_headless_cli(candidate: &Path) -> bool {
        let Ok(canonical) = fs::canonicalize(candidate) else {
            return false;
        };
        !canonical.starts_with("/opt/hyperframes")
            && canonical
                .file_name()
                .is_some_and(|name| name != "HyperFrames")
    }

    /// Well-known locations where the official HyperFrames desktop package installs
    /// its bundled headless CLI wrapper (outside the desktop GUI binary in /opt).
    fn known_cli_candidates_in_home(home: &Path) -> Vec<PathBuf> {
        let mut cands = vec![
            home.join(".config/HyperFrames/agent-cli/bin/hyperframes"),
            home.join(".config/HyperFrames/agent-cli/bin/hyperframes-cli"),
        ];
        #[cfg(target_os = "macos")]
        {
            cands.push(home.join("Library/Application Support/HyperFrames/agent-cli/bin/hyperframes"));
            cands.push(home.join("Library/Application Support/HyperFrames/agent-cli/bin/hyperframes-cli"));
        }
        #[cfg(windows)]
        {
            if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
                cands.push(appdata.join(r"HyperFrames\agent-cli\bin\hyperframes.cmd"));
                cands.push(appdata.join(r"HyperFrames\agent-cli\bin\hyperframes.exe"));
            }
        }
        cands
    }

    fn detect_cli_in_home(home: Option<&Path>) -> Option<PathBuf> {
        let configured = std::env::var_os("FRAMEBRIDGE_HYPERFRAMES_CLI").map(PathBuf::from);
        if let Some(configured) = configured {
            return configured
                .is_absolute()
                .then(|| resolve_executable(&configured.to_string_lossy()))
                .flatten()
                .filter(|path| Self::is_headless_cli(path));
        }
        for name in ["hyperframes-cli", "hyperframes"] {
            for directory in std::env::split_paths(&build_enriched_path()) {
                let candidate = directory.join(name);
                if let Some(path) = resolve_executable(&candidate.to_string_lossy())
                    .filter(|path| Self::is_headless_cli(path))
                {
                    return Some(path);
                }
            }
        }
        if let Some(home) = home {
            for candidate in Self::known_cli_candidates_in_home(home) {
                if let Some(path) = resolve_executable(&candidate.to_string_lossy())
                    .filter(|path| Self::is_headless_cli(path))
                {
                    return Some(path);
                }
            }
        }
        None
    }

    fn detect_cli() -> Option<PathBuf> {
        Self::detect_cli_in_home(dirs::home_dir().as_deref())
    }

    fn project_cli(project_dir: &Path) -> Option<PathBuf> {
        if std::env::var_os("FRAMEBRIDGE_HYPERFRAMES_CLI").is_some() {
            return Self::detect_cli();
        }
        let local = project_dir.join("node_modules/.bin/hyperframes");
        resolve_executable(&local.to_string_lossy())
            .filter(|path| Self::is_headless_cli(path))
            .or_else(Self::detect_cli)
    }

    pub fn resolved_cache_dir_env() -> Option<(String, String)> {
        let preferred = dirs::cache_dir().map(|c| c.join("framebridge-rust-studio/hyperframes"));
        let report = resolve_private_cache_dir(preferred.as_deref());
        report
            .valid
            .then(|| ("HYPERFRAMES_CACHE_DIR".to_string(), report.cache_dir))
    }

    fn detect_studio_gui() -> Option<String> {
        #[cfg(target_os = "linux")]
        let candidates: Vec<PathBuf> = vec![PathBuf::from("/usr/bin/hyperframes")];
        #[cfg(target_os = "macos")]
        let candidates: Vec<PathBuf> = vec![
            PathBuf::from("/Applications/HyperFrames.app"),
            dirs::home_dir()
                .map(|h| h.join("Applications/HyperFrames.app"))
                .unwrap_or_default(),
        ];
        #[cfg(windows)]
        let candidates: Vec<PathBuf> = {
            let mut v = Vec::new();
            if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
                v.push(local.join(r"Programs\HyperFrames\HyperFrames.exe"));
            }
            if let Some(pf) = std::env::var_os("ProgramFiles").map(PathBuf::from) {
                v.push(pf.join(r"HyperFrames\HyperFrames.exe"));
            }
            v
        };
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        let candidates: Vec<PathBuf> = Vec::new();

        candidates
            .into_iter()
            .find(|p| !p.as_os_str().is_empty() && p.exists())
            .map(|p| p.to_string_lossy().into_owned())
    }
}

impl VideoEngineAdapter for HyperFramesAdapter {
    fn id(&self) -> &str {
        "hyperframes"
    }

    fn display_name(&self) -> &str {
        "HyperFrames"
    }

    fn detect(&self) -> EngineStatus {
        let cli = Self::detect_cli();
        let studio_gui = Self::detect_studio_gui();
        let version = cli.as_deref().and_then(probe_version);
        let cache_report = resolve_private_cache_dir(
            dirs::cache_dir()
                .map(|c| c.join("framebridge-rust-studio/hyperframes"))
                .as_deref(),
        );
        let cache_note = if cache_report.valid {
            format!(
                " Cache: {}{}.",
                cache_report.cache_dir,
                if cache_report.fallback_used {
                    " (private fallback)"
                } else {
                    ""
                }
            )
        } else {
            format!(
                " Cache warning: {}.",
                cache_report.reason.as_deref().unwrap_or("unavailable")
            )
        };
        let notes = if cli.is_some() {
            format!("HyperFrames CLI detected for headless composition rendering.{cache_note}")
        } else if let Some(ref gui) = studio_gui {
            format!("HyperFrames Studio desktop entry found at {gui} (not launched automatically). Install `hyperframes` CLI or set FRAMEBRIDGE_HYPERFRAMES_CLI to the path of an installed headless CLI.{cache_note}")
        } else {
            format!("HyperFrames CLI not found in PATH. Projects can still be authored by AI agents and rendered once `hyperframes` CLI is available.{cache_note}")
        };

        let cli_installed = cli.is_some();
        let node = resolve_executable("node");
        let ffmpeg = resolve_executable("ffmpeg");
        EngineStatus {
            id: self.id().into(),
            display_name: self.display_name().into(),
            installed: cli_installed,
            cli_path: cli.map(|p| p.to_string_lossy().into_owned()),
            version,
            studio_gui_path: studio_gui,
            notes,
            platform_supported: true,
            platform_status: if cli_installed {
                "ready".into()
            } else {
                "missing_runtime".into()
            },
            supported_platforms: vec!["linux".into(), "windows".into(), "macos".into()],
            managed_size_bytes: None,
            license: Some("See HyperFrames distribution terms".into()),
            dependencies: vec![
                super::EngineDependency {
                    name: "Node.js".into(),
                    installed: node.is_some(),
                    path: node.map(|p| p.to_string_lossy().into_owned()),
                },
                super::EngineDependency {
                    name: "FFmpeg".into(),
                    installed: ffmpeg.is_some(),
                    path: ffmpeg.map(|p| p.to_string_lossy().into_owned()),
                },
            ],
        }
    }

    fn init_project(&self, project_dir: &Path, template_id: &str) -> AppResult<()> {
        fs::create_dir_all(project_dir.join("assets"))?;
        fs::create_dir_all(project_dir.join("out"))?;

        let index_path = project_dir.join("index.html");
        if index_path.exists() {
            return Ok(());
        }

        let gsap = prepare_gsap(project_dir)?;
        let (width, height, duration) = match template_id {
            "vertical-short-hyperframes" | "mech-pixel-short" => (1080, 1920, 10),
            "square-hyperframes" => (1080, 1080, 8),
            _ => (1920, 1080, 8),
        };

        let html = format!(
            r#"<!doctype html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1.0" />
    <title>FrameBridge HyperFrames Composition</title>
    <style>
      html, body {{
        margin: 0;
        width: 100%;
        height: 100%;
        background: #090d16;
        color: #f8fafc;
        font-family: system-ui, -apple-system, sans-serif;
        overflow: hidden;
      }}
      #root {{
        position: relative;
        width: {width}px;
        height: {height}px;
        display: flex;
        align-items: center;
        justify-content: center;
      }}
      .scene {{
        position: absolute;
        inset: 0;
        display: flex;
        flex-direction: column;
        align-items: center;
        justify-content: center;
        padding: 64px;
        text-align: center;
      }}
      .title {{
        font-size: 64px;
        font-weight: 700;
        letter-spacing: -0.02em;
        color: #38bdf8;
      }}
      .subtitle {{
        margin-top: 20px;
        font-size: 28px;
        color: #cbd5e1;
      }}
    </style>
  </head>
  <body>
    <div id="root"
         data-composition-id="main"
         data-width="{width}"
         data-height="{height}"
         data-fps="30"
         data-duration="{duration}">
      <section class="scene" data-track="Scenes" data-label="Opening Hook" data-start="0" data-duration="4">
        <div class="title" data-track="Typography" data-label="Main Headline" data-start="0.3" data-duration="3.5">FrameBridge Studio</div>
        <div class="subtitle" data-track="Typography" data-label="Subtitle" data-start="0.8" data-duration="3.0">Code-to-Video Composition</div>
      </section>
      <section class="scene" data-track="Scenes" data-label="Feature Showcase" data-start="4" data-duration="{rem}">
        <div class="title" data-track="Typography" data-label="Scene 2 Title" data-start="4.2" data-duration="3.8">Ready for AI Generation</div>
      </section>
    </div>
    {gsap}
    <script>
      window.__timelines = window.__timelines || {{}};
      window.__timelines.main = gsap.timeline({{ paused: true }}).to({{}}, {{ duration: {duration} }});
      window.__hfSeek = function (t) {{
        var root = document.getElementById('root');
        if (root) root.dataset.currentTime = String(t);
      }};
    </script>
  </body>
</html>
"#,
            rem = duration - 4
        );
        fs::write(&index_path, html)?;
        Ok(())
    }

    fn inspect_composition(&self, project_dir: &Path) -> AppResult<CompositionInfo> {
        let entry = find_html_entry(project_dir);
        let mut width = 1920u32;
        let mut height = 1080u32;
        let mut fps = 30.0f64;
        let mut duration_secs = 8.0f64;
        let mut composition_id = "main".to_string();

        if let Some(ref entry_path) = entry {
            if let Ok(raw) = fs::read_to_string(entry_path) {
                if let Some(v) = extract_attr(&raw, "data-composition-id") {
                    composition_id = v;
                }
                if let Some(v) = extract_attr(&raw, "data-width").and_then(|s| s.parse().ok()) {
                    width = v;
                }
                if let Some(v) = extract_attr(&raw, "data-height").and_then(|s| s.parse().ok()) {
                    height = v;
                }
                if let Some(v) = extract_attr(&raw, "data-fps").and_then(|s| s.parse().ok()) {
                    fps = v;
                }
                if let Some(v) = extract_attr(&raw, "data-duration").and_then(|s| s.parse().ok()) {
                    duration_secs = v;
                }
            }
        }

        let latest_output = find_latest_rendered_video(project_dir);
        if let Some(ref out_p) = latest_output {
            if let Ok(meta) = probe_media(out_p) {
                if meta.duration_secs > 0.0 {
                    duration_secs = meta.duration_secs;
                }
                if let (Some(w), Some(h)) = (meta.width, meta.height) {
                    width = w;
                    height = h;
                }
                if let Some(f) = meta.fps {
                    fps = f;
                }
            }
        }

        Ok(CompositionInfo {
            engine_id: self.id().into(),
            entry_file: entry.map(|p| p.to_string_lossy().into_owned()),
            composition_id,
            width,
            height,
            fps,
            duration_secs,
            live_preview_url: None,
            latest_output_path: latest_output.map(|p| p.to_string_lossy().into_owned()),
        })
    }

    fn validate_project(&self, project_dir: &Path) -> AppResult<ValidationReport> {
        let mut checks = Vec::new();
        let mut errors = Vec::new();
        let mut warnings = Vec::new();

        match find_html_entry(project_dir) {
            Some(entry) => {
                checks.push(format!("Found composition entry: {}", entry.display()));
                match ensure_project_gsap(project_dir, &entry) {
                    Ok(true) => checks
                        .push("Normalized GSAP to the verified pinned local asset.".into()),
                    Ok(false) => {}
                    Err(error) => errors.push(error.to_string()),
                }
                let raw = fs::read_to_string(&entry).unwrap_or_default();
                if !raw.contains("data-composition-id") {
                    warnings.push("Entry HTML does not declare `data-composition-id`.".into());
                } else {
                    checks.push("Verified `data-composition-id` attribute.".into());
                }
                if !raw.contains("data-duration") {
                    warnings.push("Entry HTML does not declare `data-duration`.".into());
                }
            }
            None => {
                errors.push("No `index.html` or `composition.html` found in project root.".into());
            }
        }

        if let (Some(cli), Some(entry)) =
            (Self::project_cli(project_dir), find_html_entry(project_dir))
        {
            let target = if entry == project_dir.join("index.html") {
                project_dir
            } else {
                &entry
            };
            let extra_env = self.extra_render_env(project_dir);
            match run_quick_in_env(
                &cli,
                &["lint", target.to_string_lossy().as_ref()],
                Some(project_dir),
                &extra_env,
                Duration::from_secs(30),
            ) {
                Some(result) if result.success => checks.push("HyperFrames lint passed.".into()),
                Some(result) => errors.push(format!(
                    "HyperFrames lint failed: {}",
                    validation_details(&result)
                )),
                None => errors.push("HyperFrames lint failed to start or timed out.".into()),
            }
        } else if Self::project_cli(project_dir).is_none() {
            errors.push("HyperFrames CLI unavailable. Set FRAMEBRIDGE_HYPERFRAMES_CLI or make the CLI available on PATH.".into());
        }

        Ok(ValidationReport {
            valid: errors.is_empty(),
            checks,
            errors,
            warnings,
        })
    }

    fn extra_render_env(&self, _project_dir: &Path) -> Vec<(String, String)> {
        Self::resolved_cache_dir_env().into_iter().collect()
    }

    fn build_render_command(
        &self,
        project_dir: &Path,
        quality: &str,
        output_path: &Path,
    ) -> AppResult<(PathBuf, Vec<String>)> {
        let entry = find_html_entry(project_dir).ok_or_else(|| {
            AppError::Validation("No index.html found in HyperFrames project".into())
        })?;

        ensure_project_gsap(project_dir, &entry)?;

        let bin = Self::project_cli(project_dir).ok_or_else(|| AppError::Unavailable(
            "HyperFrames CLI unavailable. Set FRAMEBRIDGE_HYPERFRAMES_CLI to an absolute path, or make the CLI available on PATH or in project node_modules.".into()
        ))?;
        let mut args = vec![
            "render".into(),
            project_dir.to_string_lossy().into_owned(),
            "-o".into(),
            output_path.to_string_lossy().into_owned(),
            "--quality".into(),
            if quality == "draft" {
                "draft".into()
            } else {
                "high".into()
            },
        ];
        if entry != project_dir.join("index.html") {
            let relative = entry.strip_prefix(project_dir).unwrap_or(&entry);
            args.extend([
                "--composition".into(),
                relative.to_string_lossy().into_owned(),
            ]);
        }
        Ok((bin, args))
    }
}

pub fn find_html_entry(project_dir: &Path) -> Option<PathBuf> {
    for name in ["index.html", "composition.html", "src/index.html"] {
        let p = project_dir.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn extract_attr(html: &str, attr: &str) -> Option<String> {
    let pattern = format!(r#"{attr}\s*=\s*["']([^"']+)["']"#);
    let re = Regex::new(&pattern).ok()?;
    re.captures(html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_composition_uses_a_local_pinned_script_with_matching_integrity() {
        use base64::Engine;
        use sha2::{Digest, Sha384};

        let root = std::env::temp_dir().join(format!("fb_hyperframes_{}", uuid::Uuid::new_v4()));
        let result = (|| -> AppResult<_> {
            HyperFramesAdapter.init_project(&root, "vertical-short-hyperframes")?;
            let html = fs::read_to_string(root.join("index.html"))?;
            let local_path = "assets/gsap-3.14.2.min.js";
            let script = fs::read(root.join(local_path))?;
            let digest = base64::engine::general_purpose::STANDARD.encode(Sha384::digest(&script));
            Ok((html, local_path, digest, script))
        })();
        let _ = fs::remove_dir_all(root);
        let (html, path, digest, script) =
            result.expect("starter must include the pinned GSAP distribution");
        assert!(String::from_utf8_lossy(&script[..script.len().min(200)]).contains("GSAP 3.14.2"));
        assert!(html.contains(&format!(r#"src="{path}" integrity="sha384-{digest}""#)));
        assert!(html.contains("window.__timelines.main"));
    }

    #[test]
    fn managed_gsap_is_rejected_if_modified_and_never_overwritten() {
        let root = std::env::temp_dir().join(format!("fb_hyperframes_{}", uuid::Uuid::new_v4()));
        HyperFramesAdapter
            .init_project(&root, "vertical-short-hyperframes")
            .unwrap();
        let path = root.join(GSAP_PATH);
        fs::write(&path, "unexpected bytes").unwrap();
        let prepare_error = prepare_gsap(&root).unwrap_err();
        let render_error = HyperFramesAdapter
            .build_render_command(&root, "draft", &root.join("out.mp4"))
            .unwrap_err();
        let retained = fs::read_to_string(path).unwrap();
        let _ = fs::remove_dir_all(root);
        assert!(prepare_error.to_string().contains("integrity check failed"));
        assert!(render_error.to_string().contains("integrity check failed"));
        assert_eq!(retained, "unexpected bytes");
    }

    #[test]
    fn remote_gsap_script_is_replaced_by_the_verified_local_pinned_script() {
        let root = std::env::temp_dir().join(format!("fb_hyperframes_{}", uuid::Uuid::new_v4()));
        HyperFramesAdapter
            .init_project(&root, "vertical-short-hyperframes")
            .unwrap();
        let entry = root.join("index.html");
        fs::remove_file(root.join(GSAP_PATH)).unwrap();
        let remote = r#"<script src="https://cdnjs.cloudflare.com/ajax/libs/gsap/3.12.2/gsap.min.js" integrity="sha512-17EgK73VAdVzp4vuOFGzrdObYrI7KcV8jGwm+3dG+2Ob6q1lR9yRl3Kc26t34aCCVByM+Uv0kVRQRGGaMcuS3jVA" crossorigin="anonymous"></script>"#;
        let plugin =
            r#"<script src="https://cdnjs.cloudflare.com/ajax/libs/gsap/3.12.2/ScrollTrigger.min.js"></script>"#;
        fs::write(
            &entry,
            format!(
                "<!doctype html><html><body>\n{remote}\n{plugin}\n<script>window.__timelines = {{}};</script>\n</body></html>"
            ),
        )
        .unwrap();
        let changed = ensure_project_gsap(&root, &entry).unwrap();
        let rewritten = fs::read_to_string(&entry).unwrap();
        let installed = fs::read(root.join(GSAP_PATH)).unwrap();
        let second = ensure_project_gsap(&root, &entry).unwrap();
        let _ = fs::remove_dir_all(root);
        assert!(changed, "remote GSAP tag must be normalized");
        assert_eq!(installed, GSAP, "missing local asset must be installed");
        assert!(rewritten.contains(&gsap_script()));
        assert!(!rewritten.contains("cdnjs.cloudflare.com/ajax/libs/gsap/3.12.2/gsap.min.js"));
        assert!(!rewritten.contains("17EgK73VAdVzp4vuOFGzrdObYrI7KcV8jGwm"));
        assert!(rewritten.contains("ScrollTrigger.min.js"));
        assert!(!second, "normalization must be idempotent");
    }

    #[test]
    fn bundled_agent_cli_wrapper_is_discovered_outside_gui_launcher() {
        use std::os::unix::fs::PermissionsExt;

        let root = std::env::temp_dir().join(format!("fb_hyperframes_home_{}", uuid::Uuid::new_v4()));
        let wrapper = root.join(".config/HyperFrames/agent-cli/bin/hyperframes");
        fs::create_dir_all(wrapper.parent().unwrap()).unwrap();
        fs::write(&wrapper, "#!/bin/sh\necho hyperframes-cli").unwrap();
        let mut perms = fs::metadata(&wrapper).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&wrapper, perms).unwrap();

        let candidates = HyperFramesAdapter::known_cli_candidates_in_home(&root);
        let found = candidates
            .iter()
            .find_map(|candidate| resolve_executable(&candidate.to_string_lossy()))
            .expect("bundled agent CLI wrapper should resolve");
        let accepted = HyperFramesAdapter::is_headless_cli(&found);
        let _ = fs::remove_dir_all(&root);
        assert!(candidates.contains(&wrapper));
        assert!(accepted, "bundled headless CLI wrapper must not be rejected like the GUI binary");
        assert_eq!(found, wrapper);
    }

    #[test]
    fn local_gsap_script_with_a_stale_integrity_is_corrected() {
        let root = std::env::temp_dir().join(format!("fb_hyperframes_{}", uuid::Uuid::new_v4()));
        HyperFramesAdapter
            .init_project(&root, "vertical-short-hyperframes")
            .unwrap();
        let entry = root.join("index.html");
        fs::write(
            &entry,
            r#"<!doctype html><html><body>
<script src="./assets/gsap-3.14.2.min.js" integrity="sha384-stale"></script>
<script>window.__timelines = {};</script>
</body></html>"#,
        )
        .unwrap();
        let changed = ensure_project_gsap(&root, &entry).unwrap();
        let rewritten = fs::read_to_string(&entry).unwrap();
        let _ = fs::remove_dir_all(root);
        assert!(changed);
        assert!(rewritten.contains(&gsap_script()));
        assert!(!rewritten.contains("sha384-stale"));
    }

    #[cfg(unix)]
    #[test]
    fn private_cache_checks_reject_group_writable_and_symlinks_without_mutating_foreign_dirs() {
        use std::os::unix::fs::PermissionsExt;

        let base = std::env::temp_dir().join(format!("fb_hf_cache_test_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&base).unwrap();
        fs::set_permissions(&base, fs::Permissions::from_mode(0o700)).unwrap();

        let good = base.join("good");
        fs::create_dir_all(&good).unwrap();
        fs::set_permissions(&good, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(check_private_cache_unix(&good, &good).is_ok());

        let bad = base.join("bad_group_write");
        fs::create_dir_all(&bad).unwrap();
        fs::set_permissions(&bad, fs::Permissions::from_mode(0o775)).unwrap();
        assert!(check_private_cache_unix(&bad, &bad).is_err());
        // Resolving from bad falls back to a valid private dir without mutating `bad`.
        let report = resolve_private_cache_dir(Some(&bad));
        assert!(report.valid);
        assert_eq!(fs::metadata(&bad).unwrap().permissions().mode() & 0o777, 0o775);

        // Symlink pointing into a group-writable directory must be rejected.
        let link = base.join("link_to_bad");
        std::os::unix::fs::symlink(&bad, &link).unwrap();
        assert!(check_private_cache_unix(&link, &link).is_err());

        // Repair tightens only the FrameBridge-owned target dir to 0700.
        let repaired = repair_private_cache_dir(Some(&bad)).unwrap();
        assert!(repaired.valid);
        assert!(repaired.repaired);
        assert_eq!(fs::metadata(&bad).unwrap().permissions().mode() & 0o777, 0o700);

        let _ = fs::remove_dir_all(&base);
    }
}
