//! Cross-platform portable project bundle export/import (`.fbportable`).
//!
//! Exports only user project source/assets, script docs, and non-secret voiceover
//! preferences. Strictly excludes credentials, `.env*`, keys, symlinks, executables,
//! OS-specific runtimes, `node_modules`, AI models, Python venvs, and caches.
use crate::db::models::{Project, ProjectVoiceoverSettings, ScriptDoc};
use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::paths::{slugify_name, validate_existing_dir};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub const PORTABLE_FORMAT: &str = "framebridge-portable-project";
pub const PORTABLE_SCHEMA_VERSION: u32 = 1;
const MAX_PORTABLE_FILE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_PORTABLE_FILES: usize = 4096;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableFileEntry {
    /// Forward-slash relative path for OS interoperability.
    pub rel_path: String,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableProjectMeta {
    pub name: String,
    pub engine_id: String,
    pub template_id: Option<String>,
    pub selected_skills: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableManifest {
    pub format: String,
    pub schema_version: u32,
    pub source_os: String,
    pub exported_at: String,
    pub project: PortableProjectMeta,
    pub script_doc: Option<ScriptDoc>,
    pub voiceover_settings: Option<ProjectVoiceoverSettings>,
    pub excluded_categories: Vec<String>,
    pub files: Vec<PortableFileEntry>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableExportResult {
    pub bundle_path: String,
    pub file_count: usize,
    pub total_bytes: u64,
    pub excluded_count: usize,
}

fn should_exclude_dir(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        ".git" | "node_modules" | ".hyperframes" | ".venv" | "venv" | "__pycache__" | ".cache"
    )
}

fn should_exclude_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with(".env")
        || lower.contains("secret")
        || lower.contains("credential")
        || lower.ends_with(".key")
        || lower.ends_with(".pem")
        || lower.ends_with(".pfx")
        || lower.ends_with(".p12")
        || lower.ends_with(".tmp")
}

fn sha256_file(path: &Path) -> AppResult<(u64, String)> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > MAX_PORTABLE_FILE_BYTES {
            return Err(AppError::Validation(format!(
                "Project file '{}' exceeds portable bundle limit ({} MiB)",
                path.display(),
                MAX_PORTABLE_FILE_BYTES / (1024 * 1024)
            )));
        }
        hasher.update(&buf[..n]);
    }
    Ok((total, hex::encode(hasher.finalize())))
}

fn validate_posix_rel_path(rel: &str) -> AppResult<PathBuf> {
    if rel.is_empty() || rel.contains('\0') || rel.starts_with('/') || rel.starts_with('\\') {
        return Err(AppError::InvalidPath(format!(
            "Unsafe portable relative path: '{rel}'"
        )));
    }
    if rel.len() >= 2 && rel.as_bytes()[0].is_ascii_alphabetic() && rel.as_bytes()[1] == b':' {
        return Err(AppError::InvalidPath(format!(
            "Drive prefix disallowed in portable path: '{rel}'"
        )));
    }
    let mut out = PathBuf::new();
    for part in rel.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.contains('\\') {
            return Err(AppError::InvalidPath(format!(
                "Path traversal segment disallowed in portable bundle: '{rel}'"
            )));
        }
        let candidate = Path::new(part);
        let mut comps = candidate.components();
        match (comps.next(), comps.next()) {
            (Some(Component::Normal(seg)), None) => out.push(seg),
            _ => {
                return Err(AppError::InvalidPath(format!(
                    "Invalid portable path segment '{part}' in '{rel}'"
                )));
            }
        }
    }
    Ok(out)
}

fn collect_and_copy(
    root: &Path,
    current: &Path,
    files_dst: &Path,
    entries: &mut Vec<PortableFileEntry>,
    excluded_count: &mut usize,
    total_bytes: &mut u64,
) -> AppResult<()> {
    for item in fs::read_dir(current)? {
        let item = item?;
        let path = item.path();
        let meta = fs::symlink_metadata(&path)?;
        if crate::platform::is_link_or_reparse(&meta) {
            *excluded_count += 1;
            continue;
        }
        let file_name = item.file_name().to_string_lossy().into_owned();
        if meta.is_dir() {
            if should_exclude_dir(&file_name) {
                *excluded_count += 1;
                continue;
            }
            collect_and_copy(root, &path, files_dst, entries, excluded_count, total_bytes)?;
        } else if meta.is_file() {
            if should_exclude_file(&file_name) {
                *excluded_count += 1;
                continue;
            }
            if entries.len() >= MAX_PORTABLE_FILES {
                return Err(AppError::Validation(format!(
                    "Portable export exceeded maximum file limit ({MAX_PORTABLE_FILES})"
                )));
            }
            let rel = path
                .strip_prefix(root)
                .map_err(|_| AppError::Internal("Failed to compute relative path".into()))?;
            let posix_rel = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            validate_posix_rel_path(&posix_rel)?;
            let dst = files_dst.join(rel);
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent)?;
            }
            let (size_bytes, sha256) = sha256_file(&path)?;
            fs::copy(&path, &dst)?;
            *total_bytes = total_bytes.saturating_add(size_bytes);
            entries.push(PortableFileEntry {
                rel_path: posix_rel,
                size_bytes,
                sha256,
            });
        }
    }
    Ok(())
}

pub fn export_portable_project(
    db: &Database,
    project_id: &str,
    dest_dir: &Path,
) -> AppResult<PortableExportResult> {
    let project = db
        .get_project(project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let root = validate_existing_dir(Path::new(&project.root_path))?;
    fs::create_dir_all(dest_dir)?;
    let canon_dest = fs::canonicalize(dest_dir)?;
    if canon_dest == root || canon_dest.starts_with(&root) {
        return Err(AppError::Validation(
            "Export destination cannot be inside the project directory".into(),
        ));
    }

    let slug = slugify_name(&project.name);
    let mut bundle_dir = canon_dest.join(format!("{slug}.fbportable"));
    if bundle_dir.exists() {
        bundle_dir = canon_dest.join(format!(
            "{slug}-{}.fbportable",
            &uuid::Uuid::new_v4().to_string()[..8]
        ));
    }
    let stage_dir = canon_dest.join(format!(".{slug}-{}.tmp", uuid::Uuid::new_v4()));
    let files_dir = stage_dir.join("files");
    fs::create_dir_all(&files_dir)?;

    let mut entries = Vec::new();
    let mut excluded_count = 0usize;
    let mut total_bytes = 0u64;
    let copy_res = collect_and_copy(
        &root,
        &root,
        &files_dir,
        &mut entries,
        &mut excluded_count,
        &mut total_bytes,
    );
    if let Err(err) = copy_res {
        let _ = fs::remove_dir_all(&stage_dir);
        return Err(err);
    }

    let mut script_doc = db.get_script_doc(project_id)?;
    if let Some(ref mut doc) = script_doc {
        doc.project_id.clear();
    }
    let mut voiceover_settings = db.get_project_voiceover_settings(project_id)?;
    if let Some(ref mut vo) = voiceover_settings {
        vo.project_id.clear();
        // Clear host-specific provider IDs? Keep portable hints; secrets are never stored in this struct.
    }

    let manifest = PortableManifest {
        format: PORTABLE_FORMAT.into(),
        schema_version: PORTABLE_SCHEMA_VERSION,
        source_os: std::env::consts::OS.into(),
        exported_at: Utc::now().to_rfc3339(),
        project: PortableProjectMeta {
            name: project.name,
            engine_id: project.engine_id,
            template_id: project.template_id,
            selected_skills: project.selected_skills,
        },
        script_doc,
        voiceover_settings,
        excluded_categories: vec![
            "credentials".into(),
            "executables".into(),
            "os_runtimes".into(),
            "models".into(),
            "venvs".into(),
            "caches".into(),
        ],
        files: entries,
    };

    if let Err(err) = fs::write(
        stage_dir.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest)?,
    ) {
        let _ = fs::remove_dir_all(&stage_dir);
        return Err(err.into());
    }

    if let Err(err) = fs::rename(&stage_dir, &bundle_dir) {
        let _ = fs::remove_dir_all(&stage_dir);
        return Err(err.into());
    }

    Ok(PortableExportResult {
        bundle_path: bundle_dir.to_string_lossy().into_owned(),
        file_count: manifest.files.len(),
        total_bytes,
        excluded_count,
    })
}

pub fn import_portable_project(
    db: &Database,
    default_projects_dir: &Path,
    bundle_dir: &Path,
    target_parent_dir: Option<&Path>,
) -> AppResult<Project> {
    let canon_bundle = validate_existing_dir(bundle_dir)?;
    let manifest_path = canon_bundle.join("manifest.json");
    let raw = fs::read_to_string(&manifest_path)
        .map_err(|e| AppError::InvalidPath(format!("Missing manifest.json in portable bundle: {e}")))?;
    let manifest: PortableManifest = serde_json::from_str(&raw)?;
    if manifest.format != PORTABLE_FORMAT || manifest.schema_version != PORTABLE_SCHEMA_VERSION {
        return Err(AppError::Validation(format!(
            "Unsupported portable bundle format/version: {} v{}",
            manifest.format, manifest.schema_version
        )));
    }
    if manifest.files.len() > MAX_PORTABLE_FILES {
        return Err(AppError::Validation("Portable bundle has too many files".into()));
    }

    let files_root = canon_bundle.join("files");
    let canon_files = validate_existing_dir(&files_root)?;

    let parent = match target_parent_dir {
        Some(p) => {
            fs::create_dir_all(p)?;
            validate_existing_dir(p)?
        }
        None => {
            fs::create_dir_all(default_projects_dir)?;
            validate_existing_dir(default_projects_dir)?
        }
    };

    let slug = slugify_name(&manifest.project.name);
    let mut target_dir = parent.join(&slug);
    if target_dir.exists() {
        target_dir = parent.join(format!("{slug}-{}", &uuid::Uuid::new_v4().to_string()[..8]));
    }
    fs::create_dir_all(&target_dir)?;

    let copy_result: AppResult<()> = (|| {
        for entry in &manifest.files {
            if should_exclude_file(
                Path::new(&entry.rel_path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(""),
            ) {
                continue;
            }
            let rel = validate_posix_rel_path(&entry.rel_path)?;
            let src = canon_files.join(&rel);
            let meta = fs::symlink_metadata(&src)?;
            if crate::platform::is_link_or_reparse(&meta) || !meta.is_file() {
                return Err(AppError::PermissionDenied(format!(
                    "Refusing to import non-regular or symlinked file '{}'",
                    entry.rel_path
                )));
            }
            let canon_src = fs::canonicalize(&src)?;
            if !canon_src.starts_with(&canon_files) {
                return Err(AppError::PermissionDenied(format!(
                    "Portable file escapes bundle root: '{}'",
                    entry.rel_path
                )));
            }
            let (actual_size, actual_hash) = sha256_file(&canon_src)?;
            if actual_size != entry.size_bytes || !actual_hash.eq_ignore_ascii_case(&entry.sha256) {
                return Err(AppError::Validation(format!(
                    "Checksum mismatch for portable file '{}'",
                    entry.rel_path
                )));
            }
            let dst = target_dir.join(&rel);
            if let Some(p) = dst.parent() {
                fs::create_dir_all(p)?;
            }
            fs::copy(&canon_src, &dst)?;
        }
        Ok(())
    })();
    if let Err(err) = copy_result {
        let _ = fs::remove_dir_all(&target_dir);
        return Err(err);
    }

    let now = Utc::now().to_rfc3339();
    let project_id = uuid::Uuid::new_v4().to_string();
    let project = Project {
        id: project_id.clone(),
        name: manifest.project.name,
        root_path: fs::canonicalize(&target_dir)?.to_string_lossy().into_owned(),
        engine_id: manifest.project.engine_id,
        agent_profile_id: None,
        model_id: None,
        selected_skills: manifest.project.selected_skills,
        archived: false,
        template_id: manifest.project.template_id,
        created_at: now.clone(),
        updated_at: now.clone(),
        last_opened_at: now.clone(),
    };

    if let Err(err) = db.insert_project(&project) {
        let _ = fs::remove_dir_all(&target_dir);
        return Err(err);
    }
    if let Some(mut doc) = manifest.script_doc {
        doc.id = uuid::Uuid::new_v4().to_string();
        doc.project_id = project_id.clone();
        doc.updated_at = now.clone();
        let _ = db.upsert_script_doc(&doc);
    }
    if let Some(mut vo) = manifest.voiceover_settings {
        vo.project_id = project_id;
        vo.updated_at = now;
        let _ = db.save_project_voiceover_settings(&vo);
    }
    Ok(project)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::AppPaths;

    #[test]
    fn portable_round_trip_excludes_secrets_and_preserves_unicode() {
        let base = std::env::temp_dir().join(format!("fb_port_{}", uuid::Uuid::new_v4()));
        let paths = AppPaths::from_roots(base.join("data"), base.join("config")).unwrap();
        let db = Database::open(&paths).unwrap();
        let src_dir = paths.projects_dir.join("du-an-viet");
        fs::create_dir_all(src_dir.join("assets")).unwrap();
        fs::write(src_dir.join("index.html"), "<html>ok</html>").unwrap();
        fs::write(src_dir.join("assets/Lời chào việt.txt"), "Xin chào").unwrap();
        fs::write(src_dir.join(".env"), "API_KEY=should-never-export").unwrap();
        fs::write(src_dir.join("client.key"), "PRIVATE KEY").unwrap();
        fs::create_dir_all(src_dir.join("node_modules/pkg")).unwrap();
        fs::write(src_dir.join("node_modules/pkg/index.js"), "skip").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(src_dir.join("index.html"), src_dir.join("link.html")).unwrap();

        let now = Utc::now().to_rfc3339();
        let proj = Project {
            id: "p-export".into(),
            name: "Dự án Việt".into(),
            root_path: src_dir.to_string_lossy().into_owned(),
            engine_id: "hyperframes".into(),
            agent_profile_id: Some("secret-profile".into()),
            model_id: Some("some-model".into()),
            selected_skills: vec!["hyperframes".into()],
            archived: false,
            template_id: Some("vertical-short-hyperframes".into()),
            created_at: now.clone(),
            updated_at: now.clone(),
            last_opened_at: now.clone(),
        };
        db.insert_project(&proj).unwrap();
        db.upsert_script_doc(&ScriptDoc {
            id: "s1".into(),
            project_id: "p-export".into(),
            title: "Kịch bản thử".into(),
            language: "vi".into(),
            idea: "Ý tưởng".into(),
            script_text: "Nội dung tiếng Việt".into(),
            scenes: vec![],
            storyboard: vec![],
            notes: "".into(),
            production: Default::default(),
            updated_at: now.clone(),
        })
        .unwrap();

        let out_dir = base.join("exports");
        let exp = export_portable_project(&db, "p-export", &out_dir).unwrap();
        assert_eq!(exp.file_count, 2);
        assert!(exp.excluded_count >= 3);
        let bundle = PathBuf::from(&exp.bundle_path);
        assert!(!bundle.join("files/.env").exists());
        assert!(!bundle.join("files/client.key").exists());
        assert!(!bundle.join("files/node_modules").exists());

        let imported =
            import_portable_project(&db, &paths.projects_dir, &bundle, Some(&base.join("reimp")))
                .unwrap();
        assert_eq!(imported.name, "Dự án Việt");
        assert!(imported.agent_profile_id.is_none());
        let imp_root = PathBuf::from(&imported.root_path);
        assert_eq!(
            fs::read_to_string(imp_root.join("assets/Lời chào việt.txt")).unwrap(),
            "Xin chào"
        );
        let imp_doc = db.get_script_doc(&imported.id).unwrap().unwrap();
        assert_eq!(imp_doc.title, "Kịch bản thử");

        // Tamper checksum and verify rejection
        fs::write(bundle.join("files/index.html"), "TAMPERED").unwrap();
        let err = import_portable_project(&db, &paths.projects_dir, &bundle, None).unwrap_err();
        assert!(matches!(err, AppError::Validation(_)));

        // Path traversal rejection
        let mut manifest: PortableManifest =
            serde_json::from_str(&fs::read_to_string(bundle.join("manifest.json")).unwrap())
                .unwrap();
        manifest.files = vec![PortableFileEntry {
            rel_path: "../evil.txt".into(),
            size_bytes: 1,
            sha256: "00".into(),
        }];
        fs::write(
            bundle.join("manifest.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        assert!(matches!(
            import_portable_project(&db, &paths.projects_dir, &bundle, None),
            Err(AppError::InvalidPath(_))
        ));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn rejects_windows_drive_and_traversal_in_portable_paths() {
        assert!(validate_posix_rel_path("../secret").is_err());
        assert!(validate_posix_rel_path("C:/Windows/System32").is_err());
        assert!(validate_posix_rel_path("/etc/passwd").is_err());
        assert!(validate_posix_rel_path(r"assets\clip.mp4").is_err());
        assert!(validate_posix_rel_path("assets/Lời chào.mp4").is_ok());
    }
}
