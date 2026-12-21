use crate::db::models::ProjectSnapshot;
use crate::db::Database;
use crate::error::AppResult;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileManifest {
    pub files: Vec<FileDigest>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileDigest {
    pub rel_path: String,
    pub sha256: String,
    pub size: u64,
}

const IGNORED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    ".next",
    ".cache",
    ".framebridge-backups",
];

const MAX_SNAPSHOT_FILE_BYTES: u64 = 2 * 1024 * 1024; // 2 MB source snapshot cap per file

pub fn compute_source_hashes(root: &Path) -> BTreeMap<String, (String, u64)> {
    let mut map = BTreeMap::new();
    walk_files(root, root, &mut map);
    map
}

fn walk_files(root: &Path, dir: &Path, out: &mut BTreeMap<String, (String, u64)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            if IGNORED_DIRS.contains(&name_str.as_ref()) || path == root.join("assets/attachments") {
                continue;
            }
            walk_files(root, &path, out);
        } else if kind.is_file() {
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            let rel = path
                .strip_prefix(root)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            if rel.is_empty() {
                continue;
            }
            let hash = if meta.len() <= 16 * 1024 * 1024 {
                hash_file(&path).unwrap_or_else(|_| format!("size:{}", meta.len()))
            } else {
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis())
                    .unwrap_or(0);
                format!("large:{}:{}", meta.len(), mtime)
            };
            out.insert(rel, (hash, meta.len()));
        }
    }
}

fn hash_file(path: &Path) -> AppResult<String> {
    let bytes = fs::read(path)?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok(hex::encode(hasher.finalize()))
}

pub fn diff_hashes(
    before: &BTreeMap<String, (String, u64)>,
    after: &BTreeMap<String, (String, u64)>,
) -> Vec<String> {
    let mut changed = Vec::new();
    for (k, (h_after, _)) in after {
        match before.get(k) {
            None => changed.push(k.clone()),
            Some((h_before, _)) if h_before != h_after => changed.push(k.clone()),
            _ => {}
        }
    }
    for k in before.keys() {
        if !after.contains_key(k) {
            changed.push(format!("deleted:{k}"));
        }
    }
    changed
}

pub fn create_project_snapshot(
    db: &Database,
    snapshots_root: &Path,
    project_id: &str,
    project_root: &Path,
    reason: &str,
) -> AppResult<ProjectSnapshot> {
    let snap_id = uuid::Uuid::new_v4().to_string();
    let snap_dir = snapshots_root.join(project_id).join(&snap_id);
    fs::create_dir_all(&snap_dir)?;

    let hashes = compute_source_hashes(project_root);
    let mut digests = Vec::new();

    for (rel, (sha, size)) in &hashes {
        digests.push(FileDigest {
            rel_path: rel.clone(),
            sha256: sha.clone(),
            size: *size,
        });
        if *size <= MAX_SNAPSHOT_FILE_BYTES && is_text_or_config(Path::new(rel)) {
            let src = project_root.join(rel);
            let dst = snap_dir.join(rel);
            if let Some(parent) = dst.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::copy(src, dst);
        }
    }

    let manifest_json = serde_json::to_string(&FileManifest { files: digests })?;
    let snap = ProjectSnapshot {
        id: snap_id,
        project_id: project_id.to_string(),
        reason: reason.to_string(),
        file_count: hashes.len(),
        snapshot_dir: snap_dir.to_string_lossy().into_owned(),
        created_at: Utc::now().to_rfc3339(),
    };
    db.insert_snapshot(&snap, &manifest_json)?;
    Ok(snap)
}

pub fn restore_project_snapshot(snapshot_dir: &Path, project_root: &Path) -> AppResult<usize> {
    let mut restored = 0usize;
    copy_dir_recursive(snapshot_dir, snapshot_dir, project_root, &mut restored)?;
    Ok(restored)
}

fn copy_dir_recursive(
    base: &Path,
    cur: &Path,
    target_root: &Path,
    count: &mut usize,
) -> AppResult<()> {
    for entry in fs::read_dir(cur)?.flatten() {
        let p = entry.path();
        let rel = p.strip_prefix(base).unwrap_or(&p);
        let dst = target_root.join(rel);
        if p.is_dir() {
            fs::create_dir_all(&dst)?;
            copy_dir_recursive(base, &p, target_root, count)?;
        } else if p.is_file() {
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&p, &dst)?;
            *count += 1;
        }
    }
    Ok(())
}

fn is_text_or_config(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "html"
            | "htm"
            | "css"
            | "js"
            | "mjs"
            | "cjs"
            | "ts"
            | "tsx"
            | "jsx"
            | "json"
            | "md"
            | "txt"
            | "yaml"
            | "yml"
            | "toml"
            | "svg"
            | "rs"
    )
}

pub fn copy_project_tree(src: &Path, dst: &Path) -> AppResult<()> {
    fs::create_dir_all(dst)?;
    copy_tree_filtered(src, src, dst)
}

fn copy_tree_filtered(base: &Path, cur: &Path, dst_base: &Path) -> AppResult<()> {
    for entry in fs::read_dir(cur)?.flatten() {
        let p = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if p.is_dir() {
            if IGNORED_DIRS.contains(&name_str.as_ref()) {
                continue;
            }
            let rel = p.strip_prefix(base).unwrap_or(&p);
            let target: PathBuf = dst_base.join(rel);
            fs::create_dir_all(&target)?;
            copy_tree_filtered(base, &p, dst_base)?;
        } else if p.is_file() {
            let rel = p.strip_prefix(base).unwrap_or(&p);
            let target: PathBuf = dst_base.join(rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&p, &target)?;
        }
    }
    Ok(())
}
