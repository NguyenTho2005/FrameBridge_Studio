use crate::error::{AppError, AppResult};
use crate::video_editor::security::{validate_plugin_entry_path, NlePaths};
use crate::video_editor::types::{NlePluginManifest, NlePluginRecord};
use chrono::Utc;
use std::fs;
use std::path::Path;

const ALLOWED_KINDS: &[&str] = &[
    "effect",
    "transition",
    "export_preset",
    "ai_provider",
    "template",
    "edit_operation",
];

const ALLOWED_PERMISSIONS: &[&str] = &[
    "read_timeline",
    "write_timeline",
    "read_media",
    "run_export",
    "network_opt_in",
];

pub fn validate_manifest(manifest: &NlePluginManifest, plugin_dir: &Path) -> Result<(), String> {
    if manifest.schema_version != 1 {
        return Err(format!("Unsupported plugin schemaVersion: {}", manifest.schema_version));
    }
    if manifest.id.trim().is_empty() || manifest.name.trim().is_empty() {
        return Err("Plugin id and name are required".into());
    }
    if !ALLOWED_KINDS.contains(&manifest.kind.as_str()) {
        return Err(format!("Unsupported plugin kind: {}", manifest.kind));
    }
    for perm in &manifest.permissions {
        if !ALLOWED_PERMISSIONS.contains(&perm.as_str()) {
            return Err(format!("Unauthorized plugin permission: {perm}"));
        }
    }
    validate_plugin_entry_path(plugin_dir, &manifest.entry)
        .map_err(|e| format!("Invalid plugin entry path: {e}"))?;
    Ok(())
}

pub fn install_plugin_from_dir(src_dir: &Path, paths: &NlePaths) -> AppResult<NlePluginRecord> {
    let manifest_path = src_dir.join("plugin.json");
    let raw = fs::read_to_string(&manifest_path)
        .map_err(|_| AppError::NotFound("plugin.json not found in selected folder".into()))?;
    let manifest: NlePluginManifest = serde_json::from_str(&raw)?;
    validate_manifest(&manifest, src_dir).map_err(AppError::PermissionDenied)?;

    let clean_id: String = manifest
        .id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    if clean_id.is_empty() {
        return Err(AppError::InvalidPath("Invalid plugin id".into()));
    }
    let install_dir = paths.plugins_dir.join(&clean_id);
    if install_dir.exists() {
        fs::remove_dir_all(&install_dir)?;
    }
    copy_dir_safe(src_dir, &install_dir)?;

    Ok(NlePluginRecord {
        id: clean_id,
        name: manifest.name.clone(),
        version: manifest.version.clone(),
        kind: manifest.kind.clone(),
        enabled: true,
        manifest,
        install_dir: install_dir.to_string_lossy().into_owned(),
        installed_at: Utc::now().to_rfc3339(),
    })
}

fn copy_dir_safe(src: &Path, dst: &Path) -> AppResult<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let p = entry.path();
        let meta = fs::symlink_metadata(&p)?;
        if meta.file_type().is_symlink() {
            continue; // Refuse symlinks inside plugin packages
        }
        let target = dst.join(entry.file_name());
        if p.is_dir() {
            copy_dir_safe(&p, &target)?;
        } else {
            fs::copy(&p, &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_plugin_manifest_and_blocks_traversal_and_unknown_permissions() {
        let tmp = std::env::temp_dir().join(format!("fb_plugin_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("def.json"), "{}").unwrap();

        let valid = NlePluginManifest {
            schema_version: 1,
            id: "org.fb.test".into(),
            name: "Test".into(),
            version: "1.0.0".into(),
            kind: "effect".into(),
            min_editor_version: "1.2.0".into(),
            permissions: vec!["read_timeline".into()],
            entry: "def.json".into(),
            description: "ok".into(),
        };
        assert!(validate_manifest(&valid, &tmp).is_ok());

        let mut bad_perm = valid.clone();
        bad_perm.permissions = vec!["root_shell".into()];
        assert!(validate_manifest(&bad_perm, &tmp).is_err());

        let mut bad_entry = valid;
        bad_entry.entry = "../../etc/passwd".into();
        assert!(validate_manifest(&bad_entry, &tmp).is_err());

        let _ = fs::remove_dir_all(&tmp);
    }
}
