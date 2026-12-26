//! Only the desktop owns crash recovery. Broker processes still share SQLite.
use crate::error::{AppError, AppResult};
use std::{fs, path::Path};

pub fn acquire(db: &Path) -> AppResult<fs::File> {
    let conflict = || {
        AppError::Conflict(
        "FrameBridge đang mở. Hãy hoàn tất tác vụ và đóng phiên bản cũ trước khi nâng cấp.\nFinish active jobs and close the other FrameBridge window before upgrading.".into()
    )
    };
    let file = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(db.with_extension("desktop.lock"))?;
    match file.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Err(conflict()),
        Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
    }
    // 1.5.4 predates the desktop lock. Compare open file identities, including
    // paths reached via symlinks and executables replaced during an upgrade.
    #[cfg(target_os = "linux")]
    if db.try_exists()? {
        use std::os::unix::fs::MetadataExt;
        let target = db.metadata()?;
        for entry in fs::read_dir("/proc")?.flatten() {
            let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            if pid == std::process::id() {
                continue;
            }
            let process = entry.path();
            if !fs::read_link(process.join("exe"))
                .ok()
                .and_then(|p| p.file_name().map(|s| s.to_owned()))
                .is_some_and(|name| {
                    name == crate::NAME || name == format!("{} (deleted)", crate::NAME).as_str()
                })
            {
                continue;
            }
            if let Ok(mut files) = fs::read_dir(process.join("fd")) {
                if files.any(|f| {
                    f.and_then(|f| fs::metadata(f.path()))
                        .is_ok_and(|m| m.dev() == target.dev() && m.ino() == target.ino())
                }) {
                    return Err(conflict());
                }
            }
        }
    }
    Ok(file)
}

pub fn warn(error: AppError) {
    eprintln!("{error}");
    #[cfg(target_os = "linux")]
    if gtk::init().is_ok() {
        use gtk::prelude::*;
        let dialog = gtk::MessageDialog::new(
            None::<&gtk::Window>,
            gtk::DialogFlags::MODAL,
            gtk::MessageType::Warning,
            gtk::ButtonsType::Close,
            &error.to_string(),
        );
        dialog.run();
    }
}

#[test]
fn only_one_desktop_per_profile() {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&dir).unwrap();
    let db = dir.join("one.db");
    let guard = acquire(&db).unwrap();
    assert!(matches!(acquire(&db), Err(AppError::Conflict(_))));
    assert!(acquire(&dir.join("two.db")).is_ok());
    drop(guard);
    assert!(acquire(&db).is_ok());
    fs::remove_dir_all(dir).unwrap();
}
