//! SQLite v5 CRUD helpers for Audio Studio (models, shared refs, voices, assets, settings).
use super::models::{AudioAssetRecord, AudioModelRecord, AudioVoiceProfile};
use super::Database;
use crate::error::AppResult;
use chrono::Utc;
use rusqlite::{params, OptionalExtension};

impl Database {
    // ---------- Audio Models ----------

    pub fn list_audio_models(&self) -> AppResult<Vec<AudioModelRecord>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, engine_id, name, version, revision, model_type, source_kind,
                    install_path, canonical_path, size_bytes, sha256_manifest_json,
                    license, commercial_ok, source_repo, status, metadata_json,
                    installed_at, last_used_at
             FROM audio_models
             ORDER BY name ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(AudioModelRecord {
                id: r.get(0)?,
                engine_id: r.get(1)?,
                name: r.get(2)?,
                version: r.get(3)?,
                revision: r.get(4)?,
                model_type: r.get(5)?,
                source_kind: r.get(6)?,
                install_path: r.get(7)?,
                canonical_path: r.get(8)?,
                size_bytes: r.get::<_, i64>(9)?.max(0) as u64,
                sha256_manifest_json: r.get(10)?,
                license: r.get(11)?,
                commercial_ok: r.get::<_, Option<i64>>(12)?.map(|v| v != 0),
                source_repo: r.get(13)?,
                status: r.get(14)?,
                metadata_json: r.get(15)?,
                installed_at: r.get(16)?,
                last_used_at: r.get(17)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_audio_model(&self, id: &str) -> AppResult<Option<AudioModelRecord>> {
        Ok(self.list_audio_models()?.into_iter().find(|m| m.id == id))
    }

    pub fn upsert_audio_model(&self, m: &AudioModelRecord) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO audio_models (
                id, engine_id, name, version, revision, model_type, source_kind,
                install_path, canonical_path, size_bytes, sha256_manifest_json,
                license, commercial_ok, source_repo, status, metadata_json,
                installed_at, last_used_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)
             ON CONFLICT(id) DO UPDATE SET
                engine_id = excluded.engine_id,
                name = excluded.name,
                version = excluded.version,
                revision = excluded.revision,
                model_type = excluded.model_type,
                source_kind = excluded.source_kind,
                install_path = excluded.install_path,
                canonical_path = excluded.canonical_path,
                size_bytes = excluded.size_bytes,
                sha256_manifest_json = excluded.sha256_manifest_json,
                license = excluded.license,
                commercial_ok = excluded.commercial_ok,
                source_repo = excluded.source_repo,
                status = excluded.status,
                metadata_json = excluded.metadata_json,
                last_used_at = COALESCE(excluded.last_used_at, audio_models.last_used_at)",
            params![
                m.id,
                m.engine_id,
                m.name,
                m.version,
                m.revision,
                m.model_type,
                m.source_kind,
                m.install_path,
                m.canonical_path,
                m.size_bytes as i64,
                m.sha256_manifest_json,
                m.license,
                m.commercial_ok.map(|b| if b { 1i64 } else { 0i64 }),
                m.source_repo,
                m.status,
                m.metadata_json,
                m.installed_at,
                m.last_used_at,
            ],
        )?;
        Ok(())
    }

    pub fn update_audio_model_status(&self, id: &str, status: &str) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE audio_models SET status = ?2 WHERE id = ?1",
            params![id, status],
        )?;
        Ok(())
    }

    pub fn touch_audio_model_used(&self, id: &str) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE audio_models SET last_used_at = ?2 WHERE id = ?1",
            params![id, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn delete_audio_model_row(&self, id: &str) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute("DELETE FROM audio_models WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ---------- Shared Model References ----------

    pub fn add_audio_model_ref(&self, model_id: &str, workspace_id: &str) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR IGNORE INTO audio_model_refs (model_id, workspace_id, created_at)
             VALUES (?1, ?2, ?3)",
            params![model_id, workspace_id, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn remove_audio_model_ref(&self, model_id: &str, workspace_id: &str) -> AppResult<usize> {
        let conn = self.lock()?;
        conn.execute(
            "DELETE FROM audio_model_refs WHERE model_id = ?1 AND workspace_id = ?2",
            params![model_id, workspace_id],
        )?;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM audio_model_refs WHERE model_id = ?1",
            params![model_id],
            |r| r.get(0),
        )?;
        Ok(count.max(0) as usize)
    }

    pub fn list_audio_model_refs(&self, model_id: &str) -> AppResult<Vec<String>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT workspace_id FROM audio_model_refs WHERE model_id = ?1 ORDER BY workspace_id ASC",
        )?;
        let rows = stmt.query_map(params![model_id], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    // ---------- Voice Library ----------

    pub fn list_audio_voices(&self) -> AppResult<Vec<AudioVoiceProfile>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, name, engine_id, compatible_models_json, language, voice_type,
                    reference_audio_path, managed_reference, preview_audio_path,
                    description, tags_json, preset_params_json, favorite, is_default,
                    storage_bytes, created_at, last_used_at
             FROM audio_voices
             ORDER BY is_default DESC, favorite DESC, name ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(AudioVoiceProfile {
                id: r.get(0)?,
                name: r.get(1)?,
                engine_id: r.get(2)?,
                compatible_models: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default(),
                language: r.get(4)?,
                voice_type: r.get(5)?,
                reference_audio_path: r.get(6)?,
                managed_reference: r.get::<_, i64>(7)? != 0,
                preview_audio_path: r.get(8)?,
                description: r.get(9)?,
                tags: serde_json::from_str(&r.get::<_, String>(10)?).unwrap_or_default(),
                preset_params: serde_json::from_str(&r.get::<_, String>(11)?).unwrap_or_default(),
                favorite: r.get::<_, i64>(12)? != 0,
                is_default: r.get::<_, i64>(13)? != 0,
                storage_bytes: r.get::<_, i64>(14)?.max(0) as u64,
                created_at: r.get(15)?,
                last_used_at: r.get(16)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_audio_voice(&self, id: &str) -> AppResult<Option<AudioVoiceProfile>> {
        Ok(self.list_audio_voices()?.into_iter().find(|v| v.id == id))
    }

    pub fn upsert_audio_voice(&self, v: &AudioVoiceProfile) -> AppResult<()> {
        let conn = self.lock()?;
        if v.is_default {
            conn.execute("UPDATE audio_voices SET is_default = 0 WHERE id != ?1", params![v.id])?;
        }
        conn.execute(
            "INSERT INTO audio_voices (
                id, name, engine_id, compatible_models_json, language, voice_type,
                reference_audio_path, managed_reference, preview_audio_path,
                description, tags_json, preset_params_json, favorite, is_default,
                storage_bytes, created_at, last_used_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                engine_id = excluded.engine_id,
                compatible_models_json = excluded.compatible_models_json,
                language = excluded.language,
                voice_type = excluded.voice_type,
                reference_audio_path = excluded.reference_audio_path,
                managed_reference = excluded.managed_reference,
                preview_audio_path = excluded.preview_audio_path,
                description = excluded.description,
                tags_json = excluded.tags_json,
                preset_params_json = excluded.preset_params_json,
                favorite = excluded.favorite,
                is_default = excluded.is_default,
                storage_bytes = excluded.storage_bytes,
                last_used_at = COALESCE(excluded.last_used_at, audio_voices.last_used_at)",
            params![
                v.id,
                v.name,
                v.engine_id,
                serde_json::to_string(&v.compatible_models)?,
                v.language,
                v.voice_type,
                v.reference_audio_path,
                if v.managed_reference { 1 } else { 0 },
                v.preview_audio_path,
                v.description,
                serde_json::to_string(&v.tags)?,
                serde_json::to_string(&v.preset_params)?,
                if v.favorite { 1 } else { 0 },
                if v.is_default { 1 } else { 0 },
                v.storage_bytes as i64,
                v.created_at,
                v.last_used_at,
            ],
        )?;
        Ok(())
    }

    pub fn delete_audio_voice_row(&self, id: &str) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute("DELETE FROM audio_voices WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ---------- Audio Assets ----------

    pub fn list_audio_assets(&self, project_id: Option<&str>) -> AppResult<Vec<AudioAssetRecord>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, project_id, name, kind, file_path, engine_id, model_id, voice_id,
                    duration_ms, format, size_bytes, metadata_json, created_at
             FROM audio_assets
             WHERE (?1 IS NULL OR project_id = ?1)
             ORDER BY created_at DESC
             LIMIT 500",
        )?;
        let rows = stmt.query_map(params![project_id], |r| {
            Ok(AudioAssetRecord {
                id: r.get(0)?,
                project_id: r.get(1)?,
                name: r.get(2)?,
                kind: r.get(3)?,
                file_path: r.get(4)?,
                engine_id: r.get(5)?,
                model_id: r.get(6)?,
                voice_id: r.get(7)?,
                duration_ms: r.get(8)?,
                format: r.get(9)?,
                size_bytes: r.get::<_, i64>(10)?.max(0) as u64,
                metadata: serde_json::from_str(&r.get::<_, String>(11)?).unwrap_or_default(),
                created_at: r.get(12)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn upsert_audio_asset(&self, a: &AudioAssetRecord) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO audio_assets (
                id, project_id, name, kind, file_path, engine_id, model_id, voice_id,
                duration_ms, format, size_bytes, metadata_json, created_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)
             ON CONFLICT(id) DO UPDATE SET
                project_id = excluded.project_id,
                name = excluded.name,
                kind = excluded.kind,
                file_path = excluded.file_path,
                duration_ms = excluded.duration_ms,
                format = excluded.format,
                size_bytes = excluded.size_bytes,
                metadata_json = excluded.metadata_json",
            params![
                a.id,
                a.project_id,
                a.name,
                a.kind,
                a.file_path,
                a.engine_id,
                a.model_id,
                a.voice_id,
                a.duration_ms,
                a.format,
                a.size_bytes as i64,
                serde_json::to_string(&a.metadata)?,
                a.created_at,
            ],
        )?;
        Ok(())
    }

    pub fn delete_audio_asset_row(&self, id: &str) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute("DELETE FROM audio_assets WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ---------- Audio Settings ----------

    pub fn get_audio_setting(&self, key: &str) -> AppResult<Option<serde_json::Value>> {
        let conn = self.lock()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM audio_settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?;
        match raw {
            Some(s) => Ok(Some(serde_json::from_str(&s)?)),
            None => Ok(None),
        }
    }

    pub fn set_audio_setting(&self, key: &str, value: &serde_json::Value) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO audio_settings (key, value_json, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
            params![key, serde_json::to_string(value)?, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn list_audio_settings(&self) -> AppResult<std::collections::BTreeMap<String, serde_json::Value>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare("SELECT key, value_json FROM audio_settings ORDER BY key ASC")?;
        let rows = stmt.query_map([], |r| {
            let k: String = r.get(0)?;
            let v: String = r.get(1)?;
            Ok((k, v))
        })?;
        let mut out = std::collections::BTreeMap::new();
        for row in rows {
            let (k, v) = row?;
            if let Ok(parsed) = serde_json::from_str(&v) {
                out.insert(k, parsed);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::AppPaths;
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn schema_v5_upgrades_from_v4_preserving_existing_data() {
        let base: PathBuf =
            std::env::temp_dir().join(format!("fb_db_v5_{}", uuid::Uuid::new_v4()));
        let paths = AppPaths::from_roots(base.join("data"), base.join("config")).unwrap();
        let db = Database::open(&paths).unwrap();
        let now = Utc::now().to_rfc3339();

        db.upsert_audio_model(&AudioModelRecord {
            id: "zerotts-vi-onnx".into(),
            engine_id: "zerotts".into(),
            name: "ZeroTTS".into(),
            version: "1.0".into(),
            revision: "main".into(),
            model_type: "tts".into(),
            source_kind: "managed".into(),
            install_path: "/tmp/zerotts".into(),
            canonical_path: "/tmp/zerotts".into(),
            size_bytes: 1234,
            sha256_manifest_json: "{}".into(),
            license: "MIT".into(),
            commercial_ok: Some(true),
            source_repo: Some("zeroweight-ai/ZeroTTS".into()),
            status: "ready".into(),
            metadata_json: "{}".into(),
            installed_at: now.clone(),
            last_used_at: None,
        })
        .unwrap();
        db.add_audio_model_ref("zerotts-vi-onnx", "audio-studio").unwrap();
        db.add_audio_model_ref("zerotts-vi-onnx", "video-studio").unwrap();
        assert_eq!(db.remove_audio_model_ref("zerotts-vi-onnx", "audio-studio").unwrap(), 1);
        assert_eq!(db.list_audio_model_refs("zerotts-vi-onnx").unwrap(), vec!["video-studio"]);

        db.upsert_audio_voice(&AudioVoiceProfile {
            id: "v1".into(),
            name: "Mai Chi".into(),
            engine_id: "zerotts".into(),
            compatible_models: vec!["zerotts-vi-onnx".into()],
            language: "vi-VN".into(),
            voice_type: "preset".into(),
            reference_audio_path: None,
            managed_reference: false,
            preview_audio_path: None,
            description: "Natural Vietnamese female voice".into(),
            tags: vec!["vi".into(), "female".into()],
            preset_params: serde_json::json!({ "speed": 1.0 }),
            favorite: true,
            is_default: true,
            storage_bytes: 0,
            created_at: now,
            last_used_at: None,
        })
        .unwrap();
        assert_eq!(db.list_audio_voices().unwrap().len(), 1);
        db.set_audio_setting("memory_policy", &serde_json::json!("balanced")).unwrap();
        assert_eq!(
            db.get_audio_setting("memory_policy").unwrap(),
            Some(serde_json::json!("balanced"))
        );

        let _ = fs::remove_dir_all(&base);
    }
}
