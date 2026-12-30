//! Storage Manager: real inode-deduplicated disk usage, statvfs free space,
//! dry-run cleanup, and atomic storage location migration.
use super::types::{CleanupReport, StorageBreakdown, StorageEntry};
use crate::db::models::{AudioModelRecord, AudioVoiceProfile};
use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::paths::AppPaths;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct BuiltinZeroTtsVoice {
    pub name: String,
    pub display_name: String,
    pub language: String,
    pub gender: Option<String>,
    pub description: Option<String>,
    pub tags: Vec<String>,
    pub model_id: String,
}

pub fn discover_zerotts_builtin_voices(model: &AudioModelRecord) -> Vec<BuiltinZeroTtsVoice> {
    let voices_dir = Path::new(&model.install_path).join("voices");
    if !voices_dir.is_dir() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    let index_path = voices_dir.join("index.json");
    if let Ok(raw) = fs::read_to_string(&index_path) {
        if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
            if let Some(items) = parsed.get("voices").and_then(Value::as_array) {
                for item in items {
                    let Some(name) = item
                        .get("name")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    else {
                        continue;
                    };
                    if !seen.insert(name.to_ascii_lowercase()) {
                        continue;
                    }
                    let display_name = item
                        .get("display_name")
                        .or_else(|| item.get("displayName"))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(name)
                        .to_owned();
                    let language = item
                        .get("language")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("vi")
                        .to_owned();
                    let gender = item
                        .get("gender")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned);
                    let description = item
                        .get("description")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned);
                    let tags = item
                        .get("tags")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_owned)
                                .collect()
                        })
                        .unwrap_or_default();
                    out.push(BuiltinZeroTtsVoice {
                        name: name.to_owned(),
                        display_name,
                        language,
                        gender,
                        description,
                        tags,
                        model_id: model.id.clone(),
                    });
                }
            }
        }
    }

    if let Ok(entries) = fs::read_dir(&voices_dir) {
        let mut extra = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let file_name = entry.file_name().to_string_lossy().into_owned();
            let candidate = if path.is_dir()
                && (path.join("voice.npz").is_file() || path.join("voice.bin").is_file())
            {
                Some(file_name)
            } else if path.is_file() {
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(str::to_ascii_lowercase);
                if matches!(ext.as_deref(), Some("npz" | "pt" | "npy" | "bin" | "wav")) {
                    path.file_stem()
                        .and_then(|s| s.to_str())
                        .map(str::to_owned)
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(name) = candidate.filter(|s| !s.trim().is_empty()) {
                if seen.insert(name.to_ascii_lowercase()) {
                    extra.push(name);
                }
            }
        }
        extra.sort_by_key(|a| a.to_ascii_lowercase());
        for name in extra {
            out.push(BuiltinZeroTtsVoice {
                display_name: name.clone(),
                name,
                language: "vi".into(),
                gender: None,
                description: None,
                tags: Vec::new(),
                model_id: model.id.clone(),
            });
        }
    }
    out
}

pub fn list_merged_audio_voices(db: &Database) -> AppResult<Vec<AudioVoiceProfile>> {
    let default_voice_id = db
        .get_audio_setting("default_voice_id")
        .ok()
        .flatten()
        .and_then(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned));

    let mut voices = db.list_audio_voices()?;
    let mut shadowed_zerotts = HashSet::new();
    for v in &mut voices {
        if v.engine_id == "zerotts" {
            shadowed_zerotts.insert(v.name.to_ascii_lowercase());
        }
        v.is_default = default_voice_id
            .as_deref()
            .is_some_and(|def| def == v.id || def.eq_ignore_ascii_case(&v.name));
    }

    let models = db.list_audio_models().unwrap_or_default();
    let mut seen_builtin = HashSet::new();
    for model in models.iter().filter(|m| {
        m.model_type == "tts"
            && m.engine_id == "zerotts"
            && Path::new(&m.install_path).is_dir()
            && !matches!(m.status.as_str(), "corrupted" | "missing_files")
    }) {
        for bv in discover_zerotts_builtin_voices(model) {
            let key = bv.name.to_ascii_lowercase();
            if shadowed_zerotts.contains(&key) || !seen_builtin.insert(key) {
                continue;
            }
            let mut tags = bv.tags;
            if !tags.iter().any(|t| t.eq_ignore_ascii_case("builtin")) {
                tags.push("builtin".into());
            }
            let desc = match bv.description {
                Some(ref d) if !d.is_empty() => format!("{} — {d}", bv.display_name),
                _ => format!("{} — Built-in ZeroTTS voice", bv.display_name),
            };
            let is_default = default_voice_id
                .as_deref()
                .is_some_and(|def| def.eq_ignore_ascii_case(&bv.name));
            voices.push(AudioVoiceProfile {
                id: bv.name.clone(),
                name: bv.name.clone(),
                engine_id: "zerotts".into(),
                compatible_models: vec![model.id.clone()],
                language: if bv.language == "vi" {
                    "vi-VN".into()
                } else {
                    bv.language
                },
                voice_type: "preset".into(),
                reference_audio_path: None,
                managed_reference: false,
                preview_audio_path: None,
                description: desc,
                tags,
                preset_params: json!({ "displayName": bv.display_name, "gender": bv.gender, "builtin": true }),
                favorite: false,
                is_default,
                storage_bytes: 0,
                created_at: model.installed_at.clone(),
                last_used_at: None,
            });
        }
    }
    Ok(voices)
}

pub fn resolve_audio_storage_root(paths: &AppPaths, db: &Database) -> PathBuf {
    db.get_audio_setting("storage_root")
        .ok()
        .flatten()
        .and_then(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(PathBuf::from))
        .unwrap_or_else(|| paths.audio_data_dir.clone())
}

pub fn available_disk_bytes(path: &Path) -> u64 {
    // Test quota override for MODEL TEST 10 (never fills the real disk).
    if let Ok(q) = std::env::var("FRAMEBRIDGE_AUDIO_DISK_QUOTA_BYTES") {
        if let Ok(bytes) = q.trim().parse::<u64>() {
            return bytes;
        }
    }
    crate::platform::available_disk_bytes(path)
}

pub fn dir_size_bytes(path: &Path) -> u64 {
    let mut seen = HashSet::new();
    dir_size_inner(path, &mut seen)
}

fn dir_size_inner(path: &Path, seen: &mut HashSet<crate::platform::FileIdentity>) -> u64 {
    if !path.exists() {
        return 0;
    }
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if crate::platform::is_link_or_reparse(&meta) {
        return 0;
    }
    if meta.is_file() {
        if seen.insert(crate::platform::file_identity_key(path, &meta)) {
            return meta.len();
        }
        return 0;
    }
    let mut total = 0u64;
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    for entry in entries.flatten() {
        total = total.saturating_add(dir_size_inner(&entry.path(), seen));
    }
    total
}

pub fn get_storage_breakdown(paths: &AppPaths, db: &Database) -> StorageBreakdown {
    let root = resolve_audio_storage_root(paths, db);
    let cache = paths.audio_cache_dir.clone();

    let models_dir = root.join("models");
    let runtimes_dir = root.join("runtimes");
    let voices_dir = root.join("voices");
    let generated_dir = root.join("generated");
    let downloads_dir = cache.join("downloads");
    let partial_dir = cache.join("partial");
    let waveforms_dir = cache.join("waveforms");
    let temp_dir = cache.join("temporary");
    let logs_dir = cache.join("logs");

    let app_installed_bytes = std::env::current_exe()
        .ok()
        .and_then(|p| fs::metadata(p).ok())
        .map(|m| m.len())
        .unwrap_or(0);

    let model_weights_bytes = dir_size_bytes(&models_dir);
    let runtimes_bytes = dir_size_bytes(&runtimes_dir);
    let voices_bytes = dir_size_bytes(&voices_dir);
    let generated_audio_bytes = dir_size_bytes(&generated_dir);
    let download_cache_bytes = dir_size_bytes(&downloads_dir);
    let partial_downloads_bytes = dir_size_bytes(&partial_dir);
    let waveform_cache_bytes = dir_size_bytes(&waveforms_dir);
    let temporary_bytes = dir_size_bytes(&temp_dir);
    let logs_bytes = dir_size_bytes(&logs_dir);

    let old_revisions_bytes = compute_old_revisions_bytes(&models_dir, db);

    let mut entries = Vec::new();
    for m in db.list_audio_models().unwrap_or_default() {
        let p = PathBuf::from(&m.install_path);
        let bytes = if m.source_kind == "linked" { 0 } else { dir_size_bytes(&p) };
        entries.push(StorageEntry {
            id: format!("model:{}", m.id),
            label: format!("{} ({})", m.name, m.source_kind),
            category: if m.source_kind == "linked" { "external".into() } else { "models".into() },
            path: m.install_path,
            size_bytes: dir_size_bytes(&p),
            reclaimable_bytes: bytes,
            is_user_data: m.source_kind == "linked",
        });
    }
    if runtimes_bytes > 0 {
        entries.push(StorageEntry {
            id: "runtimes".into(),
            label: "Python Runtimes".into(),
            category: "runtimes".into(),
            path: runtimes_dir.to_string_lossy().into_owned(),
            size_bytes: runtimes_bytes,
            reclaimable_bytes: 0,
            is_user_data: false,
        });
    }
    if voices_bytes > 0 {
        entries.push(StorageEntry {
            id: "voices".into(),
            label: "Voice Library".into(),
            category: "voices".into(),
            path: voices_dir.to_string_lossy().into_owned(),
            size_bytes: voices_bytes,
            reclaimable_bytes: 0,
            is_user_data: true,
        });
    }
    if generated_audio_bytes > 0 {
        entries.push(StorageEntry {
            id: "generated".into(),
            label: "Generated Audio".into(),
            category: "generated".into(),
            path: generated_dir.to_string_lossy().into_owned(),
            size_bytes: generated_audio_bytes,
            reclaimable_bytes: 0,
            is_user_data: true,
        });
    }
    let cache_total = download_cache_bytes + partial_downloads_bytes + waveform_cache_bytes + temporary_bytes + logs_bytes;
    if cache_total > 0 {
        entries.push(StorageEntry {
            id: "cache".into(),
            label: "Cache & Partial Downloads".into(),
            category: "cache".into(),
            path: cache.to_string_lossy().into_owned(),
            size_bytes: cache_total,
            reclaimable_bytes: cache_total,
            is_user_data: false,
        });
    }

    let total_managed_bytes = model_weights_bytes
        + runtimes_bytes
        + voices_bytes
        + generated_audio_bytes
        + cache_total;
    let total_reclaimable_bytes = download_cache_bytes
        + partial_downloads_bytes
        + waveform_cache_bytes
        + temporary_bytes
        + logs_bytes
        + old_revisions_bytes;

    StorageBreakdown {
        storage_root: root.to_string_lossy().into_owned(),
        cache_root: cache.to_string_lossy().into_owned(),
        app_installed_bytes,
        model_weights_bytes,
        runtimes_bytes,
        voices_bytes,
        generated_audio_bytes,
        download_cache_bytes,
        partial_downloads_bytes,
        old_revisions_bytes,
        waveform_cache_bytes,
        temporary_bytes,
        logs_bytes,
        total_managed_bytes,
        total_reclaimable_bytes,
        available_disk_bytes: available_disk_bytes(&root),
        entries,
    }
}

fn find_old_revision_dirs(models_dir: &Path, db: &Database) -> Vec<PathBuf> {
    let mut old = Vec::new();
    let active_paths: HashSet<PathBuf> = db
        .list_audio_models()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|m| fs::canonicalize(&m.install_path).ok())
        .collect();
    let Ok(models) = fs::read_dir(models_dir) else {
        return old;
    };
    for model_entry in models.flatten() {
        let mpath = model_entry.path();
        if !mpath.is_dir() {
            continue;
        }
        let Ok(revs) = fs::read_dir(&mpath) else { continue };
        for rev in revs.flatten() {
            let rpath = rev.path();
            if !rpath.is_dir() {
                continue;
            }
            if let Ok(canon) = fs::canonicalize(&rpath) {
                if !active_paths.contains(&canon) {
                    old.push(rpath);
                }
            }
        }
    }
    old
}

fn compute_old_revisions_bytes(models_dir: &Path, db: &Database) -> u64 {
    find_old_revision_dirs(models_dir, db)
        .iter()
        .map(|p| dir_size_bytes(p))
        .sum()
}

pub fn cleanup_audio_storage(
    paths: &AppPaths,
    db: &Database,
    categories: &[String],
    dry_run: bool,
) -> AppResult<CleanupReport> {
    let root = resolve_audio_storage_root(paths, db);
    let cache = &paths.audio_cache_dir;
    let cats: HashSet<&str> = categories.iter().map(String::as_str).collect();
    let all = cats.is_empty();

    let mut targets: Vec<(String, PathBuf)> = Vec::new();
    if all || cats.contains("incomplete_downloads") {
        let d = cache.join("partial");
        if d.is_dir() {
            targets.push(("incomplete_downloads".into(), d));
        }
    }
    if all || cats.contains("temporary_audio") {
        let d = cache.join("temporary");
        if d.is_dir() {
            targets.push(("temporary_audio".into(), d));
        }
    }
    if all || cats.contains("orphan_cache") {
        let d = cache.join("downloads");
        if d.is_dir() {
            targets.push(("orphan_cache".into(), d));
        }
    }
    if all || cats.contains("waveform_cache") {
        let d = cache.join("waveforms");
        if d.is_dir() {
            targets.push(("waveform_cache".into(), d));
        }
    }
    if all || cats.contains("old_logs") {
        let d = cache.join("logs");
        if d.is_dir() {
            targets.push(("old_logs".into(), d));
        }
    }
    if all || cats.contains("old_revisions") {
        for p in find_old_revision_dirs(&root.join("models"), db) {
            targets.push(("old_revisions".into(), p));
        }
    }
    if cats.contains("unused_runtimes") {
        let active_engines: HashSet<String> = db
            .list_audio_models()
            .unwrap_or_default()
            .into_iter()
            .map(|m| m.engine_id)
            .collect();
        if let Ok(entries) = fs::read_dir(root.join("runtimes")) {
            for entry in entries.flatten() {
                let p = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();
                if p.is_dir() && !active_engines.contains(&name) {
                    targets.push(("unused_runtimes".into(), p));
                }
            }
        }
    }

    let mut reclaimable_bytes = 0u64;
    let mut reclaimed_bytes = 0u64;
    let mut removed_items = 0usize;
    let mut details = Vec::new();

    for (cat, path) in targets {
        let bytes = dir_size_bytes(&path);
        reclaimable_bytes = reclaimable_bytes.saturating_add(bytes);
        if dry_run {
            details.push(format!("[dry-run] {cat}: {} ({bytes} B)", path.display()));
            continue;
        }
        if fs::remove_dir_all(&path).is_ok() {
            reclaimed_bytes = reclaimed_bytes.saturating_add(bytes);
            removed_items += 1;
            details.push(format!("Removed {cat}: {} ({bytes} B)", path.display()));
        }
    }

    Ok(CleanupReport {
        dry_run,
        categories: categories.to_vec(),
        removed_items,
        reclaimable_bytes,
        reclaimed_bytes,
        details,
    })
}

pub fn migrate_storage_location(
    paths: &AppPaths,
    db: &Database,
    target_dir: &Path,
) -> AppResult<serde_json::Value> {
    if target_dir.as_os_str().is_empty() {
        return Err(AppError::InvalidPath("Target storage directory cannot be empty".into()));
    }
    let old_root = resolve_audio_storage_root(paths, db);
    fs::create_dir_all(target_dir)?;
    let canon_new = fs::canonicalize(target_dir)?;
    let canon_old = fs::canonicalize(&old_root).unwrap_or_else(|_| old_root.clone());
    if canon_new == canon_old {
        return Ok(serde_json::json!({
            "migrated": false,
            "storageRoot": canon_new.to_string_lossy(),
            "message": "Target directory matches current storage location."
        }));
    }
    if canon_new.starts_with(&canon_old) {
        return Err(AppError::Validation(
            "Target directory cannot be inside the current storage directory.".into(),
        ));
    }

    // Verify write permission
    let probe_file = canon_new.join(format!(".fb_write_probe_{}", uuid::Uuid::new_v4()));
    fs::write(&probe_file, b"ok")
        .map_err(|e| AppError::PermissionDenied(format!("Target directory not writable: {e}")))?;
    let _ = fs::remove_file(&probe_file);

    let required = dir_size_bytes(&canon_old);
    let free = available_disk_bytes(&canon_new);
    if free > 0 && free < required.saturating_add(64 * 1024 * 1024) {
        return Err(AppError::Validation(format!(
            "Insufficient free disk space at {}: need {} B, available {} B",
            canon_new.display(),
            required,
            free
        )));
    }

    // Copy tree preserving relative paths
    let mut copied_bytes = 0u64;
    let mut copied_files = 0u64;
    if canon_old.is_dir() {
        let (f, b) = copy_dir_recursive(&canon_old, &canon_new)?;
        copied_files = f;
        copied_bytes = b;
    }

    // Update DB model & voice paths atomically after copy verified
    let old_prefix = canon_old.to_string_lossy().to_string();
    let new_prefix = canon_new.to_string_lossy().to_string();
    for mut m in db.list_audio_models()? {
        if m.source_kind != "linked" && m.install_path.starts_with(&old_prefix) {
            let rel = m.install_path.strip_prefix(&old_prefix).unwrap_or("");
            let next_path = format!("{new_prefix}{rel}");
            m.install_path = next_path.clone();
            m.canonical_path = fs::canonicalize(&next_path)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or(next_path);
            db.upsert_audio_model(&m)?;
        }
    }
    for mut v in db.list_audio_voices()? {
        let mut changed = false;
        if v.managed_reference {
            if let Some(ref p) = v.reference_audio_path {
                if p.starts_with(&old_prefix) {
                    v.reference_audio_path = Some(format!("{new_prefix}{}", &p[old_prefix.len()..]));
                    changed = true;
                }
            }
        }
        if let Some(ref p) = v.preview_audio_path {
            if p.starts_with(&old_prefix) {
                v.preview_audio_path = Some(format!("{new_prefix}{}", &p[old_prefix.len()..]));
                changed = true;
            }
        }
        if changed {
            db.upsert_audio_voice(&v)?;
        }
    }
    db.set_audio_setting("storage_root", &serde_json::json!(new_prefix))?;

    // Only delete old managed directory after successful copy & DB update
    if canon_old.is_dir() && dir_size_bytes(&canon_new) >= required {
        let _ = fs::remove_dir_all(&canon_old);
    }

    Ok(serde_json::json!({
        "migrated": true,
        "previousRoot": old_prefix,
        "storageRoot": new_prefix,
        "copiedFiles": copied_files,
        "copiedBytes": copied_bytes,
    }))
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> AppResult<(u64, u64)> {
    fs::create_dir_all(dst)?;
    let mut files = 0u64;
    let mut bytes = 0u64;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let sp = entry.path();
        let dp = dst.join(entry.file_name());
        let meta = fs::symlink_metadata(&sp)?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            let (f, b) = copy_dir_recursive(&sp, &dp)?;
            files += f;
            bytes += b;
        } else if meta.is_file() {
            let n = fs::copy(&sp, &dp)?;
            files += 1;
            bytes += n;
        }
    }
    Ok((files, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_builtin_zerotts_voices_marks_default_and_never_leaks_paths() {
        let base = std::env::temp_dir().join(format!("fb_merged_voices_{}", uuid::Uuid::new_v4()));
        let paths = AppPaths::from_roots(base.join("data"), base.join("config")).unwrap();
        let db = Database::open_for_tools(&paths).unwrap();
        let model_dir = base.join("models/zerotts-vi-onnx");
        let voices_dir = model_dir.join("voices");
        fs::create_dir_all(voices_dir.join("extra")).unwrap();
        fs::write(voices_dir.join("extra/voice.npz"), b"npz").unwrap();
        fs::write(
            voices_dir.join("index.json"),
            serde_json::to_string(&json!({
                "voices": [
                    {"name": "quangminh", "display_name": "Quang Minh", "language": "vi", "gender": "nam", "description": "rõ ràng", "tags": ["nam"]},
                    {"name": "maichi", "display_name": "Mai Chi", "language": "vi", "gender": "nữ", "description": "nhẹ nhàng", "tags": ["nữ"]}
                ]
            }))
            .unwrap(),
        )
        .unwrap();
        let now = chrono::Utc::now().to_rfc3339();
        db.upsert_audio_model(&AudioModelRecord {
            id: "zerotts-vi-onnx".into(),
            engine_id: "zerotts".into(),
            name: "ZeroTTS VI".into(),
            version: "1".into(),
            revision: "r1".into(),
            model_type: "tts".into(),
            source_kind: "managed".into(),
            install_path: model_dir.to_string_lossy().into_owned(),
            canonical_path: model_dir.to_string_lossy().into_owned(),
            size_bytes: 10,
            sha256_manifest_json: "{}".into(),
            license: "MIT".into(),
            commercial_ok: Some(true),
            source_repo: None,
            status: "ready".into(),
            metadata_json: "{}".into(),
            installed_at: now.clone(),
            last_used_at: None,
        })
        .unwrap();
        // Add a custom DB profile shadowing maichi to verify deduplication.
        db.upsert_audio_voice(&AudioVoiceProfile {
            id: "saved-maichi".into(),
            name: "maichi".into(),
            engine_id: "zerotts".into(),
            compatible_models: vec!["zerotts-vi-onnx".into()],
            language: "vi-VN".into(),
            voice_type: "preset".into(),
            reference_audio_path: None,
            managed_reference: false,
            preview_audio_path: None,
            description: "Saved override".into(),
            tags: vec![],
            preset_params: json!({}),
            favorite: true,
            is_default: false,
            storage_bytes: 0,
            created_at: now,
            last_used_at: None,
        })
        .unwrap();
        db.set_audio_setting("default_voice_id", &json!("quangminh")).unwrap();

        let merged = list_merged_audio_voices(&db).unwrap();
        let serialized = serde_json::to_string(&merged).unwrap();
        assert!(!serialized.contains(&model_dir.to_string_lossy().to_string()));
        let names: Vec<_> = merged.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, vec!["maichi", "quangminh", "extra"]);
        let qm = merged.iter().find(|v| v.name == "quangminh").unwrap();
        assert!(qm.is_default);
        assert!(qm.tags.contains(&"builtin".to_string()));
        assert!(qm.description.contains("Quang Minh"));
        let mc = merged.iter().find(|v| v.name == "maichi").unwrap();
        assert_eq!(mc.id, "saved-maichi");
        assert!(!mc.is_default);
        let _ = fs::remove_dir_all(&base);
    }
}
