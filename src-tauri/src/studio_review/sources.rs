//! Source revision snapshots, source diffs/restore and render-artifact registration for
//! HyperFrames / RAEA projects. Snapshots include only lightweight text/source files
//! (media binaries, node_modules, build outputs and Git metadata are never duplicated).
use super::{
    now_iso, studio_root_from_db, StudioRenderArtifact, StudioSourceRevision,
};
use crate::db::models::RenderJobRecord;
use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::paths::validate_clean_subpath;
use crate::video_editor::review::observe::{file_sha256, sha256_hex};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

const MAX_SOURCE_FILE_BYTES: u64 = 1024 * 1024;
const MAX_SOURCE_TOTAL_BYTES: u64 = 8 * 1024 * 1024;
const MAX_SOURCE_FILES: usize = 600;

const SKIP_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    "out",
    "dist",
    "renders",
    "artifacts",
    "review",
    ".raea",
    ".hyperframes",
    "target",
    "__pycache__",
    ".framebridge",
    ".next",
    ".cache",
    ".turbo",
    "coverage",
];

const SOURCE_EXTENSIONS: &[&str] = &[
    "html", "htm", "css", "scss", "js", "mjs", "cjs", "jsx", "ts", "tsx", "json", "md",
    "txt", "yaml", "yml", "toml", "svg", "xml", "srt", "vtt", "ass", "sh", "py", "cube",
    "csv",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceFileEntry {
    pub path: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceChange {
    pub path: String,
    /// "added" | "modified" | "deleted" | "unchanged"
    pub change: String,
    pub before_sha256: Option<String>,
    pub after_sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SourceDiffResult {
    pub from_revision: String,
    pub to_revision: String,
    pub changed_files: Vec<SourceChange>,
    pub diff: String,
    pub truncated: bool,
}

fn extension_allowed(ext: &str) -> bool {
    SOURCE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
}

fn normalized_rel(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let mut parts = Vec::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(s) => parts.push(s.to_string_lossy().into_owned()),
            _ => return None,
        }
    }
    Some(parts.join("/"))
}

fn walk_source_files(
    root: &Path,
    dir: &Path,
    out: &mut Vec<(String, PathBuf)>,
    total_bytes: &mut u64,
) -> AppResult<()> {
    if out.len() >= MAX_SOURCE_FILES {
        return Ok(());
    }
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return Ok(()),
    };
    let mut items: Vec<_> = entries.flatten().collect();
    items.sort_by_key(|e| e.file_name());
    for entry in items {
        if out.len() >= MAX_SOURCE_FILES {
            break;
        }
        let p = entry.path();
        let Ok(meta) = fs::symlink_metadata(&p) else { continue };
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if meta.is_dir() {
            if name.starts_with('.') || SKIP_DIRS.contains(&name.as_str()) || p == root.join("assets/attachments") {
                continue;
            }
            walk_source_files(root, &p, out, total_bytes)?;
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        if meta.len() > MAX_SOURCE_FILE_BYTES || *total_bytes + meta.len() > MAX_SOURCE_TOTAL_BYTES {
            continue;
        }
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !extension_allowed(ext) {
            continue;
        }
        if name.contains(".min.") && meta.len() > 256 * 1024 {
            continue;
        }
        let Some(rel) = normalized_rel(root, &p) else { continue };
        // Only include UTF-8 text files (skip binary content in text extensions).
        let Ok(bytes) = fs::read(&p) else { continue };
        if bytes.contains(&0) || std::str::from_utf8(&bytes).is_err() {
            continue;
        }
        *total_bytes += meta.len();
        out.push((rel, p));
    }
    Ok(())
}

/// Computes the canonical source digest over all tracked text/source files.
pub fn compute_source_digest(root: &Path) -> AppResult<(String, Vec<SourceFileEntry>)> {
    let canon = fs::canonicalize(root)
        .map_err(|e| AppError::InvalidPath(format!("Cannot resolve project root: {e}")))?;
    let mut files = Vec::new();
    let mut total = 0u64;
    walk_source_files(&canon, &canon, &mut files, &mut total)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hasher_input = Vec::new();
    let mut entries = Vec::with_capacity(files.len());
    for (rel, path) in &files {
        let bytes = fs::read(path)?;
        let sha = sha256_hex(&bytes);
        hasher_input.extend_from_slice(rel.as_bytes());
        hasher_input.push(0);
        hasher_input.extend_from_slice(sha.as_bytes());
        hasher_input.push(b'\n');
        entries.push(SourceFileEntry { path: rel.clone(), sha256: sha, size: bytes.len() as u64 });
    }
    Ok((sha256_hex(&hasher_input), entries))
}

fn revision_from_value(raw: Value) -> AppResult<StudioSourceRevision> {
    serde_json::from_value(raw).map_err(AppError::from)
}

fn artifact_from_value(raw: Value) -> AppResult<StudioRenderArtifact> {
    serde_json::from_value(raw).map_err(AppError::from)
}

pub fn latest_source_revision(db: &Database, project_id: &str) -> AppResult<Option<StudioSourceRevision>> {
    let list = db.studio_list_source_revisions(project_id)?;
    match list.into_iter().next() {
        Some(raw) => Ok(Some(revision_from_value(raw)?)),
        None => Ok(None),
    }
}

pub fn get_source_revision(db: &Database, id: &str) -> AppResult<StudioSourceRevision> {
    let raw = db
        .studio_get_source_revision(id)?
        .ok_or_else(|| AppError::NotFound(format!("Source revision '{id}' not found")))?;
    revision_from_value(raw)
}

pub fn snapshot_dir_of(rev: &StudioSourceRevision) -> AppResult<PathBuf> {
    rev.manifest
        .get("snapshotDir")
        .and_then(|v| v.as_str())
        .map(PathBuf::from)
        .ok_or_else(|| AppError::Internal("Source revision manifest is missing snapshotDir".into()))
}

fn manifest_files(rev: &StudioSourceRevision) -> Vec<SourceFileEntry> {
    rev.manifest
        .get("files")
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

fn create_revision_at(
    db: &Database,
    store_root: &Path,
    project_id: &str,
    root: &Path,
    label: &str,
    parent_id: Option<String>,
    reuse_existing: bool,
) -> AppResult<StudioSourceRevision> {
    let (digest, entries) = compute_source_digest(root)?;
    if reuse_existing {
        if let Some(raw) = db.studio_find_revision_by_digest(project_id, &digest)? {
            let existing = revision_from_value(raw)?;
            let snap = snapshot_dir_of(&existing)?;
            if snap.is_dir() {
                return Ok(existing);
            }
        }
    }
    let id = super::new_id("srev");
    let revision_dir = store_root
        .join("projects")
        .join(validate_clean_subpath(project_id)?)
        .join("revisions")
        .join(&id);
    let snapshot_dir = revision_dir.join("source");
    fs::create_dir_all(&snapshot_dir)?;
    let canon_root = fs::canonicalize(root)?;
    for entry in &entries {
        let src = canon_root.join(&entry.path);
        // Double-check containment after join (no traversal).
        let rel = validate_clean_subpath(&entry.path)?;
        let dst = snapshot_dir.join(&rel);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(&src, &dst)?;
    }
    let manifest = json!({
        "snapshotDir": snapshot_dir.to_string_lossy(),
        "scope": "source text/config files only (media binaries, node_modules, build outputs, .git excluded)",
        "files": entries,
        "fileCount": entries.len(),
        "totalBytes": entries.iter().map(|e| e.size).sum::<u64>(),
    });
    let manifest_str = serde_json::to_string(&manifest)?;
    let created_at = now_iso();
    db.studio_insert_source_revision(
        &id,
        project_id,
        parent_id.as_deref(),
        label,
        &digest,
        &manifest_str,
        &created_at,
    )?;
    Ok(StudioSourceRevision {
        id,
        project_id: project_id.to_string(),
        parent_id,
        label: label.to_string(),
        source_digest: digest,
        manifest,
        created_at,
    })
}

/// Creates a lightweight source checkpoint (or reuses the existing revision for the same digest).
pub fn create_source_checkpoint(
    db: &Database,
    store_root: &Path,
    project_id: &str,
    label: &str,
    force_new: bool,
) -> AppResult<StudioSourceRevision> {
    let project = super::studio_project(db, project_id)?;
    let root = fs::canonicalize(&project.root_path)?;
    let parent_id = latest_source_revision(db, project_id)?.map(|r| r.id);
    create_revision_at(db, store_root, project_id, &root, label, parent_id, !force_new)
}

/// Called by RenderManager when a render starts; registers the artifact and associates it
/// with a snapshot of the exact source revision.
pub fn register_render_start(
    db: &Database,
    project_id: &str,
    engine_id: &str,
    quality: &str,
    job_id: &str,
    root: &Path,
) -> AppResult<()> {
    let Ok(project) = super::studio_project(db, project_id) else {
        return Ok(());
    };
    if project.engine_id != engine_id && engine_id != project.engine_id {
        // Still register using the project's canonical engine id for consistency.
    }
    let store_root = studio_root_from_db(db);
    let revision = create_source_checkpoint(
        db,
        &store_root,
        project_id,
        &format!("Before {quality} render ({job_id:.8})"),
        false,
    )?;
    let now = now_iso();
    db.studio_upsert_artifact(
        job_id,
        project_id,
        engine_id,
        quality,
        Some(job_id),
        None,
        Some(&revision.id),
        &revision.source_digest,
        "running",
        &now,
        None,
    )?;
    let _ = root;
    Ok(())
}

/// Called by RenderManager whenever a render job status changes.
pub fn update_render_artifact_status(db: &Database, job: &RenderJobRecord) -> AppResult<()> {
    db.studio_update_artifact_status(
        &job.id,
        &job.status,
        job.output_path.as_deref(),
        job.error.as_deref(),
        job.finished_at.as_deref(),
    )
}

pub fn get_artifact(db: &Database, id: &str) -> AppResult<StudioRenderArtifact> {
    let raw = db
        .studio_get_artifact(id)?
        .ok_or_else(|| AppError::NotFound(format!("Render artifact '{id}' not found")))?;
    artifact_from_value(raw)
}

/// Computes a unified source diff between two recorded source revisions.
pub fn source_diff(
    db: &Database,
    project_id: &str,
    from_revision_id: &str,
    to_revision_id: &str,
) -> AppResult<SourceDiffResult> {
    let from = get_source_revision(db, from_revision_id)?;
    let to = get_source_revision(db, to_revision_id)?;
    if from.project_id != project_id || to.project_id != project_id {
        return Err(AppError::PermissionDenied(
            "Source revisions belong to a different project".into(),
        ));
    }
    let from_files: BTreeMap<String, SourceFileEntry> = manifest_files(&from)
        .into_iter()
        .map(|e| (e.path.clone(), e))
        .collect();
    let to_files: BTreeMap<String, SourceFileEntry> = manifest_files(&to)
        .into_iter()
        .map(|e| (e.path.clone(), e))
        .collect();
    let mut paths: Vec<String> = from_files
        .keys()
        .chain(to_files.keys())
        .cloned()
        .collect();
    paths.sort();
    paths.dedup();
    let from_dir = snapshot_dir_of(&from)?;
    let to_dir = snapshot_dir_of(&to)?;
    let mut changes = Vec::new();
    let mut diff = String::new();
    let mut truncated = false;
    let git = crate::paths::resolve_executable("git");
    for path in paths {
        let before = from_files.get(&path);
        let after = to_files.get(&path);
        match (before, after) {
            (Some(b), Some(a)) if b.sha256 == a.sha256 => continue,
            (Some(b), Some(a)) => {
                changes.push(SourceChange {
                    path: path.clone(),
                    change: "modified".into(),
                    before_sha256: Some(b.sha256.clone()),
                    after_sha256: Some(a.sha256.clone()),
                });
                let old_p = from_dir.join(&path);
                let new_p = to_dir.join(&path);
                append_file_diff(git.as_deref(), &old_p, &new_p, &path, &mut diff, &mut truncated)?;
            }
            (Some(b), None) => {
                changes.push(SourceChange {
                    path: path.clone(),
                    change: "deleted".into(),
                    before_sha256: Some(b.sha256.clone()),
                    after_sha256: None,
                });
                let old_p = from_dir.join(&path);
                append_file_diff(git.as_deref(), &old_p, Path::new("/dev/null"), &path, &mut diff, &mut truncated)?;
            }
            (None, Some(a)) => {
                changes.push(SourceChange {
                    path: path.clone(),
                    change: "added".into(),
                    before_sha256: None,
                    after_sha256: Some(a.sha256.clone()),
                });
                let new_p = to_dir.join(&path);
                append_file_diff(git.as_deref(), Path::new("/dev/null"), &new_p, &path, &mut diff, &mut truncated)?;
            }
            (None, None) => {}
        }
        if diff.len() > 200 * 1024 {
            truncated = true;
            diff.truncate(200 * 1024);
            break;
        }
    }
    Ok(SourceDiffResult {
        from_revision: from_revision_id.to_string(),
        to_revision: to_revision_id.to_string(),
        changed_files: changes,
        diff,
        truncated,
    })
}

fn append_file_diff(
    git: Option<&Path>,
    old: &Path,
    new: &Path,
    rel: &str,
    out: &mut String,
    truncated: &mut bool,
) -> AppResult<()> {
    if *truncated {
        return Ok(());
    }
    if let Some(git_bin) = git {
        let output = std::process::Command::new(git_bin)
            .args(["diff", "--no-index", "--text", "--unified=3", "--"])
            .arg(old)
            .arg(new)
            .stdin(std::process::Stdio::null())
            .output();
        if let Ok(out_cmd) = output {
            let text = String::from_utf8_lossy(&out_cmd.stdout).into_owned();
            if !text.trim().is_empty() {
                // Rewrite snapshot path headers to stable project-relative a/ b/ paths.
                let old_s = old.to_string_lossy().into_owned();
                let new_s = new.to_string_lossy().into_owned();
                let cleaned = text
                    .replace(&format!("a{old_s}"), &format!("a/{rel}"))
                    .replace(&format!("b{new_s}"), &format!("b/{rel}"))
                    .replace(&old_s, &format!("a/{rel}"))
                    .replace(&new_s, &format!("b/{rel}"));
                out.push_str(&cleaned);
                if !out.ends_with('\n') {
                    out.push('\n');
                }
                return Ok(());
            }
        }
    }
    // Fallback: describe the file change with hash/size evidence (no fabricated line diff).
    let old_meta = fs::metadata(old).ok();
    let new_meta = fs::metadata(new).ok();
    out.push_str(&format!(
        "--- a/{rel}\n+++ b/{rel}\n# file content changed ({} -> {} bytes)\n",
        old_meta.map(|m| m.len()).unwrap_or(0),
        new_meta.map(|m| m.len()).unwrap_or(0)
    ));
    Ok(())
}

/// Restores a recorded source revision into the project directory. Refuses when the
/// working tree contains manual edits that do not match the latest recorded revision.
pub fn restore_source_revision(
    db: &Database,
    store_root: &Path,
    project_id: &str,
    target_revision_id: &str,
    label: &str,
) -> AppResult<StudioSourceRevision> {
    let project = super::studio_project(db, project_id)?;
    let root = fs::canonicalize(&project.root_path)?;
    let target = get_source_revision(db, target_revision_id)?;
    if target.project_id != project_id {
        return Err(AppError::PermissionDenied(
            "Target source revision belongs to a different project".into(),
        ));
    }
    let (current_digest, _) = compute_source_digest(&root)?;
    let latest = latest_source_revision(db, project_id)?;
    if let Some(latest) = &latest {
        if current_digest != latest.source_digest && current_digest != target.source_digest {
            return Err(AppError::Conflict(format!(
                "SOURCE_CONFLICT: project files were edited after revision {} (current digest {}, latest recorded {}). Refusing to overwrite newer manual edits.",
                latest.id,
                &current_digest[..12],
                &latest.source_digest[..12]
            )));
        }
    }
    if current_digest == target.source_digest {
        return Ok(target);
    }
    let target_dir = snapshot_dir_of(&target)?;
    let target_files = manifest_files(&target);
    let latest_files = latest
        .as_ref()
        .map(manifest_files)
        .unwrap_or_default();
    // Remove source files that were added by later revisions (tracked only in latest snapshot).
    let target_set: std::collections::BTreeSet<&str> = target_files.iter().map(|e| e.path.as_str()).collect();
    for entry in &latest_files {
        if !target_set.contains(entry.path.as_str()) {
            let rel = validate_clean_subpath(&entry.path)?;
            let p = root.join(&rel);
            if p.is_file() && fs::canonicalize(&p)?.starts_with(&root) {
                fs::remove_file(&p)?;
            }
        }
    }
    // Restore all files from the target snapshot (source text files only).
    for entry in &target_files {
        let rel = validate_clean_subpath(&entry.path)?;
        let src = target_dir.join(&rel);
        let dst = root.join(&rel);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
            if !fs::canonicalize(parent)?.starts_with(&root) && parent.exists() {
                return Err(AppError::PermissionDenied(
                    "Restore destination resolves outside the project".into(),
                ));
            }
        }
        let tmp = dst.with_extension("framebridge-restore.tmp");
        fs::copy(&src, &tmp)?;
        fs::rename(&tmp, &dst)?;
    }
    let (restored_digest, _) = compute_source_digest(&root)?;
    if restored_digest != target.source_digest {
        return Err(AppError::Internal(format!(
            "Restore verification failed: expected digest {}, got {}",
            &target.source_digest[..12],
            &restored_digest[..12]
        )));
    }
    // Record the restore as a new linear revision so future conflict checks compare cleanly.
    let restored = create_revision_at(
        db,
        store_root,
        project_id,
        &root,
        label,
        Some(target_revision_id.to_string()),
        false,
    )?;
    Ok(restored)
}

/// Current working-tree state summarized for UI/diagnostics.
pub fn describe_working_source(db: &Database, project_id: &str) -> AppResult<Value> {
    let project = super::studio_project(db, project_id)?;
    let root = fs::canonicalize(&project.root_path)?;
    let (digest, files) = compute_source_digest(&root)?;
    let latest = latest_source_revision(db, project_id)?;
    Ok(json!({
        "projectId": project_id,
        "sourceDigest": digest,
        "fileCount": files.len(),
        "totalBytes": files.iter().map(|f| f.size).sum::<u64>(),
        "latestRevisionId": latest.as_ref().map(|r| r.id.clone()),
        "latestRevisionDigest": latest.as_ref().map(|r| r.source_digest.clone()),
        "matchesLatest": latest.as_ref().is_some_and(|r| r.source_digest == digest),
        "files": files,
    }))
}

#[allow(dead_code)]
pub fn file_digest(path: &Path) -> AppResult<String> {
    file_sha256(path)
}
