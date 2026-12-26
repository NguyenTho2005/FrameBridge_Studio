use crate::error::{AppError, AppResult};
use crate::video_editor::project::built_in_templates;
use crate::video_editor::security::NlePaths;
use crate::video_editor::types::{
    NleAgentMessage, NleAgentSession, NleCacheUsage, NleCheckpoint, NleMediaAsset,
    NlePerformanceSettings, NlePluginRecord, NleProject, NleProjectSummary, NleRenderJob,
    NleTemplate, NleTimeline, RationalFps,
};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use std::fs;
use std::path::Path;
use std::sync::Mutex;

pub struct NleDatabase {
    conn: Mutex<Connection>,
    pub paths: NlePaths,
}

impl NleDatabase {
    pub fn open(paths: NlePaths) -> AppResult<Self> {
        let conn = Connection::open(&paths.db_path)?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;
            PRAGMA busy_timeout = 5000;

            CREATE TABLE IF NOT EXISTS nle_schema_meta (
                version INTEGER PRIMARY KEY,
                applied_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS nle_projects (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                width INTEGER NOT NULL,
                height INTEGER NOT NULL,
                fps_num INTEGER NOT NULL,
                fps_den INTEGER NOT NULL,
                duration_us INTEGER NOT NULL,
                archived INTEGER NOT NULL DEFAULT 0,
                timeline_json TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                last_opened_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS nle_media_assets (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                name TEXT NOT NULL,
                source_path TEXT NOT NULL,
                managed_copy INTEGER NOT NULL DEFAULT 0,
                kind TEXT NOT NULL,
                duration_us INTEGER NOT NULL,
                width INTEGER,
                height INTEGER,
                fps_num INTEGER,
                fps_den INTEGER,
                video_codec TEXT,
                audio_codec TEXT,
                sample_rate INTEGER,
                channels INTEGER,
                file_size INTEGER NOT NULL,
                proxy_path TEXT,
                thumbnail_path TEXT,
                waveform_path TEXT,
                folder TEXT NOT NULL DEFAULT '',
                tags_json TEXT NOT NULL DEFAULT '[]',
                created_at TEXT NOT NULL,
                FOREIGN KEY(project_id) REFERENCES nle_projects(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS nle_render_jobs (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                output_path TEXT NOT NULL,
                format TEXT NOT NULL,
                video_codec TEXT NOT NULL,
                audio_codec TEXT,
                width INTEGER NOT NULL,
                height INTEGER NOT NULL,
                fps_num INTEGER NOT NULL,
                fps_den INTEGER NOT NULL,
                status TEXT NOT NULL,
                progress REAL NOT NULL DEFAULT 0.0,
                error TEXT,
                hardware_encoder INTEGER NOT NULL DEFAULT 0,
                encoder_used TEXT,
                file_size_bytes INTEGER,
                started_at TEXT NOT NULL,
                finished_at TEXT
            );

            CREATE TABLE IF NOT EXISTS nle_templates (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                category TEXT NOT NULL,
                description TEXT NOT NULL,
                aspect TEXT NOT NULL,
                built_in INTEGER NOT NULL DEFAULT 0,
                timeline_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS nle_settings (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS nle_plugins (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                version TEXT NOT NULL,
                kind TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                manifest_json TEXT NOT NULL,
                install_dir TEXT NOT NULL,
                installed_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS nle_checkpoints (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                revision INTEGER NOT NULL,
                label TEXT NOT NULL,
                source TEXT NOT NULL,
                timeline_json TEXT NOT NULL,
                created_at TEXT NOT NULL,
                FOREIGN KEY(project_id) REFERENCES nle_projects(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS nle_agent_sessions (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                agent_profile_id TEXT,
                title TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY(project_id) REFERENCES nle_projects(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS nle_agent_messages (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL,
                role TEXT NOT NULL,
                mode TEXT NOT NULL,
                content TEXT NOT NULL,
                transaction_json TEXT,
                attachments_json TEXT NOT NULL DEFAULT '[]',
                status TEXT NOT NULL,
                created_at TEXT NOT NULL,
                FOREIGN KEY(session_id) REFERENCES nle_agent_sessions(id) ON DELETE CASCADE
            );
            ",
        )?;

        // Migration v2: ensure `revision` column exists on existing nle_projects tables
        let has_revision: bool = conn
            .prepare("PRAGMA table_info(nle_projects)")?
            .query_map([], |r| r.get::<_, String>(1))?
            .filter_map(Result::ok)
            .any(|col| col == "revision");
        if !has_revision {
            conn.execute(
                "ALTER TABLE nle_projects ADD COLUMN revision INTEGER NOT NULL DEFAULT 1",
                [],
            )?;
        }
        let has_agent_attachments = conn.prepare("PRAGMA table_info(nle_agent_messages)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .filter_map(Result::ok)
            .any(|column| column == "attachments_json");
        if !has_agent_attachments {
            conn.execute("ALTER TABLE nle_agent_messages ADD COLUMN attachments_json TEXT NOT NULL DEFAULT '[]'", [])?;
        }


        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT OR IGNORE INTO nle_schema_meta(version, applied_at) VALUES (1, ?1)",
            params![now],
        )?;
        conn.execute(
            "INSERT OR IGNORE INTO nle_schema_meta(version, applied_at) VALUES (2, ?1)",
            params![now],
        )?;

        // Mark any stale running renders from an abrupt exit as interrupted.
        conn.execute(
            "UPDATE nle_render_jobs SET status = 'interrupted', finished_at = COALESCE(finished_at, ?1), error = COALESCE(error, 'Interrupted by application exit') WHERE status IN ('queued', 'running')",
            params![now],
        )?;

        let db = Self {
            conn: Mutex::new(conn),
            paths,
        };
        db.seed_built_in_templates()?;
        Ok(db)
    }

    fn lock(&self) -> AppResult<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| AppError::Internal("NLE database mutex poisoned".into()))
    }

    fn seed_built_in_templates(&self) -> AppResult<()> {
        let conn = self.lock()?;
        for tpl in built_in_templates() {
            let json = serde_json::to_string(&tpl.timeline)?;
            conn.execute(
                "INSERT OR IGNORE INTO nle_templates(id, name, category, description, aspect, built_in, timeline_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, ?7)",
                params![tpl.id, tpl.name, tpl.category, tpl.description, tpl.aspect, json, tpl.created_at],
            )?;
        }
        Ok(())
    }

    // ---- Projects ----

    pub fn list_projects(&self, include_archived: bool) -> AppResult<Vec<NleProjectSummary>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, name, width, height, fps_num, fps_den, duration_us, archived, revision, updated_at, last_opened_at
             FROM nle_projects
             WHERE (?1 = 1 OR archived = 0)
             ORDER BY last_opened_at DESC, updated_at DESC",
        )?;
        let rows = stmt.query_map(params![if include_archived { 1 } else { 0 }], |r| {
            Ok(NleProjectSummary {
                id: r.get(0)?,
                name: r.get(1)?,
                width: r.get::<_, u32>(2)?,
                height: r.get::<_, u32>(3)?,
                fps: RationalFps {
                    num: r.get::<_, u32>(4)?,
                    den: r.get::<_, u32>(5)?,
                },
                duration_us: r.get(6)?,
                archived: r.get::<_, i64>(7)? != 0,
                revision: r.get::<_, i64>(8)?,
                updated_at: r.get(9)?,
                last_opened_at: r.get(10)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn create_project(&self, name: &str, timeline: NleTimeline) -> AppResult<NleProject> {
        let id = uuid::Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let mut tl = timeline;
        tl.recompute_duration();
        let json = serde_json::to_string(&tl)?;
        {
            let conn = self.lock()?;
            conn.execute(
                "INSERT INTO nle_projects(id, name, width, height, fps_num, fps_den, duration_us, archived, revision, timeline_json, created_at, updated_at, last_opened_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, 1, ?8, ?9, ?9, ?9)",
                params![id, name.trim(), tl.width, tl.height, tl.fps.num, tl.fps.den, tl.duration_us, json, now],
            )?;
        }
        let proj = NleProject {
            id: id.clone(),
            name: name.trim().to_string(),
            width: tl.width,
            height: tl.height,
            fps: tl.fps,
            duration_us: tl.duration_us,
            archived: false,
            revision: 1,
            timeline: tl,
            has_recovery: false,
            created_at: now.clone(),
            updated_at: now.clone(),
            last_opened_at: now,
        };
        let _ = self.write_recovery_atomic(&proj);
        Ok(proj)
    }

    pub fn get_project(&self, id: &str) -> AppResult<Option<NleProject>> {
        let conn = self.lock()?;
        let row = conn
            .query_row(
                "SELECT id, name, width, height, fps_num, fps_den, duration_us, archived, revision, timeline_json, created_at, updated_at, last_opened_at
                 FROM nle_projects WHERE id = ?1",
                params![id],
                |r| {
                    let tl_raw: String = r.get(9)?;
                    let updated_at: String = r.get(11)?;
                    let timeline: NleTimeline = serde_json::from_str(&tl_raw).unwrap_or_else(|_| {
                        NleTimeline::default_for_resolution(1920, 1080, RationalFps::default(), "16:9")
                    });
                    Ok(NleProject {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        width: r.get(2)?,
                        height: r.get(3)?,
                        fps: RationalFps { num: r.get(4)?, den: r.get(5)? },
                        duration_us: r.get(6)?,
                        archived: r.get::<_, i64>(7)? != 0,
                        revision: r.get::<_, i64>(8)?,
                        timeline,
                        has_recovery: false,
                        created_at: r.get(10)?,
                        updated_at,
                        last_opened_at: r.get(12)?,
                    })
                },
            )
            .optional()?;
        drop(conn);
        if let Some(mut proj) = row {
            if let Ok(rec_path) = self.paths.project_recovery_path(&proj.id) {
                if let Ok(raw) = fs::read_to_string(&rec_path) {
                    if let Ok(rec_proj) = serde_json::from_str::<NleProject>(&raw) {
                        proj.has_recovery = rec_proj.updated_at > proj.updated_at;
                    }
                }
            }
            return Ok(Some(proj));
        }
        Ok(None)
    }

    pub fn save_project_timeline(&self, id: &str, name: Option<&str>, timeline: NleTimeline, is_autosave: bool) -> AppResult<NleProject> {
        self.save_at_revision(id, name, timeline, is_autosave, None)
    }

    pub fn save_at_revision(&self, id: &str, name: Option<&str>, mut timeline: NleTimeline,
                            is_autosave: bool, expected: Option<i64>) -> AppResult<NleProject> {
        timeline.recompute_duration();
        let now = Utc::now().to_rfc3339();
        let json = serde_json::to_string(&timeline)?;
        {
            let conn = self.lock()?;
            let updated = if let Some(new_name) = name {
                conn.execute(
                    "UPDATE nle_projects SET name = ?1, width = ?2, height = ?3, fps_num = ?4, fps_den = ?5, duration_us = ?6, timeline_json = ?7, updated_at = ?8, last_opened_at = ?8, revision = revision + 1 WHERE id = ?9 AND (?10 IS NULL OR revision = ?10)",
                    params![new_name.trim(), timeline.width, timeline.height, timeline.fps.num, timeline.fps.den, timeline.duration_us, json, now, id, expected],
                )?
            } else {
                conn.execute(
                    "UPDATE nle_projects SET width = ?1, height = ?2, fps_num = ?3, fps_den = ?4, duration_us = ?5, timeline_json = ?6, updated_at = ?7, last_opened_at = ?7, revision = revision + 1 WHERE id = ?8 AND (?9 IS NULL OR revision = ?9)",
                    params![timeline.width, timeline.height, timeline.fps.num, timeline.fps.den, timeline.duration_us, json, now, id, expected],
                )?
            };
            if updated == 0 && expected.is_some() {
                return Err(AppError::Conflict("REVISION_CONFLICT: timeline changed. Reload before applying this edit.".into()));
            }
            if updated == 0 {
                return Err(AppError::NotFound(format!("NLE project '{id}' not found")));
            }
        }
        let mut proj = self
            .get_project(id)?
            .ok_or_else(|| AppError::NotFound(format!("NLE project '{id}' not found")))?;
        proj.has_recovery = false;
        let _ = self.write_recovery_atomic(&proj);
        if is_autosave {
            let _ = self.paths.project_dir(id);
        }
        Ok(proj)
    }

    pub fn write_recovery_atomic(&self, proj: &NleProject) -> AppResult<()> {
        let target = self.paths.project_recovery_path(&proj.id)?;
        let tmp = target.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(proj)?;
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, &target)?;
        Ok(())
    }

    pub fn recover_project(&self, id: &str) -> AppResult<NleProject> {
        let rec_path = self.paths.project_recovery_path(id)?;
        let raw = fs::read_to_string(&rec_path)
            .map_err(|_| AppError::NotFound("No recovery snapshot found".into()))?;
        let rec: NleProject = serde_json::from_str(&raw)?;
        self.save_project_timeline(id, Some(&rec.name), rec.timeline, false)
    }

    pub fn duplicate_project(&self, id: &str, new_name: Option<&str>) -> AppResult<NleProject> {
        let src = self
            .get_project(id)?
            .ok_or_else(|| AppError::NotFound(format!("NLE project '{id}' not found")))?;
        let fallback = format!("{} (Copy)", src.name);
        let name = new_name.unwrap_or(&fallback);
        let created = self.create_project(name, src.timeline)?;
        for asset in self.list_assets(id)? {
            let mut copy = asset;
            copy.id = uuid::Uuid::new_v4().to_string();
            copy.project_id = created.id.clone();
            let _ = self.upsert_asset(&copy);
        }
        Ok(created)
    }

    pub fn set_project_archived(&self, id: &str, archived: bool) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE nle_projects SET archived = ?1, updated_at = ?2 WHERE id = ?3",
            params![if archived { 1 } else { 0 }, Utc::now().to_rfc3339(), id],
        )?;
        Ok(())
    }

    pub fn has_active_render_job(&self, project_id: &str) -> AppResult<bool> {
        let conn = self.lock()?;
        let active: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM nle_render_jobs WHERE project_id = ?1 AND status IN ('queued', 'running'))",
            [project_id],
            |r| r.get(0),
        )?;
        Ok(active)
    }

    pub fn list_other_assets(&self, exclude_project_id: &str) -> AppResult<Vec<NleMediaAsset>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, project_id, name, source_path, managed_copy, kind, duration_us, width, height,
                    fps_num, fps_den, video_codec, audio_codec, sample_rate, channels, file_size,
                    proxy_path, thumbnail_path, waveform_path, folder, tags_json, created_at
             FROM nle_media_assets WHERE project_id != ?1",
        )?;
        let rows = stmt.query_map(params![exclude_project_id], |r| {
            let source_path: String = r.get(3)?;
            let tags_raw: String = r.get(20)?;
            Ok(NleMediaAsset {
                id: r.get(0)?,
                project_id: r.get(1)?,
                missing: !Path::new(&source_path).is_file(),
                name: r.get(2)?,
                source_path,
                managed_copy: r.get::<_, i64>(4)? != 0,
                kind: r.get(5)?,
                duration_us: r.get(6)?,
                width: r.get(7)?,
                height: r.get(8)?,
                fps_num: r.get(9)?,
                fps_den: r.get(10)?,
                video_codec: r.get(11)?,
                audio_codec: r.get(12)?,
                sample_rate: r.get(13)?,
                channels: r.get(14)?,
                file_size: r.get(15)?,
                proxy_path: r.get(16)?,
                thumbnail_path: r.get(17)?,
                waveform_path: r.get(18)?,
                folder: r.get(19)?,
                tags: serde_json::from_str(&tags_raw).unwrap_or_default(),
                created_at: r.get(21)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn delete_project(&self, id: &str) -> AppResult<()> {
        if self.has_active_render_job(id)? {
            return Err(AppError::Conflict(
                "Stop the active NLE export before deleting this project".into(),
            ));
        }
        let conn = self.lock()?;
        conn.execute("DELETE FROM nle_projects WHERE id = ?1", params![id])?;
        drop(conn);
        if let Ok(dir) = self.paths.project_dir(id) {
            let _ = fs::remove_dir_all(dir);
        }
        Ok(())
    }

    pub fn export_project_bundle(&self, id: &str, dest_path: &Path) -> AppResult<String> {
        let proj = self
            .get_project(id)?
            .ok_or_else(|| AppError::NotFound(format!("NLE project '{id}' not found")))?;
        let assets = self.list_assets(id)?;
        let bundle = serde_json::json!({
            "format": "framebridge-nle-bundle",
            "schemaVersion": 1,
            "project": proj,
            "assets": assets,
        });
        let tmp = dest_path.with_extension("fbnle.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(&bundle)?)?;
        fs::rename(&tmp, dest_path)?;
        Ok(dest_path.to_string_lossy().into_owned())
    }

    pub fn import_project_bundle(&self, src_path: &Path) -> AppResult<NleProject> {
        let raw = fs::read_to_string(src_path)?;
        let val: serde_json::Value = serde_json::from_str(&raw)?;
        let proj_val = val
            .get("project")
            .cloned()
            .ok_or_else(|| AppError::Internal("Invalid .fbnle bundle: missing project".into()))?;
        let orig: NleProject = serde_json::from_value(proj_val)?;
        let created = self.create_project(&orig.name, orig.timeline)?;
        if let Some(arr) = val.get("assets").and_then(|v| v.as_array()) {
            for item in arr {
                if let Ok(mut asset) = serde_json::from_value::<NleMediaAsset>(item.clone()) {
                    asset.project_id = created.id.clone();
                    let _ = self.upsert_asset(&asset);
                }
            }
        }
        Ok(created)
    }

    // ---- Assets ----

    pub fn upsert_asset(&self, asset: &NleMediaAsset) -> AppResult<()> {
        let conn = self.lock()?;
        let tags_json = serde_json::to_string(&asset.tags)?;
        conn.execute(
            "INSERT OR REPLACE INTO nle_media_assets(
                id, project_id, name, source_path, managed_copy, kind, duration_us, width, height,
                fps_num, fps_den, video_codec, audio_codec, sample_rate, channels, file_size,
                proxy_path, thumbnail_path, waveform_path, folder, tags_json, created_at
            ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22)",
            params![
                asset.id, asset.project_id, asset.name, asset.source_path,
                if asset.managed_copy { 1 } else { 0 }, asset.kind, asset.duration_us,
                asset.width, asset.height, asset.fps_num, asset.fps_den,
                asset.video_codec, asset.audio_codec, asset.sample_rate, asset.channels,
                asset.file_size, asset.proxy_path, asset.thumbnail_path, asset.waveform_path,
                asset.folder, tags_json, asset.created_at
            ],
        )?;
        Ok(())
    }

    pub fn list_assets(&self, project_id: &str) -> AppResult<Vec<NleMediaAsset>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, project_id, name, source_path, managed_copy, kind, duration_us, width, height,
                    fps_num, fps_den, video_codec, audio_codec, sample_rate, channels, file_size,
                    proxy_path, thumbnail_path, waveform_path, folder, tags_json, created_at
             FROM nle_media_assets WHERE project_id = ?1 ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![project_id], |r| {
            let source_path: String = r.get(3)?;
            let tags_raw: String = r.get(20)?;
            let tags: Vec<String> = serde_json::from_str(&tags_raw).unwrap_or_default();
            Ok(NleMediaAsset {
                id: r.get(0)?,
                project_id: r.get(1)?,
                missing: !Path::new(&source_path).is_file(),
                name: r.get(2)?,
                source_path,
                managed_copy: r.get::<_, i64>(4)? != 0,
                kind: r.get(5)?,
                duration_us: r.get(6)?,
                width: r.get(7)?,
                height: r.get(8)?,
                fps_num: r.get(9)?,
                fps_den: r.get(10)?,
                video_codec: r.get(11)?,
                audio_codec: r.get(12)?,
                sample_rate: r.get(13)?,
                channels: r.get(14)?,
                file_size: r.get(15)?,
                proxy_path: r.get(16)?,
                thumbnail_path: r.get(17)?,
                waveform_path: r.get(18)?,
                folder: r.get(19)?,
                tags,
                created_at: r.get(21)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_asset(&self, asset_id: &str) -> AppResult<Option<NleMediaAsset>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, project_id, name, source_path, managed_copy, kind, duration_us, width, height,
                    fps_num, fps_den, video_codec, audio_codec, sample_rate, channels, file_size,
                    proxy_path, thumbnail_path, waveform_path, folder, tags_json, created_at
             FROM nle_media_assets WHERE id = ?1",
            params![asset_id],
            |r| {
                let source_path: String = r.get(3)?;
                let tags_raw: String = r.get(20)?;
                Ok(NleMediaAsset {
                    id: r.get(0)?,
                    project_id: r.get(1)?,
                    missing: !Path::new(&source_path).is_file(),
                    name: r.get(2)?,
                    source_path,
                    managed_copy: r.get::<_, i64>(4)? != 0,
                    kind: r.get(5)?,
                    duration_us: r.get(6)?,
                    width: r.get(7)?,
                    height: r.get(8)?,
                    fps_num: r.get(9)?,
                    fps_den: r.get(10)?,
                    video_codec: r.get(11)?,
                    audio_codec: r.get(12)?,
                    sample_rate: r.get(13)?,
                    channels: r.get(14)?,
                    file_size: r.get(15)?,
                    proxy_path: r.get(16)?,
                    thumbnail_path: r.get(17)?,
                    waveform_path: r.get(18)?,
                    folder: r.get(19)?,
                    tags: serde_json::from_str(&tags_raw).unwrap_or_default(),
                    created_at: r.get(21)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn relink_asset(&self, asset_id: &str, new_path: &str) -> AppResult<NleMediaAsset> {
        let p = Path::new(new_path);
        if !p.is_file() {
            return Err(AppError::NotFound(format!("Relink target not found: {new_path}")));
        }
        let meta = fs::metadata(p)?;
        let conn = self.lock()?;
        conn.execute(
            "UPDATE nle_media_assets SET source_path = ?1, file_size = ?2, proxy_path = NULL WHERE id = ?3",
            params![new_path, meta.len(), asset_id],
        )?;
        drop(conn);
        self.get_asset(asset_id)?
            .ok_or_else(|| AppError::NotFound(format!("Asset '{asset_id}' not found")))
    }

    pub fn delete_asset(&self, asset_id: &str) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute("DELETE FROM nle_media_assets WHERE id = ?1", params![asset_id])?;
        Ok(())
    }

    pub fn set_asset_proxy(&self, asset_id: &str, proxy_path: Option<&str>) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE nle_media_assets SET proxy_path = ?1 WHERE id = ?2",
            params![proxy_path, asset_id],
        )?;
        Ok(())
    }

    pub fn all_asset_paths(&self) -> AppResult<Vec<String>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare("SELECT source_path, proxy_path, thumbnail_path FROM nle_media_assets")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (s, p, t) = row?;
            out.push(s);
            if let Some(pp) = p {
                out.push(pp);
            }
            if let Some(tp) = t {
                out.push(tp);
            }
        }
        Ok(out)
    }

    // ---- Render Jobs ----

    pub fn upsert_render_job(&self, job: &NleRenderJob) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR REPLACE INTO nle_render_jobs(
                id, project_id, output_path, format, video_codec, audio_codec,
                width, height, fps_num, fps_den, status, progress, error,
                hardware_encoder, encoder_used, file_size_bytes, started_at, finished_at
            ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)",
            params![
                job.id, job.project_id, job.output_path, job.format, job.video_codec, job.audio_codec,
                job.width, job.height, job.fps.num, job.fps.den, job.status, job.progress, job.error,
                if job.hardware_encoder { 1 } else { 0 }, job.encoder_used, job.file_size_bytes,
                job.started_at, job.finished_at
            ],
        )?;
        Ok(())
    }

    pub fn list_render_jobs(&self, project_id: Option<&str>) -> AppResult<Vec<NleRenderJob>> {
        let conn = self.lock()?;
        let sql = if project_id.is_some() {
            "SELECT id, project_id, output_path, format, video_codec, audio_codec, width, height, fps_num, fps_den, status, progress, error, hardware_encoder, encoder_used, file_size_bytes, started_at, finished_at
             FROM nle_render_jobs WHERE project_id = ?1 ORDER BY started_at DESC LIMIT 100"
        } else {
            "SELECT id, project_id, output_path, format, video_codec, audio_codec, width, height, fps_num, fps_den, status, progress, error, hardware_encoder, encoder_used, file_size_bytes, started_at, finished_at
             FROM nle_render_jobs ORDER BY started_at DESC LIMIT 100"
        };
        let mut stmt = conn.prepare(sql)?;
        let mapper = |r: &rusqlite::Row<'_>| {
            Ok(NleRenderJob {
                id: r.get(0)?,
                project_id: r.get(1)?,
                output_path: r.get(2)?,
                format: r.get(3)?,
                video_codec: r.get(4)?,
                audio_codec: r.get(5)?,
                width: r.get(6)?,
                height: r.get(7)?,
                fps: RationalFps { num: r.get(8)?, den: r.get(9)? },
                status: r.get(10)?,
                progress: r.get(11)?,
                eta_secs: None,
                error: r.get(12)?,
                hardware_encoder: r.get::<_, i64>(13)? != 0,
                encoder_used: r.get(14)?,
                file_size_bytes: r.get(15)?,
                started_at: r.get(16)?,
                finished_at: r.get(17)?,
            })
        };
        let mut out = Vec::new();
        if let Some(pid) = project_id {
            for row in stmt.query_map(params![pid], mapper)? {
                out.push(row?);
            }
        } else {
            for row in stmt.query_map([], mapper)? {
                out.push(row?);
            }
        }
        Ok(out)
    }

    // ---- Templates ----

    pub fn list_templates(&self) -> AppResult<Vec<NleTemplate>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, name, category, description, aspect, built_in, timeline_json, created_at
             FROM nle_templates ORDER BY built_in DESC, category ASC, name ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            let tl_raw: String = r.get(6)?;
            Ok(NleTemplate {
                id: r.get(0)?,
                name: r.get(1)?,
                category: r.get(2)?,
                description: r.get(3)?,
                aspect: r.get(4)?,
                built_in: r.get::<_, i64>(5)? != 0,
                timeline: serde_json::from_str(&tl_raw).unwrap_or_else(|_| {
                    NleTimeline::default_for_resolution(1920, 1080, RationalFps::default(), "16:9")
                }),
                created_at: r.get(7)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn save_template(&self, tpl: &NleTemplate) -> AppResult<()> {
        let conn = self.lock()?;
        let json = serde_json::to_string(&tpl.timeline)?;
        conn.execute(
            "INSERT OR REPLACE INTO nle_templates(id, name, category, description, aspect, built_in, timeline_json, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![tpl.id, tpl.name, tpl.category, tpl.description, tpl.aspect, if tpl.built_in { 1 } else { 0 }, json, tpl.created_at],
        )?;
        Ok(())
    }

    pub fn delete_template(&self, id: &str) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute("DELETE FROM nle_templates WHERE id = ?1 AND built_in = 0", params![id])?;
        Ok(())
    }

    // ---- Settings ----

    pub fn get_performance_settings(&self) -> AppResult<NlePerformanceSettings> {
        let conn = self.lock()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM nle_settings WHERE key = 'performance'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default())
    }

    pub fn set_performance_settings(&self, settings: &NlePerformanceSettings) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR REPLACE INTO nle_settings(key, value_json, updated_at) VALUES ('performance', ?1, ?2)",
            params![serde_json::to_string(settings)?, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn get_shortcuts(&self) -> AppResult<std::collections::BTreeMap<String, String>> {
        let conn = self.lock()?;
        let raw: Option<String> = conn
            .query_row("SELECT value_json FROM nle_settings WHERE key = 'shortcuts'", [], |r| r.get(0))
            .optional()?;
        Ok(raw
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default())
    }

    pub fn set_shortcuts(&self, shortcuts: &std::collections::BTreeMap<String, String>) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR REPLACE INTO nle_settings(key, value_json, updated_at) VALUES ('shortcuts', ?1, ?2)",
            params![serde_json::to_string(shortcuts)?, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    // ---- Checkpoints ----

    pub fn create_checkpoint(&self, project_id: &str, label: &str, source: &str) -> AppResult<NleCheckpoint> {
        let proj = self
            .get_project(project_id)?
            .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
        let id = uuid::Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let json = serde_json::to_string(&proj.timeline)?;
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO nle_checkpoints(id, project_id, revision, label, source, timeline_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, project_id, proj.revision, label, source, json, now],
        )?;
        Ok(NleCheckpoint {
            id,
            project_id: project_id.into(),
            revision: proj.revision,
            label: label.into(),
            source: source.into(),
            created_at: now,
        })
    }

    pub fn list_checkpoints(&self, project_id: &str) -> AppResult<Vec<NleCheckpoint>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, project_id, revision, label, source, created_at
             FROM nle_checkpoints WHERE project_id = ?1 ORDER BY created_at DESC LIMIT 50",
        )?;
        let rows = stmt.query_map(params![project_id], |r| {
            Ok(NleCheckpoint {
                id: r.get(0)?,
                project_id: r.get(1)?,
                revision: r.get(2)?,
                label: r.get(3)?,
                source: r.get(4)?,
                created_at: r.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn restore_checkpoint(&self, project_id: &str, checkpoint_id: &str) -> AppResult<NleProject> {
        let tl_raw: String = {
            let conn = self.lock()?;
            conn.query_row(
                "SELECT timeline_json FROM nle_checkpoints WHERE id = ?1 AND project_id = ?2",
                params![checkpoint_id, project_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| AppError::NotFound("Checkpoint not found".into()))?
        };
        let tl: NleTimeline = serde_json::from_str(&tl_raw)?;
        let _ = self.create_checkpoint(project_id, "Before checkpoint restore", "autosave");
        self.save_project_timeline(project_id, None, tl, false)
    }

    // ---- NLE Agent Sessions & Messages ----

    pub fn create_agent_session(
        &self,
        project_id: &str,
        agent_profile_id: Option<&str>,
        title: &str,
    ) -> AppResult<NleAgentSession> {
        let id = uuid::Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO nle_agent_sessions(id, project_id, agent_profile_id, title, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![id, project_id, agent_profile_id, title, now],
        )?;
        Ok(NleAgentSession {
            id,
            project_id: project_id.into(),
            agent_profile_id: agent_profile_id.map(String::from),
            title: title.into(),
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn list_agent_sessions(&self, project_id: &str) -> AppResult<Vec<NleAgentSession>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, project_id, agent_profile_id, title, created_at, updated_at
             FROM nle_agent_sessions WHERE project_id = ?1 ORDER BY updated_at DESC LIMIT 50",
        )?;
        let rows = stmt.query_map(params![project_id], |r| {
            Ok(NleAgentSession {
                id: r.get(0)?,
                project_id: r.get(1)?,
                agent_profile_id: r.get(2)?,
                title: r.get(3)?,
                created_at: r.get(4)?,
                updated_at: r.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn add_agent_message(&self, msg: &NleAgentMessage) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR REPLACE INTO nle_agent_messages(id, session_id, role, mode, content, transaction_json, status, created_at, attachments_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![msg.id, msg.session_id, msg.role, msg.mode, msg.content, msg.transaction_json, msg.status, msg.created_at, serde_json::to_string(&msg.attachments)?],
        )?;
        conn.execute(
            "UPDATE nle_agent_sessions SET updated_at = ?1 WHERE id = ?2",
            params![msg.created_at, msg.session_id],
        )?;
        Ok(())
    }

    pub fn list_agent_messages(&self, session_id: &str) -> AppResult<Vec<NleAgentMessage>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, session_id, role, mode, content, transaction_json, status, created_at, attachments_json
             FROM nle_agent_messages WHERE session_id = ?1 ORDER BY created_at ASC LIMIT 200",
        )?;
        let rows = stmt.query_map(params![session_id], |r| {
            Ok(NleAgentMessage {
                id: r.get(0)?,
                session_id: r.get(1)?,
                role: r.get(2)?,
                mode: r.get(3)?,
                content: r.get(4)?,
                transaction_json: r.get(5)?,
                attachments: serde_json::from_str(&r.get::<_, String>(8)?).unwrap_or_default(),
                status: r.get(6)?,
                created_at: r.get(7)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    // ---- Plugins ----

    pub fn list_plugins(&self) -> AppResult<Vec<NlePluginRecord>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, name, version, kind, enabled, manifest_json, install_dir, installed_at FROM nle_plugins ORDER BY name ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            let m_raw: String = r.get(5)?;
            let manifest = serde_json::from_str(&m_raw).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e))
            })?;
            Ok(NlePluginRecord {
                id: r.get(0)?,
                name: r.get(1)?,
                version: r.get(2)?,
                kind: r.get(3)?,
                enabled: r.get::<_, i64>(4)? != 0,
                manifest,
                install_dir: r.get(6)?,
                installed_at: r.get(7)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn upsert_plugin(&self, rec: &NlePluginRecord) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR REPLACE INTO nle_plugins(id, name, version, kind, enabled, manifest_json, install_dir, installed_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                rec.id, rec.name, rec.version, rec.kind,
                if rec.enabled { 1 } else { 0 },
                serde_json::to_string(&rec.manifest)?,
                rec.install_dir, rec.installed_at
            ],
        )?;
        Ok(())
    }

    pub fn set_plugin_enabled(&self, id: &str, enabled: bool) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE nle_plugins SET enabled = ?1 WHERE id = ?2",
            params![if enabled { 1 } else { 0 }, id],
        )?;
        Ok(())
    }

    pub fn delete_plugin(&self, id: &str) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute("DELETE FROM nle_plugins WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ---- Cache Audit & Eviction (never deletes source media!) ----

    pub fn cache_usage(&self) -> NleCacheUsage {
        let thumbnails_bytes = dir_size(&self.paths.thumbnails_dir);
        let waveforms_bytes = dir_size(&self.paths.waveforms_dir);
        let previews_bytes = dir_size(&self.paths.previews_dir);
        let proxies_bytes = dir_size(&self.paths.proxies_dir);
        let ai_models_bytes = dir_size(&self.paths.ai_models_dir);
        let total_bytes = thumbnails_bytes + waveforms_bytes + previews_bytes + proxies_bytes + ai_models_bytes;
        NleCacheUsage {
            thumbnails_bytes,
            waveforms_bytes,
            previews_bytes,
            proxies_bytes,
            ai_models_bytes,
            total_bytes,
        }
    }

    pub fn clear_cache_bucket(&self, bucket: &str) -> AppResult<u64> {
        let target = match bucket {
            "thumbnails" => &self.paths.thumbnails_dir,
            "waveforms" => &self.paths.waveforms_dir,
            "previews" => &self.paths.previews_dir,
            "proxies" => &self.paths.proxies_dir,
            "staging" => &self.paths.staging_dir,
            _ => return Err(AppError::InvalidPath(format!("Unknown cache bucket: {bucket}"))),
        };
        let freed = dir_size(target);
        if target.exists() {
            let _ = fs::remove_dir_all(target);
        }
        fs::create_dir_all(target)?;
        if bucket == "proxies" {
            if let Ok(conn) = self.lock() {
                let _ = conn.execute("UPDATE nle_media_assets SET proxy_path = NULL", []);
            }
        }
        Ok(freed)
    }

    pub fn evict_lru_caches(&self, quota_mb: u32) -> u64 {
        let quota_bytes = (quota_mb as u64).saturating_mul(1024 * 1024);
        let mut files: Vec<(std::time::SystemTime, u64, std::path::PathBuf)> = Vec::new();
        let mut total = 0u64;
        for dir in [
            &self.paths.thumbnails_dir,
            &self.paths.waveforms_dir,
            &self.paths.previews_dir,
            &self.paths.proxies_dir,
        ] {
            collect_cache_files(dir, &mut files, &mut total);
        }
        if total <= quota_bytes {
            return 0;
        }
        files.sort_by_key(|(mtime, _, _)| *mtime);
        let mut freed = 0u64;
        for (_, len, path) in files {
            if total.saturating_sub(freed) <= quota_bytes {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                freed = freed.saturating_add(len);
            }
        }
        freed
    }
}

fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut sum = 0u64;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            sum = sum.saturating_add(dir_size(&p));
        } else if let Ok(m) = entry.metadata() {
            sum = sum.saturating_add(m.len());
        }
    }
    sum
}

fn collect_cache_files(
    dir: &Path,
    out: &mut Vec<(std::time::SystemTime, u64, std::path::PathBuf)>,
    total: &mut u64,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_cache_files(&p, out, total);
        } else if let Ok(m) = entry.metadata() {
            let mtime = m.modified().unwrap_or(std::time::UNIX_EPOCH);
            *total = total.saturating_add(m.len());
            out.push((mtime, m.len(), p));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_writes_use_the_same_revision_only_once() {
        let tmp = std::env::temp_dir().join(format!("fb_revision_{}", uuid::Uuid::new_v4()));
        let paths = NlePaths::from_roots(tmp.join("data"), tmp.join("cache")).unwrap();
        let db = std::sync::Arc::new(NleDatabase::open(paths).unwrap());
        let tl = NleTimeline::default_for_resolution(1920, 1080, RationalFps::default(), "16:9");
        let project = db.create_project("Concurrent", tl).unwrap();
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let writers = ["first", "second"].map(|name| {
            let db = db.clone();
            let barrier = barrier.clone();
            let project = project.clone();
            std::thread::spawn(move || {
                barrier.wait();
                db.save_at_revision(&project.id, Some(name), project.timeline, false, Some(project.revision))
            })
        });
        let results = writers.map(|w| w.join().unwrap());
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
        assert_eq!(results.iter().filter(|r| matches!(r, Err(AppError::Conflict(_)))).count(), 1);
        assert_eq!(db.get_project(&project.id).unwrap().unwrap().revision, project.revision + 1);
        let _ = fs::remove_dir_all(tmp);
    }

    #[test]
    fn crud_recovery_relink_and_safe_cache_eviction() {
        let tmp = std::env::temp_dir().join(format!("fb_nle_db_{}", uuid::Uuid::new_v4()));
        let paths = NlePaths::from_roots(tmp.join("data"), tmp.join("cache")).unwrap();
        let db = NleDatabase::open(paths.clone()).unwrap();

        let templates = db.list_templates().unwrap();
        assert_eq!(templates.len(), 10);

        let tl = NleTimeline::default_for_resolution(1920, 1080, RationalFps::default(), "16:9");
        let p = db.create_project("Test NLE", tl.clone()).unwrap();
        assert_eq!(db.list_projects(false).unwrap().len(), 1);

        let src_media = tmp.join("source.mp4");
        fs::write(&src_media, b"source-data").unwrap();
        let asset = NleMediaAsset {
            id: "a1".into(),
            project_id: p.id.clone(),
            name: "source.mp4".into(),
            source_path: src_media.to_string_lossy().into_owned(),
            managed_copy: false,
            kind: "video".into(),
            duration_us: 2_000_000,
            width: Some(1280),
            height: Some(720),
            fps_num: Some(30),
            fps_den: Some(1),
            video_codec: Some("h264".into()),
            audio_codec: Some("aac".into()),
            sample_rate: Some(48000),
            channels: Some(2),
            file_size: 11,
            proxy_path: None,
            thumbnail_path: None,
            waveform_path: None,
            folder: "".into(),
            tags: vec![],
            missing: false,
            created_at: Utc::now().to_rfc3339(),
        };
        db.upsert_asset(&asset).unwrap();

        // Populate cache and clear; source media MUST survive.
        let thumb = paths.thumbnails_dir.join("t.jpg");
        fs::write(&thumb, vec![0u8; 4096]).unwrap();
        let freed = db.clear_cache_bucket("thumbnails").unwrap();
        assert_eq!(freed, 4096);
        assert!(src_media.is_file());

        // Bundle export & import
        let bundle = tmp.join("proj.fbnle");
        db.export_project_bundle(&p.id, &bundle).unwrap();
        let imported = db.import_project_bundle(&bundle).unwrap();
        assert_eq!(imported.name, "Test NLE");

        // Recovery test
        let mut modified = db.get_project(&p.id).unwrap().unwrap();
        modified.name = "Recovered Name".into();
        modified.updated_at = "2099-01-01T00:00:00+00:00".into();
        db.write_recovery_atomic(&modified).unwrap();
        assert!(db.get_project(&p.id).unwrap().unwrap().has_recovery);
        let recovered = db.recover_project(&p.id).unwrap();
        assert_eq!(recovered.name, "Recovered Name");

        let _ = fs::remove_dir_all(&tmp);
    }
}
