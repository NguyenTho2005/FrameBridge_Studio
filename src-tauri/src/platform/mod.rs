//! Cross-platform abstraction layer for FrameBridge Studio.
//!
//! All OS-specific paths, filesystem confinement, process trees, desktop
//! integration, hardware probes, clipboard access, and secret protection live
//! here so feature modules stay platform-agnostic.
use crate::error::{AppError, AppResult};
use std::collections::HashSet;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

#[cfg(target_os = "linux")]
pub(crate) fn x11_display_lacks_dri3(display: gtk::gdk::Display) -> bool {
    use gtk::glib::object::Cast;
    let Ok(display) = display.downcast::<gdkx11::X11Display>() else {
        return false;
    };
    let (mut opcode, mut event, mut error) = (0, 0, 0);
    // The GTK setup thread owns this display and keeps it alive during Xlib's query.
    unsafe {
        x11::xlib::XQueryExtension(
            display.xdisplay(),
            c"DRI3".as_ptr(),
            &mut opcode,
            &mut event,
            &mut error,
        ) == 0
    }
}
#[cfg(unix)]
use std::time::{Duration, Instant};

#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
#[cfg(unix)]
use std::os::unix::process::CommandExt;

#[cfg(windows)]
use std::os::windows::fs::MetadataExt as WinMetadataExt;
#[cfg(windows)]
use std::os::windows::process::CommandExt as WinCommandExt;

/// Return `(data_base, config_base, cache_base)` preserving exact v1.5.5 XDG
/// locations on Linux and native user-scoped directories on Windows and macOS.
pub fn app_base_dirs() -> (PathBuf, PathBuf, PathBuf) {
    let fallback_home = dirs::home_dir().unwrap_or_else(std::env::temp_dir);

    #[cfg(target_os = "linux")]
    {
        let data_base = dirs::data_local_dir().unwrap_or_else(|| fallback_home.join(".local/share"));
        let config_base = dirs::config_dir().unwrap_or_else(|| fallback_home.join(".config"));
        let cache_base = dirs::cache_dir().unwrap_or_else(|| fallback_home.join(".cache"));
        (data_base, config_base, cache_base)
    }

    #[cfg(target_os = "windows")]
    {
        let data_base =
            dirs::data_local_dir().unwrap_or_else(|| fallback_home.join("AppData").join("Local"));
        let config_base =
            dirs::config_dir().unwrap_or_else(|| fallback_home.join("AppData").join("Roaming"));
        let cache_base = data_base.clone();
        (data_base, config_base, cache_base)
    }

    #[cfg(target_os = "macos")]
    {
        let data_base = dirs::data_local_dir()
            .unwrap_or_else(|| fallback_home.join("Library/Application Support"));
        let config_base = dirs::preference_dir()
            .or_else(dirs::config_dir)
            .unwrap_or_else(|| fallback_home.join("Library/Preferences"));
        let cache_base =
            dirs::cache_dir().unwrap_or_else(|| fallback_home.join("Library/Caches"));
        (data_base, config_base, cache_base)
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        let data_base = dirs::data_local_dir().unwrap_or_else(|| fallback_home.join(".local/share"));
        let config_base = dirs::config_dir().unwrap_or_else(|| fallback_home.join(".config"));
        let cache_base = dirs::cache_dir().unwrap_or_else(|| fallback_home.join(".cache"));
        (data_base, config_base, cache_base)
    }
}

/// Create a directory with owner-only permissions on Unix (`0o700`).
pub fn create_dir_private(path: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    builder.recursive(false);
    #[cfg(unix)]
    builder.mode(0o700);
    builder.create(path)
}

/// Create a new file exclusively (`create_new`) with owner-only permissions (`0o600`) on Unix.
pub fn open_private_new(path: &Path) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    opts.mode(0o600);
    opts.open(path)
}

/// Restrict an existing file's permissions to owner read/write (`0o600`) on Unix.
pub fn set_file_private(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

/// Open a regular file for reading while refusing symlinks and reparse points.
pub fn open_file_nofollow(path: &Path, nonblock: bool) -> io::Result<File> {
    #[cfg(unix)]
    {
        let mut flags = libc::O_NOFOLLOW;
        if nonblock {
            flags |= libc::O_NONBLOCK;
        }
        OpenOptions::new()
            .read(true)
            .custom_flags(flags)
            .open(path)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        let _ = nonblock;
        let meta = fs::symlink_metadata(path)?;
        if meta.file_type().is_symlink() || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Refusing to open symlink or reparse point",
            ));
        }
        let file = OpenOptions::new().read(true).open(path)?;
        let opened_meta = file.metadata()?;
        if !opened_meta.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Refusing to open non-regular file",
            ));
        }
        let h_file = same_file::Handle::from_file(file.try_clone()?)?;
        let h_path = same_file::Handle::from_path(path)?;
        if h_file != h_path {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "File changed during open",
            ));
        }
        Ok(file)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = nonblock;
        let meta = fs::symlink_metadata(path)?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Refusing to open symlink or non-regular file",
            ));
        }
        OpenOptions::new().read(true).open(path)
    }
}

/// Rejects symlinks / Windows reparse points on a path's metadata.
pub fn is_link_or_reparse(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }
    false
}

/// Capability-confined directory handle backed by `cap-std` and `same-file`.
/// Prevents path-escape, symlink redirection, and `/proc/self/fd` dependencies
/// on Linux, Windows, and macOS.
pub struct ConfinedDir {
    dir: cap_std::fs::Dir,
    identity: same_file::Handle,
}

impl ConfinedDir {
    pub fn open(path: &Path) -> AppResult<Self> {
        let meta = fs::symlink_metadata(path)?;
        if is_link_or_reparse(&meta) || !meta.is_dir() {
            return Err(AppError::PermissionDenied(format!(
                "Directory '{}' must be a real non-symlink directory",
                path.display()
            )));
        }
        let dir = cap_std::fs::Dir::open_ambient_dir(path, cap_std::ambient_authority())?;
        let identity = same_file::Handle::from_path(path)?;
        Ok(Self { dir, identity })
    }

    pub fn open_child_dir(&self, name: &str) -> AppResult<Self> {
        validate_single_filename(name)?;
        let meta = self.dir.symlink_metadata(name)?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(AppError::PermissionDenied(format!(
                "Subdirectory '{name}' must be a real non-symlink directory"
            )));
        }
        let dir = self.dir.open_dir(name)?;
        // Identity verified via parent handle check; store dummy or open handle.
        let std_file = dir.try_clone()?.into_std_file();
        let identity = same_file::Handle::from_file(std_file)?;
        Ok(Self { dir, identity })
    }

    pub fn ensure_child_dir(&self, name: &str) -> AppResult<Self> {
        validate_single_filename(name)?;
        match self.dir.create_dir(name) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        self.open_child_dir(name)
    }

    pub fn verify_unchanged(&self, path: &Path, message: &str) -> AppResult<()> {
        let meta = fs::symlink_metadata(path)?;
        if is_link_or_reparse(&meta) || !meta.is_dir() {
            return Err(AppError::Conflict(message.into()));
        }
        let current = same_file::Handle::from_path(path)?;
        if current != self.identity {
            return Err(AppError::Conflict(message.into()));
        }
        Ok(())
    }

    pub fn create_private_file(&self, file_name: &str) -> io::Result<File> {
        validate_single_filename(file_name)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.to_string()))?;
        let mut opts = cap_std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        let file = self.dir.open_with(file_name, &opts)?.into_std();
        #[cfg(unix)]
        {
            if let Err(err) = file.set_permissions(fs::Permissions::from_mode(0o600)) {
                let _ = self.dir.remove_file(file_name);
                return Err(err);
            }
        }
        Ok(file)
    }

    pub fn remove_file(&self, file_name: &str) -> io::Result<()> {
        validate_single_filename(file_name)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.to_string()))?;
        self.dir.remove_file(file_name)
    }
}

fn validate_single_filename(name: &str) -> AppResult<()> {
    if name.is_empty() || name.contains('\0') {
        return Err(AppError::InvalidPath("Empty or invalid filename".into()));
    }
    let mut comps = Path::new(name).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(()),
        _ => Err(AppError::InvalidPath(format!(
            "Expected single filename component, got '{name}'"
        ))),
    }
}

/// Symlink a directory on Unix; create an NTFS junction (no admin needed) on Windows.
pub fn link_or_copy_dir(src: &Path, dst: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(src, dst)
    }
    #[cfg(windows)]
    {
        if std::os::windows::fs::symlink_dir(src, dst).is_ok() {
            return Ok(());
        }
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "mklink", "/J"]).arg(dst).arg(src);
        configure_bg_std_command(&mut cmd);
        let status = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::new(
                io::ErrorKind::Other,
                format!("Failed to link directory '{}' -> '{}'", dst.display(), src.display()),
            ))
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Directory linking unsupported on this OS",
        ))
    }
}

/// Available disk bytes on the filesystem containing `path` (walks up if `path` does not exist yet).
pub fn available_disk_bytes(path: &Path) -> u64 {
    let mut probe = path;
    while !probe.exists() {
        let Some(parent) = probe.parent() else { break };
        probe = parent;
    }
    fs2::available_space(probe).unwrap_or(0)
}

/// Real allocated size on disk for a regular file.
pub fn allocated_file_bytes(meta: &fs::Metadata) -> u64 {
    #[cfg(unix)]
    {
        meta.blocks().saturating_mul(512)
    }
    #[cfg(not(unix))]
    {
        meta.len()
    }
}

/// Cross-platform identity key for deduplicating hardlinked files.
#[derive(Debug, PartialEq, Eq, Hash)]
pub enum FileIdentity {
    #[cfg(unix)]
    Unix(u64, u64),
    #[cfg(not(unix))]
    Handle(same_file::Handle),
    #[cfg(not(unix))]
    Fallback(PathBuf, u64),
}

pub fn file_identity_key(path: &Path, meta: &fs::Metadata) -> FileIdentity {
    #[cfg(unix)]
    {
        let _ = path;
        FileIdentity::Unix(meta.dev(), meta.ino())
    }
    #[cfg(not(unix))]
    {
        match same_file::Handle::from_path(path) {
            Ok(h) => FileIdentity::Handle(h),
            Err(_) => FileIdentity::Fallback(path.to_path_buf(), meta.len()),
        }
    }
}

/// Returns true when both paths reside on the same filesystem/volume.
pub fn same_device(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        match (fs::metadata(a), fs::metadata(b)) {
            (Ok(ma), Ok(mb)) => ma.dev() == mb.dev(),
            _ => true,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (a, b);
        true
    }
}

/// Protect secret bytes using user-scoped Windows DPAPI.
#[cfg(windows)]
pub fn dpapi_protect(plaintext: &[u8]) -> AppResult<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: plaintext.len() as u32,
        pbData: plaintext.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptProtectData(
            &in_blob,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pbData.is_null() {
        return Err(AppError::Internal("Windows DPAPI CryptProtectData failed".into()));
    }
    let slice = unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) };
    let protected = slice.to_vec();
    unsafe {
        LocalFree(out_blob.pbData as _);
    }
    Ok(protected)
}

/// Unprotect secret bytes previously encrypted with Windows DPAPI.
#[cfg(windows)]
pub fn dpapi_unprotect(ciphertext: &[u8]) -> AppResult<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: ciphertext.len() as u32,
        pbData: ciphertext.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptUnprotectData(
            &in_blob,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pbData.is_null() {
        return Err(AppError::Internal(
            "Windows DPAPI CryptUnprotectData failed".into(),
        ));
    }
    let slice = unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) };
    let plaintext = slice.to_vec();
    unsafe {
        LocalFree(out_blob.pbData as _);
    }
    Ok(plaintext)
}

/// Build the ordered list of extra directories to append to PATH for GUI launches.
pub fn enriched_path_candidates(home: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |p: PathBuf| {
        if p.is_dir() && seen.insert(p.clone()) {
            out.push(p);
        }
    };

    #[cfg(unix)]
    {
        if let Some(home) = home {
            let mut rels: Vec<&str> = vec![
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
            ];
            #[cfg(target_os = "macos")]
            rels.push("Library/Application Support/HyperFrames/agent-cli/bin");

            for rel in rels {
                push(home.join(rel));
            }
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
                    push(v);
                }
            }
        }
    }

    #[cfg(windows)]
    {
        if let Some(home) = home {
            for rel in [
                r".local\bin",
                r".cargo\bin",
                r".bun\bin",
                r".volta\bin",
                r".opencode\bin",
                r".xkcode\bin",
                r".raea\bin",
                r".gemini\antigravity-cli\bin",
                r"scoop\shims",
            ] {
                push(home.join(rel));
            }
        }
        if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
            push(appdata.join("npm"));
            push(appdata.join(r"HyperFrames\agent-cli\bin"));
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            push(local.join("pnpm"));
            push(local.join(r"Programs\nodejs"));
            push(local.join(r"Microsoft\WindowsApps"));
        }
        if let Some(pf) = std::env::var_os("ProgramFiles").map(PathBuf::from) {
            push(pf.join("nodejs"));
            push(pf.join(r"FFmpeg\bin"));
        } else {
            push(PathBuf::from(r"C:\Program Files\nodejs"));
        }
    }

    out
}

pub fn system_path_candidates() -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        vec![
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/opt/homebrew/sbin"),
            PathBuf::from("/usr/local/bin"),
            PathBuf::from("/usr/bin"),
            PathBuf::from("/bin"),
        ]
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        vec![
            PathBuf::from("/usr/local/bin"),
            PathBuf::from("/usr/bin"),
            PathBuf::from("/bin"),
        ]
    }
    #[cfg(windows)]
    {
        Vec::new()
    }
}

/// Probe login shell PATH on Unix with a bounded timeout. Returns `None` on Windows.
pub fn probe_login_shell_path() -> Option<String> {
    #[cfg(unix)]
    {
        let shell = std::env::var("SHELL")
            .ok()
            .filter(|s| !s.trim().is_empty() && Path::new(s).exists())
            .unwrap_or_else(|| default_shell());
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
    #[cfg(not(unix))]
    {
        None
    }
}

/// Resolve an executable name or explicit path using the enriched PATH and OS executable extensions.
pub fn resolve_executable_in_path(cmd_or_path: &str, enriched_path: &str) -> Option<PathBuf> {
    let trimmed = cmd_or_path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let p = Path::new(trimmed);
    if p.components().count() > 1 {
        return find_executable_at(p);
    }
    for dir in std::env::split_paths(enriched_path) {
        let candidate = dir.join(trimmed);
        if let Some(found) = find_executable_at(&candidate) {
            return Some(found);
        }
    }
    None
}

fn find_executable_at(candidate: &Path) -> Option<PathBuf> {
    if is_executable_file(candidate) {
        return Some(candidate.to_path_buf());
    }
    #[cfg(windows)]
    {
        if candidate.extension().is_none() {
            let pathext = std::env::var("PATHEXT")
                .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD;.PS1".into());
            for ext in pathext.split(';').map(str::trim).filter(|s| !s.is_empty()) {
                let with_ext = PathBuf::from(format!("{}{}", candidate.to_string_lossy(), ext));
                if is_executable_file(&with_ext) {
                    return Some(with_ext);
                }
                let lower = PathBuf::from(format!(
                    "{}{}",
                    candidate.to_string_lossy(),
                    ext.to_ascii_lowercase()
                ));
                if is_executable_file(&lower) {
                    return Some(lower);
                }
            }
        }
    }
    None
}

pub fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(windows)]
    {
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return false;
        };
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "exe" | "com" | "bat" | "cmd" | "ps1"
        )
    }
    #[cfg(not(any(unix, windows)))]
    {
        true
    }
}

pub fn resolve_python() -> Option<PathBuf> {
    for name in ["python3", "python"] {
        if let Some(p) = crate::paths::resolve_executable(name) {
            return Some(p);
        }
    }
    #[cfg(windows)]
    if let Some(p) = crate::paths::resolve_executable("py") {
        return Some(p);
    }
    None
}

pub fn venv_python_path(runtime_dir: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        runtime_dir.join("Scripts").join("python.exe")
    }
    #[cfg(not(windows))]
    {
        runtime_dir.join("bin").join("python")
    }
}

pub fn npm_null_config() -> &'static str {
    if cfg!(windows) {
        "NUL"
    } else {
        "/dev/null"
    }
}

pub fn default_shell() -> String {
    #[cfg(windows)]
    {
        for name in ["pwsh", "powershell"] {
            if let Some(p) = crate::paths::resolve_executable(name) {
                return p.to_string_lossy().into_owned();
            }
        }
        std::env::var("COMSPEC")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "cmd.exe".to_string())
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var("SHELL")
            .ok()
            .filter(|s| !s.trim().is_empty() && Path::new(s).exists())
            .or_else(|| {
                ["/bin/zsh", "/bin/bash", "/bin/sh"]
                    .into_iter()
                    .find(|p| Path::new(p).exists())
                    .map(String::from)
            })
            .unwrap_or_else(|| "/bin/sh".to_string())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var("SHELL")
            .ok()
            .filter(|s| !s.trim().is_empty() && Path::new(s).exists())
            .or_else(|| {
                ["/bin/bash", "/bin/sh"]
                    .into_iter()
                    .find(|p| Path::new(p).exists())
                    .map(String::from)
            })
            .unwrap_or_else(|| "/bin/sh".to_string())
    }
    #[cfg(not(any(unix, windows)))]
    {
        "/bin/sh".to_string()
    }
}

/// Prevent console window popups for background subprocesses on Windows.
pub fn configure_bg_std_command(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

/// Prevent console window popups for background tokio subprocesses on Windows.
pub fn configure_bg_tokio_command(cmd: &mut tokio::process::Command) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

/// Place a spawned `std::process::Command` into its own process group.
pub fn configure_process_group_std(cmd: &mut Command) {
    #[cfg(unix)]
    {
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW};
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = cmd;
    }
}

/// Place a spawned `tokio::process::Command` into its own process group.
pub fn configure_process_group_tokio(cmd: &mut tokio::process::Command) {
    #[cfg(unix)]
    {
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW};
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = cmd;
    }
}

/// Gracefully terminate a process group / tree, escalating to forced kill.
pub fn kill_process_tree(pid: u32) {
    #[cfg(unix)]
    unsafe {
        let pgid = pid as libc::pid_t;
        libc::killpg(pgid, libc::SIGTERM);
        std::thread::sleep(Duration::from_millis(120));
        libc::killpg(pgid, libc::SIGKILL);
    }
    #[cfg(windows)]
    {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/F", "/T", "/PID", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        configure_bg_std_command(&mut cmd);
        let _ = cmd.status();
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
    }
}

/// Immediately force-kill a process group / tree (safe for `Drop` guards).
pub fn kill_process_group_now(pid: u32) {
    #[cfg(unix)]
    unsafe {
        libc::killpg(pid as libc::pid_t, libc::SIGKILL);
    }
    #[cfg(windows)]
    {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/F", "/T", "/PID", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        configure_bg_std_command(&mut cmd);
        let _ = cmd.status();
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
    }
}

/// RAII guard that force-kills a process group/tree when dropped.
pub struct ProcessGroupGuard(pub u32);

impl Drop for ProcessGroupGuard {
    fn drop(&mut self) {
        kill_process_group_now(self.0);
    }
}

/// Open a file or URL with the OS default application.
pub fn open_in_default_app(path: &Path) -> AppResult<()> {
    #[cfg(target_os = "linux")]
    {
        let opener = crate::paths::resolve_executable("xdg-open")
            .ok_or_else(|| AppError::Unavailable("xdg-open not available".into()))?;
        Command::new(opener)
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(())
    }
    #[cfg(windows)]
    {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "start", ""]).arg(path);
        configure_bg_std_command(&mut cmd);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = path;
        Err(AppError::Unavailable("Unsupported OS opener".into()))
    }
}

/// Reveal a file or directory in the OS file manager.
pub fn reveal_in_file_manager(path: &Path) -> AppResult<()> {
    #[cfg(target_os = "linux")]
    {
        let target_dir = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        open_in_default_app(target_dir)
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = Command::new("open");
        if path.is_file() {
            cmd.arg("-R").arg(path);
        } else {
            cmd.arg(path);
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(())
    }
    #[cfg(windows)]
    {
        let mut cmd = Command::new("explorer.exe");
        if path.is_file() {
            cmd.arg(format!("/select,{}", path.display()));
        } else {
            cmd.arg(path);
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = path;
        Err(AppError::Unavailable("Unsupported file manager".into()))
    }
}

/// Open a native file or folder picker dialog.
pub fn pick_local_paths(directory_only: bool) -> AppResult<Vec<String>> {
    #[cfg(target_os = "linux")]
    {
        if let Some(zenity) = crate::paths::resolve_executable("zenity") {
            let mut cmd = Command::new(zenity);
            cmd.arg("--file-selection");
            if directory_only {
                cmd.arg("--directory");
            } else {
                cmd.arg("--multiple").arg("--separator=\n");
            }
            let out = cmd.output()?;
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                return Ok(text
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect());
            }
            return Ok(vec![]);
        }
        if let Some(kdialog) = crate::paths::resolve_executable("kdialog") {
            let flag = if directory_only {
                "--getexistingdirectory"
            } else {
                "--getopenfilename"
            };
            let out = Command::new(kdialog).arg(flag).output()?;
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                return Ok(text
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect());
            }
            return Ok(vec![]);
        }
        Err(AppError::Unavailable(
            "No system file dialog (zenity/kdialog) installed; enter path directly.".into(),
        ))
    }

    #[cfg(target_os = "macos")]
    {
        let script = if directory_only {
            "POSIX path of (choose folder with prompt \"Select folder\")"
        } else {
            "set fs to choose file with multiple selections allowed\nset out to \"\"\nrepeat with f in fs\nset out to out & POSIX path of f & linefeed\nend repeat\nout"
        };
        let out = Command::new("osascript").args(["-e", script]).output()?;
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            return Ok(text
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect());
        }
        Ok(vec![])
    }

    #[cfg(windows)]
    {
        let ps = crate::paths::resolve_executable("pwsh")
            .or_else(|| crate::paths::resolve_executable("powershell"))
            .ok_or_else(|| AppError::Unavailable("PowerShell not available".into()))?;
        let script = if directory_only {
            "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.FolderBrowserDialog; if ($d.ShowDialog() -eq 'OK') { [Console]::Out.Write($d.SelectedPath) }"
        } else {
            "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.OpenFileDialog; $d.Multiselect = $true; if ($d.ShowDialog() -eq 'OK') { [Console]::Out.Write(($d.FileNames -join \"`n\")) }"
        };
        let mut cmd = Command::new(ps);
        cmd.args(["-NoProfile", "-NonInteractive", "-STA", "-Command", script]);
        configure_bg_std_command(&mut cmd);
        let out = cmd.output()?;
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            return Ok(text
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect());
        }
        Ok(vec![])
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = directory_only;
        Err(AppError::Unavailable(
            "Native file dialog unavailable on this OS.".into(),
        ))
    }
}

/// Show a native startup/conflict warning dialog.
pub fn show_warning_dialog(message: &str) {
    eprintln!("{message}");
    #[cfg(target_os = "linux")]
    if gtk::init().is_ok() {
        use gtk::prelude::*;
        let dialog = gtk::MessageDialog::new(
            None::<&gtk::Window>,
            gtk::DialogFlags::MODAL,
            gtk::MessageType::Warning,
            gtk::ButtonsType::Close,
            message,
        );
        dialog.run();
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING, MB_OK};
        let title: Vec<u16> = "FrameBridge Studio\0".encode_utf16().collect();
        let body: Vec<u16> = format!("{message}\0").encode_utf16().collect();
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                body.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONWARNING,
            );
        }
    }
    #[cfg(target_os = "macos")]
    {
        let escaped = message.replace('\\', "\\\\").replace('"', "\\\"");
        let _ = Command::new("osascript")
            .args([
                "-e",
                &format!("display alert \"FrameBridge Studio\" message \"{escaped}\" as warning"),
            ])
            .status();
    }
}

pub enum PlatformClipboardData {
    Empty,
    Paths(Vec<String>),
    Image(&'static str, Vec<u8>),
    Text(String),
}

/// Read clipboard contents on Windows and macOS without external crates.
#[cfg(not(target_os = "linux"))]
pub fn read_clipboard_non_linux(
    include_text: bool,
    text_limit: usize,
) -> AppResult<PlatformClipboardData> {
    #[cfg(windows)]
    {
        use base64::Engine as _;
        let Some(ps) = crate::paths::resolve_executable("pwsh")
            .or_else(|| crate::paths::resolve_executable("powershell"))
        else {
            return Ok(PlatformClipboardData::Empty);
        };
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; \
             if ([System.Windows.Forms.Clipboard]::ContainsFileDropList()) {{ \
               $files = [System.Windows.Forms.Clipboard]::GetFileDropList() | ForEach-Object {{ $_ }}; \
               @{{ kind = 'paths'; paths = @($files) }} | ConvertTo-Json -Compress \
             }} elseif ([System.Windows.Forms.Clipboard]::ContainsImage()) {{ \
               $img = [System.Windows.Forms.Clipboard]::GetImage(); \
               $ms = New-Object System.IO.MemoryStream; \
               $img.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png); \
               $b64 = [Convert]::ToBase64String($ms.ToArray()); \
               @{{ kind = 'image'; data = $b64 }} | ConvertTo-Json -Compress \
             }} elseif ({} -and [System.Windows.Forms.Clipboard]::ContainsText()) {{ \
               $t = [System.Windows.Forms.Clipboard]::GetText(); \
               @{{ kind = 'text'; text = $t }} | ConvertTo-Json -Compress \
             }} else {{ \
               @{{ kind = 'empty' }} | ConvertTo-Json -Compress \
             }}",
            if include_text { "$true" } else { "$false" }
        );
        let mut cmd = Command::new(ps);
        cmd.args(["-NoProfile", "-NonInteractive", "-STA", "-Command", &script]);
        configure_bg_std_command(&mut cmd);
        let Ok(out) = cmd.output() else {
            return Ok(PlatformClipboardData::Empty);
        };
        if !out.status.success() {
            return Ok(PlatformClipboardData::Empty);
        }
        let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
            return Ok(PlatformClipboardData::Empty);
        };
        return match val["kind"].as_str() {
            Some("paths") => Ok(PlatformClipboardData::Paths(
                val["paths"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default(),
            )),
            Some("image") => {
                let b64 = val["data"].as_str().unwrap_or("");
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(b64)
                    .unwrap_or_default();
                if bytes.is_empty() || bytes.len() > 20 * 1024 * 1024 {
                    Ok(PlatformClipboardData::Empty)
                } else {
                    Ok(PlatformClipboardData::Image("png", bytes))
                }
            }
            Some("text") if include_text => {
                let text = val["text"].as_str().unwrap_or("").to_string();
                if text.len() > text_limit {
                    Err(AppError::Validation(format!(
                        "Clipboard text exceeds the {} MiB limit",
                        text_limit / (1024 * 1024)
                    )))
                } else {
                    Ok(PlatformClipboardData::Text(text))
                }
            }
            _ => Ok(PlatformClipboardData::Empty),
        };
    }

    #[cfg(target_os = "macos")]
    {
        if include_text {
            if let Ok(out) = Command::new("pbpaste").output() {
                if out.status.success() && !out.stdout.is_empty() {
                    if out.stdout.len() > text_limit {
                        return Err(AppError::Validation(format!(
                            "Clipboard text exceeds the {} MiB limit",
                            text_limit / (1024 * 1024)
                        )));
                    }
                    let text = String::from_utf8_lossy(&out.stdout).into_owned();
                    return Ok(PlatformClipboardData::Text(text));
                }
            }
        }
        Ok(PlatformClipboardData::Empty)
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (include_text, text_limit);
        Ok(PlatformClipboardData::Empty)
    }
}

/// CPU brand name and logical core count.
pub fn read_cpu_info() -> (String, usize) {
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    #[cfg(target_os = "linux")]
    let model = fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|raw| {
            raw.lines()
                .find(|l| l.starts_with("model name"))
                .and_then(|l| l.split_once(':'))
                .map(|(_, v)| v.trim().to_string())
        })
        .unwrap_or_else(|| "Unknown CPU".into());
    #[cfg(target_os = "macos")]
    let model = Command::new("sysctl")
        .args(["-n", "machdep.cpu.brand_string"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if cfg!(target_arch = "aarch64") {
                "Apple Silicon".into()
            } else {
                "macOS CPU".into()
            }
        });
    #[cfg(windows)]
    let model = std::env::var("PROCESSOR_IDENTIFIER")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Windows CPU".into());
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    let model = "Unknown CPU".into();

    (model, cores)
}

/// Return `(total_ram_bytes, available_ram_bytes)`.
pub fn read_mem_info() -> (u64, u64) {
    #[cfg(target_os = "linux")]
    {
        let Ok(raw) = fs::read_to_string("/proc/meminfo") else {
            return (0, 0);
        };
        let mut total_kb = 0u64;
        let mut avail_kb = 0u64;
        for line in raw.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                total_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                avail_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
            }
        }
        (total_kb * 1024, avail_kb * 1024)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut mem: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        mem.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if unsafe { GlobalMemoryStatusEx(&mut mem) } != 0 {
            (mem.ullTotalPhys, mem.ullAvailPhys)
        } else {
            (0, 0)
        }
    }
    #[cfg(target_os = "macos")]
    {
        let total = Command::new("sysctl")
            .args(["-n", "hw.memsize"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<u64>().ok())
            .unwrap_or(0);
        let avail = Command::new("vm_stat")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| {
                let text = String::from_utf8_lossy(&o.stdout);
                let page_size = text
                    .lines()
                    .next()
                    .and_then(|l| l.split("page size of ").nth(1))
                    .and_then(|s| s.split_whitespace().next())
                    .and_then(|n| n.parse::<u64>().ok())
                    .unwrap_or(4096);
                let mut pages = 0u64;
                for line in text.lines() {
                    if line.starts_with("Pages free:") || line.starts_with("Pages inactive:") {
                        if let Some(n) = line
                            .split(':')
                            .nth(1)
                            .and_then(|s| s.trim().trim_end_matches('.').parse::<u64>().ok())
                        {
                            pages = pages.saturating_add(n);
                        }
                    }
                }
                pages.saturating_mul(page_size)
            })
            .unwrap_or(0);
        (total, avail)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        (0, 0)
    }
}

/// Return `(rss_kb, pss_kb, threads)` for `pid`.
pub fn read_proc_mem_kb(pid: u32) -> (u64, u64, u64) {
    #[cfg(target_os = "linux")]
    {
        let (pss_kb, mut rss_kb) = read_linux_smaps_pss_rss(pid);
        let mut threads = 0u64;
        if let Ok(status) = fs::read_to_string(format!("/proc/{pid}/status")) {
            for line in status.lines() {
                if rss_kb == 0 {
                    if let Some(rest) = line.strip_prefix("VmRSS:") {
                        rss_kb = rest
                            .split_whitespace()
                            .next()
                            .and_then(|n| n.parse::<u64>().ok())
                            .unwrap_or(0);
                    }
                }
                if let Some(rest) = line.strip_prefix("Threads:") {
                    threads = rest.trim().parse::<u64>().unwrap_or(0);
                }
            }
        }
        (rss_kb, if pss_kb > 0 { pss_kb } else { rss_kb }, threads)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::ProcessStatus::{
            GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
        };
        use windows_sys::Win32::System::Threading::{
            GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        let mut pmc: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let is_self = pid == std::process::id();
        let handle = if is_self {
            unsafe { GetCurrentProcess() }
        } else {
            unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) }
        };
        if handle.is_null() {
            return (0, 0, 1);
        }
        let ok = unsafe { GetProcessMemoryInfo(handle, &mut pmc, pmc.cb) };
        if !is_self {
            unsafe {
                CloseHandle(handle);
            }
        }
        if ok != 0 {
            let rss_kb = (pmc.WorkingSetSize as u64) / 1024;
            (rss_kb, rss_kb, 1)
        } else {
            (0, 0, 1)
        }
    }
    #[cfg(target_os = "macos")]
    {
        let rss_kb = Command::new("ps")
            .args(["-o", "rss=", "-p", &pid.to_string()])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<u64>().ok())
            .unwrap_or(0);
        (rss_kb, rss_kb, 1)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = pid;
        (0, 0, 1)
    }
}

#[cfg(target_os = "linux")]
fn read_linux_smaps_pss_rss(pid: u32) -> (u64, u64) {
    let mut pss_kb = 0u64;
    let mut rss_kb = 0u64;
    if let Ok(raw) = fs::read_to_string(format!("/proc/{pid}/smaps_rollup")) {
        for line in raw.lines() {
            if let Some(rest) = line.strip_prefix("Pss:") {
                pss_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|n| n.parse::<u64>().ok())
                    .unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("Rss:") {
                rss_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|n| n.parse::<u64>().ok())
                    .unwrap_or(0);
            }
        }
    }
    (pss_kb, rss_kb)
}

/// Return `(total_tree_pss_kb, total_tree_rss_kb, webview_pss_kb)`.
pub fn read_process_tree_mem_kb(
    root_pid: u32,
    root_pss_kb: u64,
    root_rss_kb: u64,
) -> (u64, u64, u64) {
    #[cfg(target_os = "linux")]
    {
        let mut total_pss = root_pss_kb;
        let mut total_rss = root_rss_kb;
        let mut webkit_pss = 0u64;

        let Ok(entries) = fs::read_dir("/proc") else {
            return (total_pss, total_rss, webkit_pss);
        };
        for entry in entries.flatten() {
            let Ok(child_pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            if child_pid == root_pid {
                continue;
            }
            let Ok(stat) = fs::read_to_string(format!("/proc/{child_pid}/stat")) else {
                continue;
            };
            let Some(after_comm) = stat.rfind(')') else {
                continue;
            };
            let fields: Vec<&str> = stat[after_comm + 1..].split_whitespace().collect();
            let ppid = fields
                .get(1)
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(0);
            if ppid == root_pid {
                let (c_pss, c_rss) = read_linux_smaps_pss_rss(child_pid);
                let comm = fs::read_to_string(format!("/proc/{child_pid}/comm")).unwrap_or_default();
                if comm.contains("WebKit") {
                    webkit_pss += c_pss;
                }
                total_pss += c_pss;
                total_rss += c_rss;
            }
        }
        (total_pss, total_rss, webkit_pss)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = root_pid;
        (root_pss_kb, root_rss_kb, 0)
    }
}

/// Check whether a process with `pid` is currently running.
pub fn process_exists(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(target_os = "linux")]
    {
        Path::new(&format!("/proc/{pid}")).exists()
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    unsafe {
        libc::kill(pid as libc::pid_t, 0) == 0
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
        use windows_sys::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            return false;
        }
        let mut exit_code: u32 = 0;
        let ok = unsafe { GetExitCodeProcess(handle, &mut exit_code) };
        unsafe {
            CloseHandle(handle);
        }
        ok != 0 && exit_code == STILL_ACTIVE as u32
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
        false
    }
}

/// Extra platform accelerator detections (DirectML on Windows, Metal/CoreML on macOS).
pub fn probe_extra_accelerators(storage_root: &Path) -> Vec<String> {
    let mut extras = Vec::new();
    #[cfg(windows)]
    {
        let sys_root = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let has_dml_dll = sys_root.join(r"System32\DirectML.dll").is_file();
        let has_dml_rt = runtime_has_ort_provider(storage_root, "DmlExecutionProvider");
        if has_dml_dll || has_dml_rt {
            extras.push("directml".to_string());
        }
    }
    #[cfg(target_os = "macos")]
    {
        if cfg!(target_arch = "aarch64") {
            extras.push("metal".to_string());
        } else if Command::new("system_profiler")
            .arg("SPDisplaysDataType")
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("Metal"))
        {
            extras.push("metal".to_string());
        }
        if runtime_has_ort_provider(storage_root, "CoreMLExecutionProvider") {
            extras.push("coreml".to_string());
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = storage_root;
    }
    extras
}

#[cfg(any(windows, target_os = "macos"))]
fn runtime_has_ort_provider(storage_root: &Path, provider: &str) -> bool {
    let Ok(entries) = fs::read_dir(storage_root.join("runtimes")) else {
        return false;
    };
    let script = format!(
        "import sys\ntry:\n import onnxruntime as o\n sys.exit(0 if '{provider}' in o.get_available_providers() else 1)\nexcept Exception:\n sys.exit(1)"
    );
    for entry in entries.flatten() {
        let py = venv_python_path(&entry.path());
        if !py.is_file() {
            continue;
        }
        let mut cmd = Command::new(&py);
        cmd.args(["-c", &script])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        configure_bg_std_command(&mut cmd);
        if cmd.status().is_ok_and(|s| s.success()) {
            return true;
        }
    }
    false
}

/// Checks whether a canonical path is a protected OS or user root directory.
pub fn is_protected_os_path(canon_target: &Path) -> Option<String> {
    #[cfg(unix)]
    {
        if canon_target == Path::new("/") {
            return Some("Cannot delete the filesystem root directory.".into());
        }
        let mut exact: Vec<&str> = vec![
            "/bin", "/boot", "/dev", "/etc", "/home", "/lib", "/lib32", "/lib64", "/media",
            "/mnt", "/opt", "/proc", "/root", "/run", "/sbin", "/snap", "/srv", "/sys", "/tmp",
            "/usr", "/var",
        ];
        #[cfg(target_os = "macos")]
        exact.extend(["/System", "/Library", "/Applications", "/Users", "/private"]);
        for sys in exact {
            if canon_target == Path::new(sys) {
                return Some(format!("Protected system directory '{sys}' cannot be deleted."));
            }
        }
        let mut prefixes: Vec<&str> = vec![
            "/bin", "/boot", "/dev", "/etc", "/lib", "/lib32", "/lib64", "/proc", "/root",
            "/run", "/sbin", "/sys", "/usr", "/var",
        ];
        #[cfg(target_os = "macos")]
        prefixes.extend(["/System", "/Library", "/Applications"]);
        for prefix in prefixes {
            if canon_target.starts_with(prefix) {
                return Some(format!(
                    "Paths inside protected system directory '{prefix}' cannot be deleted."
                ));
            }
        }
        if let Some(home) = dirs::home_dir().and_then(|h| fs::canonicalize(h).ok()) {
            if canon_target == home {
                return Some("Home directory cannot be deleted.".into());
            }
            for sub in [
                "Desktop", "Documents", "Downloads", "Music", "Pictures", "Videos", "Public",
                "Templates", "Library", ".local", ".local/share", ".config", ".cache", ".ssh",
                ".gnupg", ".mozilla",
            ] {
                let p = home.join(sub);
                if canon_target == p
                    || (matches!(sub, ".ssh" | ".gnupg" | ".mozilla")
                        && canon_target.starts_with(&p))
                {
                    return Some(format!(
                        "Protected user directory '{}' cannot be deleted.",
                        p.display()
                    ));
                }
            }
        }
        None
    }

    #[cfg(windows)]
    {
        let raw = canon_target
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .to_ascii_lowercase()
            .replace('/', "\\");
        let trimmed = raw.trim_end_matches('\\');
        if trimmed.len() == 2 && trimmed.ends_with(':') {
            return Some("Cannot delete a drive root directory.".into());
        }
        for env_var in ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramData"] {
            if let Some(val) = std::env::var_os(env_var) {
                let sys = val
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .replace('/', "\\");
                let sys = sys.trim_end_matches('\\');
                if trimmed == sys || trimmed.starts_with(&format!("{sys}\\")) {
                    return Some(format!(
                        "Paths inside protected Windows directory '{}' cannot be deleted.",
                        val.to_string_lossy()
                    ));
                }
            }
        }
        if trimmed == r"c:\users" {
            return Some("Protected Windows Users directory cannot be deleted.".into());
        }
        if let Some(home) = dirs::home_dir() {
            let h = home
                .to_string_lossy()
                .to_ascii_lowercase()
                .replace('/', "\\");
            let h = h.trim_end_matches('\\');
            if trimmed == h {
                return Some("User profile directory cannot be deleted.".into());
            }
            for sub in ["desktop", "documents", "downloads", "music", "pictures", "videos", "appdata", ".ssh"] {
                let p = format!("{h}\\{sub}");
                if trimmed == p || (sub == ".ssh" && trimmed.starts_with(&format!("{p}\\"))) {
                    return Some(format!("Protected user directory '{sub}' cannot be deleted."));
                }
            }
        }
        None
    }

    #[cfg(not(any(unix, windows)))]
    {
        let _ = canon_target;
        None
    }
}

/// Checks OS read/write/execute permission flags cleanly on Unix and falls back to metadata checks on Windows.
pub fn can_write_dir(path: &Path) -> bool {
    #[cfg(unix)]
    {
        unix_access(path, libc::W_OK | libc::X_OK)
    }
    #[cfg(not(unix))]
    {
        fs::metadata(path).is_ok_and(|m| m.is_dir() && !m.permissions().readonly())
    }
}

pub fn can_read_traverse_dir(path: &Path) -> bool {
    #[cfg(unix)]
    {
        unix_access(path, libc::R_OK | libc::X_OK)
    }
    #[cfg(not(unix))]
    {
        fs::read_dir(path).is_ok()
    }
}

pub fn can_write_target(path: &Path) -> bool {
    #[cfg(unix)]
    {
        unix_access(path, libc::W_OK)
    }
    #[cfg(not(unix))]
    {
        fs::metadata(path).is_ok_and(|m| !m.permissions().readonly())
    }
}

#[cfg(unix)]
fn unix_access(path: &Path, mode: libc::c_int) -> bool {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let Ok(cpath) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    unsafe { libc::access(cpath.as_ptr(), mode) == 0 }
}

/// Decode a URI path from `fbmedia://` / loopback HTTP media transport into a native path.
pub fn decode_media_uri_path(uri_path: &str) -> PathBuf {
    decode_media_uri_path_for(uri_path, cfg!(windows))
}

pub fn decode_media_uri_path_for(uri_path: &str, is_windows: bool) -> PathBuf {
    let decoded = percent_encoding::percent_decode_str(uri_path)
        .decode_utf8_lossy()
        .into_owned();
    if is_windows {
        let stripped = decoded.strip_prefix('/').unwrap_or(&decoded);
        let bytes = stripped.as_bytes();
        let has_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
        if has_drive {
            return PathBuf::from(stripped.replace('/', "\\"));
        }
        PathBuf::from(decoded.replace('/', "\\"))
    } else if decoded.starts_with('/') {
        PathBuf::from(decoded)
    } else {
        PathBuf::from(format!("/{decoded}"))
    }
}

/// Attempt gentle allocator trimming after idle memory reclamation (Linux glibc).
pub fn trim_allocator() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        libc::malloc_trim(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_unix_and_windows_media_paths_with_unicode() {
        assert_eq!(
            decode_media_uri_path_for("/home/user/video%20vi%E1%BB%87t.mp4", false),
            PathBuf::from("/home/user/video việt.mp4")
        );
        assert_eq!(
            decode_media_uri_path_for("home/user/clip.mp4", false),
            PathBuf::from("/home/user/clip.mp4")
        );
        assert_eq!(
            decode_media_uri_path_for("/C:/Users/Tho/video%20vi%E1%BB%87t.mp4", true),
            PathBuf::from(r"C:\Users\Tho\video việt.mp4")
        );
        assert_eq!(
            decode_media_uri_path_for("/C%3A/Users/Tho/clip.mp4", true),
            PathBuf::from(r"C:\Users\Tho\clip.mp4")
        );
    }

    #[test]
    fn confined_dir_creates_private_file_and_rejects_traversal() {
        let base = std::env::temp_dir().join(format!("fb_plat_{}", uuid::Uuid::new_v4()));
        create_dir_private(&base).unwrap();
        let dir = ConfinedDir::open(&base).unwrap();
        assert!(dir.create_private_file("../escape.txt").is_err());
        assert!(dir.create_private_file("sub/escape.txt").is_err());
        let mut f = dir.create_private_file("ok-việt.txt").unwrap();
        use std::io::Write;
        f.write_all(b"hello").unwrap();
        drop(f);
        dir.verify_unchanged(&base, "changed").unwrap();
        dir.remove_file("ok-việt.txt").unwrap();
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn available_disk_reports_positive_space() {
        assert!(available_disk_bytes(&std::env::temp_dir()) > 0);
    }
}
