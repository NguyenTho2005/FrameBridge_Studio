use crate::error::{AppError, AppResult};
#[cfg(target_os = "linux")]
use chrono::Local;
#[cfg(target_os = "linux")]
use percent_encoding::{utf8_percent_encode, AsciiSet, CONTROLS};
use serde::{Deserialize, Serialize};
use std::fs;
#[cfg(target_os = "linux")]
use std::io::Write;
use std::path::{Path, PathBuf};
#[cfg(target_os = "linux")]
use std::process::Command;

/// FreeDesktop Trash Spec v1.0 percent-encoding set: encode everything except
/// unreserved URI characters and `/`.
#[cfg(target_os = "linux")]
const TRASH_PATH_ENCODE_SET: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'[')
    .add(b'\\')
    .add(b']')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}')
    .add(b'&')
    .add(b'+')
    .add(b'=')
    .add(b';')
    .add(b':');

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TrashUndoToken {
    pub trashed_path: String,
    pub trashinfo_path: String,
    pub original_path: String,
    pub was_dir: bool,
}

/// Resolve the XDG Trash directory relative to `data_dir` so isolated XDG tests
/// trash into their temp profile while normal desktop runs use `~/.local/share/Trash`.
pub fn resolve_trash_root(data_dir: &Path) -> PathBuf {
    data_dir.parent().unwrap_or(data_dir).join("Trash")
}

#[cfg(target_os = "linux")]
fn ensure_dir_private(dir: &Path) -> AppResult<()> {
    if dir.exists() {
        let meta = fs::symlink_metadata(dir)?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(AppError::PermissionDenied(format!(
                "Unsafe trash directory: {}",
                dir.display()
            )));
        }
        return Ok(());
    }
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent)?;
    }
    crate::platform::create_dir_private(dir).or_else(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            Ok(())
        } else {
            Err(e)
        }
    })?;
    Ok(())
}

/// Moves a file or directory to FreeDesktop XDG Trash on Linux, or OS Trash/Recycle Bin
/// via the `trash` crate on Windows and macOS, without ever falling back to permanent deletion.
pub fn move_to_xdg_trash(trash_root: &Path, target: &Path) -> AppResult<TrashUndoToken> {
    let meta = fs::symlink_metadata(target).map_err(|e| {
        AppError::NotFound(format!("Target '{}' unavailable: {e}", target.display()))
    })?;
    if crate::platform::is_link_or_reparse(&meta) {
        return Err(AppError::PermissionDenied(format!(
            "Refusing to trash symlink directly: {}",
            target.display()
        )));
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = trash_root;
        let was_dir = meta.is_dir();
        let canon_target = fs::canonicalize(target)?;
        trash::delete(&canon_target).map_err(|e| {
            AppError::Unavailable(format!(
                "Failed to move item to OS Trash/Recycle Bin: {e}. Permanent deletion was NOT performed."
            ))
        })?;
        return Ok(TrashUndoToken {
            trashed_path: String::new(),
            trashinfo_path: String::new(),
            original_path: canon_target.to_string_lossy().into_owned(),
            was_dir,
        });
    }
    #[cfg(target_os = "linux")]
    {
        move_to_linux_xdg_trash(trash_root, target, meta.is_dir())
    }
}

#[cfg(target_os = "linux")]
fn move_to_linux_xdg_trash(trash_root: &Path, target: &Path, was_dir: bool) -> AppResult<TrashUndoToken> {
    let canon_target = fs::canonicalize(target)?;
    let files_dir = trash_root.join("files");
    let info_dir = trash_root.join("info");
    ensure_dir_private(trash_root)?;
    ensure_dir_private(&files_dir)?;
    ensure_dir_private(&info_dir)?;

    let base_name = canon_target
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty() && *s != "." && *s != "..")
        .ok_or_else(|| AppError::InvalidPath("Invalid target name for Trash".into()))?;

    let mut chosen_name = base_name.to_string();
    let mut info_file = None;
    let mut info_path = PathBuf::new();
    let mut trashed_path = PathBuf::new();

    for attempt in 0..32 {
        let candidate = if attempt == 0 {
            base_name.to_string()
        } else {
            let suffix = &uuid::Uuid::new_v4().to_string()[..8];
            format!("{base_name}.{suffix}")
        };
        let ip = info_dir.join(format!("{candidate}.trashinfo"));
        let tp = files_dir.join(&candidate);
        if tp.exists() || fs::symlink_metadata(&tp).is_ok() {
            continue;
        }
        match fs::OpenOptions::new().write(true).create_new(true).open(&ip) {
            Ok(file) => {
                chosen_name = candidate;
                info_path = ip;
                trashed_path = tp;
                info_file = Some(file);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }

    let mut info_file = info_file
        .ok_or_else(|| AppError::Internal("Could not allocate unique Trash entry".into()))?;
    let encoded_path = utf8_percent_encode(
        &canon_target.to_string_lossy(),
        TRASH_PATH_ENCODE_SET,
    )
    .to_string();
    let deletion_date = Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
    let trashinfo_body = format!(
        "[Trash Info]\nPath={encoded_path}\nDeletionDate={deletion_date}\n"
    );
    if let Err(err) = info_file.write_all(trashinfo_body.as_bytes()).and_then(|_| info_file.sync_all()) {
        let _ = fs::remove_file(&info_path);
        return Err(err.into());
    }
    drop(info_file);

    match fs::rename(&canon_target, &trashed_path) {
        Ok(()) => Ok(TrashUndoToken {
            trashed_path: trashed_path.to_string_lossy().into_owned(),
            trashinfo_path: info_path.to_string_lossy().into_owned(),
            original_path: canon_target.to_string_lossy().into_owned(),
            was_dir,
        }),
        Err(rename_err) => {
            let _ = fs::remove_file(&info_path);
            let is_exdev = rename_err.raw_os_error() == Some(libc::EXDEV);
            if !is_exdev {
                return Err(AppError::Io(rename_err));
            }
            // Cross-device fallback: delegate ONLY to `gio trash`. Never unlink permanently.
            let gio = crate::paths::resolve_executable("gio").ok_or_else(|| {
                AppError::Unavailable(
                    "Cross-device Move to Trash requires 'gio', which is unavailable. Permanent deletion was NOT performed.".into(),
                )
            })?;
            let status = Command::new(gio)
                .arg("trash")
                .arg("--")
                .arg(&canon_target)
                .status()
                .map_err(|e| {
                    AppError::Unavailable(format!(
                        "Failed to run 'gio trash': {e}. Permanent deletion was NOT performed."
                    ))
                })?;
            if !status.success() {
                return Err(AppError::Internal(format!(
                    "'gio trash' exited with status {status}. Permanent deletion was NOT performed."
                )));
            }
            Ok(TrashUndoToken {
                trashed_path: files_dir.join(&chosen_name).to_string_lossy().into_owned(),
                trashinfo_path: info_dir
                    .join(format!("{chosen_name}.trashinfo"))
                    .to_string_lossy()
                    .into_owned(),
                original_path: canon_target.to_string_lossy().into_owned(),
                was_dir,
            })
        }
    }
}

/// Restores a previously trashed item back to its original path inside `allowed_parent_root`.
pub fn restore_from_xdg_trash(
    trash_root: &Path,
    token: &TrashUndoToken,
    allowed_parent_root: &Path,
) -> AppResult<()> {
    #[cfg(not(target_os = "linux"))]
    {
        let _ = trash_root;
        let orig = Path::new(&token.original_path);
        let parent = orig
            .parent()
            .ok_or_else(|| AppError::InvalidPath("Invalid restore destination".into()))?;
        let canon_allowed = fs::canonicalize(allowed_parent_root)?;
        let canon_parent = fs::canonicalize(parent)?;
        if canon_parent != canon_allowed && !canon_parent.starts_with(&canon_allowed) {
            return Err(AppError::PermissionDenied(
                "Restore destination escapes allowed project root".into(),
            ));
        }
        let items = trash::os_limited::list().map_err(|e| {
            AppError::Unavailable(format!("Unable to enumerate OS Trash/Recycle Bin: {e}"))
        })?;
        let matched = items
            .into_iter()
            .find(|it| it.original_path() == orig)
            .ok_or_else(|| AppError::NotFound("Trashed item no longer exists".into()))?;
        trash::os_limited::restore_all([matched]).map_err(|e| {
            AppError::Internal(format!("Failed to restore item from OS Trash/Recycle Bin: {e}"))
        })?;
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    restore_from_linux_xdg_trash(trash_root, token, allowed_parent_root)
}

#[cfg(target_os = "linux")]
fn restore_from_linux_xdg_trash(
    trash_root: &Path,
    token: &TrashUndoToken,
    allowed_parent_root: &Path,
) -> AppResult<()> {
    let files_dir = fs::canonicalize(trash_root.join("files"))
        .map_err(|e| AppError::NotFound(format!("Trash files directory unavailable: {e}")))?;
    let info_dir = fs::canonicalize(trash_root.join("info")).ok();

    let trashed_path = Path::new(&token.trashed_path);
    let trashed_meta = fs::symlink_metadata(trashed_path)
        .map_err(|e| AppError::NotFound(format!("Trashed item no longer exists: {e}")))?;
    if trashed_meta.file_type().is_symlink() {
        return Err(AppError::PermissionDenied(
            "Refusing to restore symlink from Trash".into(),
        ));
    }
    let canon_trashed = fs::canonicalize(trashed_path)?;
    if canon_trashed == files_dir || !canon_trashed.starts_with(&files_dir) {
        return Err(AppError::PermissionDenied(
            "Trashed path escapes Trash directory".into(),
        ));
    }

    let original_path = Path::new(&token.original_path);
    let orig_parent = original_path
        .parent()
        .ok_or_else(|| AppError::InvalidPath("Invalid restore destination".into()))?;
    let canon_allowed = fs::canonicalize(allowed_parent_root)?;
    if !orig_parent.exists() {
        let mut cursor = orig_parent;
        while !cursor.exists() {
            cursor = cursor
                .parent()
                .ok_or_else(|| AppError::PermissionDenied("Invalid restore destination parent".into()))?;
        }
        let canon_existing = fs::canonicalize(cursor)?;
        if canon_existing != canon_allowed && !canon_existing.starts_with(&canon_allowed) {
            return Err(AppError::PermissionDenied(
                "Restore destination escapes allowed project root".into(),
            ));
        }
        fs::create_dir_all(orig_parent)?;
    }
    let canon_parent = fs::canonicalize(orig_parent)?;
    if canon_parent != canon_allowed && !canon_parent.starts_with(&canon_allowed) {
        return Err(AppError::PermissionDenied(
            "Restore destination escapes allowed project root".into(),
        ));
    }
    if original_path.exists() || fs::symlink_metadata(original_path).is_ok() {
        return Err(AppError::Conflict(format!(
            "Cannot restore: destination already exists at {}",
            original_path.display()
        )));
    }

    fs::rename(&canon_trashed, original_path)?;
    if let Some(canon_info_dir) = info_dir {
        let info_path = Path::new(&token.trashinfo_path);
        if let Ok(canon_info) = fs::canonicalize(info_path) {
            if canon_info.starts_with(&canon_info_dir) {
                let _ = fs::remove_file(&canon_info);
            }
        }
    }
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn move_and_restore_file_and_dir_using_isolated_trash() {
        let base = std::env::temp_dir().join(format!("fb_trash_test_{}", uuid::Uuid::new_v4()));
        let data_dir = base.join("data");
        let work_dir = data_dir.join("projects/p1");
        fs::create_dir_all(&work_dir).unwrap();
        let trash_root = resolve_trash_root(&data_dir);

        let file_path = work_dir.join("scene image (1).png");
        fs::write(&file_path, b"PNGDATA").unwrap();
        let token = move_to_xdg_trash(&trash_root, &file_path).unwrap();
        assert!(!file_path.exists());
        assert!(Path::new(&token.trashed_path).is_file());
        let info_text = fs::read_to_string(&token.trashinfo_path).unwrap();
        assert!(info_text.starts_with("[Trash Info]\nPath="));
        assert!(info_text.contains("scene%20image"));
        assert!(info_text.contains("DeletionDate="));

        restore_from_xdg_trash(&trash_root, &token, &work_dir).unwrap();
        assert!(file_path.is_file());
        assert_eq!(fs::read(&file_path).unwrap(), b"PNGDATA");
        assert!(!Path::new(&token.trashinfo_path).exists());

        // Symlink refusal
        let sym = work_dir.join("evil-link");
        std::os::unix::fs::symlink(&file_path, &sym).unwrap();
        let err = move_to_xdg_trash(&trash_root, &sym).unwrap_err();
        assert!(matches!(err, AppError::PermissionDenied(_)));
        assert!(file_path.is_file());

        // Directory trash + restore
        let sub = work_dir.join("sub");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("a.txt"), b"hello").unwrap();
        let dir_token = move_to_xdg_trash(&trash_root, &sub).unwrap();
        assert!(dir_token.was_dir);
        assert!(!sub.exists());
        restore_from_xdg_trash(&trash_root, &dir_token, &work_dir).unwrap();
        assert!(sub.join("a.txt").is_file());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn restore_rejects_escape_outside_allowed_root() {
        let base = std::env::temp_dir().join(format!("fb_trash_esc_{}", uuid::Uuid::new_v4()));
        let trash_root = base.join("Trash");
        let allowed = base.join("allowed");
        let outside = base.join("outside");
        fs::create_dir_all(&allowed).unwrap();
        fs::create_dir_all(&outside).unwrap();
        let target = outside.join("secret.txt");
        fs::write(&target, b"x").unwrap();
        let token = move_to_xdg_trash(&trash_root, &target).unwrap();
        let err = restore_from_xdg_trash(&trash_root, &token, &allowed).unwrap_err();
        assert!(matches!(err, AppError::PermissionDenied(_)));
        assert!(Path::new(&token.trashed_path).is_file());
        let _ = fs::remove_dir_all(&base);
    }
}
