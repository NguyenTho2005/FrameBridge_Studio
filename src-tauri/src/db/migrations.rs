use crate::error::AppResult;
use chrono::Utc;
use rusqlite::Connection;
use std::fs;
use std::path::Path;

pub const CURRENT_SCHEMA_VERSION: i64 = 8;

pub fn run_migrations(conn: &Connection, db_path: &Path, backups_dir: &Path) -> AppResult<()> {
    let current = if conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='schema_migrations')",
        [], |row| row.get::<_, bool>(0),
    )? {
        conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get::<_, i64>(0),
        )?
    } else {
        0
    };
    if !(0..=CURRENT_SCHEMA_VERSION).contains(&current) {
        return Err(crate::error::AppError::Conflict(format!(
            "Unsupported database version {current}. Open with a compatible FrameBridge release."
        )));
    }

    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA foreign_keys = ON;
        PRAGMA synchronous = NORMAL;
        CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            applied_at TEXT NOT NULL
        );
        ",
    )?;

    if current < CURRENT_SCHEMA_VERSION && current > 0 && db_path.exists() {
        fs::create_dir_all(backups_dir)?;
        let ts = Utc::now().format("%Y%m%dT%H%M%SZ");
        let nonce = uuid::Uuid::new_v4();
        let backup = backups_dir.join(format!("pre_v{CURRENT_SCHEMA_VERSION}_{ts}_{nonce}.db"));
        // SQLite includes committed pages still present in WAL in this snapshot.
        conn.execute("VACUUM INTO ?1", [backup.to_string_lossy().as_ref()])?;
    }

    if current < 1 {
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS projects (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                root_path TEXT NOT NULL UNIQUE,
                engine_id TEXT NOT NULL DEFAULT 'hyperframes',
                agent_profile_id TEXT,
                model_id TEXT,
                selected_skills_json TEXT NOT NULL DEFAULT '[]',
                archived INTEGER NOT NULL DEFAULT 0,
                template_id TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                last_opened_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS agent_profiles (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                adapter_kind TEXT NOT NULL,
                executable_path TEXT,
                args_json TEXT NOT NULL DEFAULT '[]',
                input_mode TEXT NOT NULL DEFAULT 'arg',
                model_arg_flag TEXT,
                env_json TEXT NOT NULL DEFAULT '{}',
                working_dir_override TEXT,
                timeout_secs INTEGER NOT NULL DEFAULT 300,
                endpoint_url TEXT,
                secret_ref TEXT,
                default_model TEXT,
                last_used_model TEXT,
                manual_models_json TEXT NOT NULL DEFAULT '[]',
                is_default INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS sessions (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                agent_profile_id TEXT,
                external_session_id TEXT,
                title TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS messages (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                role TEXT NOT NULL,
                content TEXT NOT NULL,
                attachments_json TEXT NOT NULL DEFAULT '[]',
                status TEXT NOT NULL DEFAULT 'completed',
                logs_json TEXT NOT NULL DEFAULT '[]',
                changed_files_json TEXT NOT NULL DEFAULT '[]',
                output_path TEXT,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS render_jobs (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                engine_id TEXT NOT NULL,
                quality TEXT NOT NULL,
                entry_file TEXT,
                output_path TEXT,
                status TEXT NOT NULL,
                error TEXT,
                started_at TEXT NOT NULL,
                finished_at TEXT
            );

            CREATE TABLE IF NOT EXISTS project_snapshots (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                reason TEXT NOT NULL,
                manifest_json TEXT NOT NULL DEFAULT '{}',
                snapshot_dir TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS skill_sources (
                id TEXT PRIMARY KEY,
                path TEXT NOT NULL UNIQUE,
                kind TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS script_docs (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL UNIQUE REFERENCES projects(id) ON DELETE CASCADE,
                title TEXT NOT NULL DEFAULT '',
                language TEXT NOT NULL DEFAULT 'en',
                idea TEXT NOT NULL DEFAULT '',
                script_text TEXT NOT NULL DEFAULT '',
                scenes_json TEXT NOT NULL DEFAULT '[]',
                storyboard_json TEXT NOT NULL DEFAULT '[]',
                notes TEXT NOT NULL DEFAULT '',
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS app_preferences (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_sessions_project ON sessions(project_id, updated_at DESC);
            CREATE INDEX IF NOT EXISTS idx_messages_session ON messages(session_id, created_at ASC);
            CREATE INDEX IF NOT EXISTS idx_renders_project ON render_jobs(project_id, started_at DESC);
            CREATE INDEX IF NOT EXISTS idx_snapshots_project ON project_snapshots(project_id, created_at DESC);
            ",
        )?;

        conn.execute(
            "INSERT OR REPLACE INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
            rusqlite::params![1i64, Utc::now().to_rfc3339()],
        )?;
    }

    if current < 2 {
        let migration = conn.unchecked_transaction()?;
        migration.execute(
            "ALTER TABLE agent_profiles ADD COLUMN adapter_options_json TEXT",
            [],
        )?;
        migration.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
            rusqlite::params![2i64, Utc::now().to_rfc3339()],
        )?;
        migration.commit()?;
    }

    if current < 3 {
        // v3: Video Studio (HyperFrames/RAEA) render artifact registry, source revision
        // snapshots, review reports and refinement records. Engine-independent review data.
        let migration = conn.unchecked_transaction()?;
        migration.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS studio_render_artifacts (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                engine_id TEXT NOT NULL,
                quality TEXT NOT NULL,
                render_job_id TEXT,
                output_path TEXT,
                source_revision_id TEXT,
                source_digest TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL,
                error TEXT,
                created_at TEXT NOT NULL,
                finished_at TEXT
            );
            CREATE TABLE IF NOT EXISTS studio_source_revisions (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                parent_id TEXT,
                label TEXT NOT NULL,
                source_digest TEXT NOT NULL,
                manifest_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS studio_review_reports (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                engine_id TEXT NOT NULL,
                source_revision_id TEXT,
                artifact_id TEXT,
                schema_version TEXT NOT NULL,
                report_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS studio_refinements (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                engine_id TEXT NOT NULL,
                status TEXT NOT NULL,
                record_json TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_studio_artifacts_project ON studio_render_artifacts(project_id, created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_studio_revisions_project ON studio_source_revisions(project_id, created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_studio_reports_project ON studio_review_reports(project_id, created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_studio_refinements_project ON studio_refinements(project_id, created_at DESC);
            "
        )?;
        migration.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
            rusqlite::params![3i64, Utc::now().to_rfc3339()],
        )?;
        migration.commit()?;
    }

    if current < 4 {
        // v4: Universal TTS Manager provider configurations & per-project voiceover settings.
        let migration = conn.unchecked_transaction()?;
        migration.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS tts_providers (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                provider_type TEXT NOT NULL,
                schema_version TEXT NOT NULL DEFAULT '1.0',
                config_json TEXT NOT NULL DEFAULT '{}',
                secret_ref TEXT,
                is_default INTEGER NOT NULL DEFAULT 0,
                enabled INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS project_voiceover_settings (
                project_id TEXT PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
                enabled INTEGER NOT NULL DEFAULT 0,
                provider_id TEXT,
                voice_id TEXT,
                language TEXT NOT NULL DEFAULT 'vi-VN',
                speed REAL NOT NULL DEFAULT 1.0,
                pitch REAL NOT NULL DEFAULT 0.0,
                volume REAL NOT NULL DEFAULT 1.0,
                target_duration_secs REAL,
                auto_subtitles INTEGER NOT NULL DEFAULT 1,
                sync_animations INTEGER NOT NULL DEFAULT 1,
                timing_mode TEXT NOT NULL DEFAULT 'voice_driven',
                output_format TEXT NOT NULL DEFAULT 'wav',
                updated_at TEXT NOT NULL
            );
            ",
        )?;
        migration.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
            rusqlite::params![4i64, Utc::now().to_rfc3339()],
        )?;
        migration.commit()?;
    }

    if current < 5 {
        // v5: Audio Studio — managed models, shared workspace refs, voice library, audio assets & settings.
        let migration = conn.unchecked_transaction()?;
        migration.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS audio_models (
                id TEXT PRIMARY KEY,
                engine_id TEXT NOT NULL,
                name TEXT NOT NULL,
                version TEXT NOT NULL,
                revision TEXT NOT NULL,
                model_type TEXT NOT NULL,
                source_kind TEXT NOT NULL,
                install_path TEXT NOT NULL,
                canonical_path TEXT NOT NULL,
                size_bytes INTEGER NOT NULL DEFAULT 0,
                sha256_manifest_json TEXT NOT NULL DEFAULT '{}',
                license TEXT NOT NULL DEFAULT '',
                commercial_ok INTEGER,
                source_repo TEXT,
                status TEXT NOT NULL DEFAULT 'ready',
                metadata_json TEXT NOT NULL DEFAULT '{}',
                installed_at TEXT NOT NULL,
                last_used_at TEXT
            );

            CREATE TABLE IF NOT EXISTS audio_model_refs (
                model_id TEXT NOT NULL REFERENCES audio_models(id) ON DELETE CASCADE,
                workspace_id TEXT NOT NULL,
                created_at TEXT NOT NULL,
                PRIMARY KEY (model_id, workspace_id)
            );

            CREATE TABLE IF NOT EXISTS audio_voices (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                engine_id TEXT NOT NULL,
                compatible_models_json TEXT NOT NULL DEFAULT '[]',
                language TEXT NOT NULL DEFAULT 'vi-VN',
                voice_type TEXT NOT NULL DEFAULT 'preset',
                reference_audio_path TEXT,
                managed_reference INTEGER NOT NULL DEFAULT 0,
                preview_audio_path TEXT,
                description TEXT NOT NULL DEFAULT '',
                tags_json TEXT NOT NULL DEFAULT '[]',
                preset_params_json TEXT NOT NULL DEFAULT '{}',
                favorite INTEGER NOT NULL DEFAULT 0,
                is_default INTEGER NOT NULL DEFAULT 0,
                storage_bytes INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                last_used_at TEXT
            );

            CREATE TABLE IF NOT EXISTS audio_assets (
                id TEXT PRIMARY KEY,
                project_id TEXT,
                name TEXT NOT NULL,
                kind TEXT NOT NULL,
                file_path TEXT NOT NULL,
                engine_id TEXT,
                model_id TEXT,
                voice_id TEXT,
                duration_ms INTEGER NOT NULL DEFAULT 0,
                format TEXT NOT NULL DEFAULT 'wav',
                size_bytes INTEGER NOT NULL DEFAULT 0,
                metadata_json TEXT NOT NULL DEFAULT '{}',
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS audio_settings (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_audio_assets_created ON audio_assets(created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_audio_voices_engine ON audio_voices(engine_id, name ASC);
            ",
        )?;
        migration.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
            rusqlite::params![5i64, Utc::now().to_rfc3339()],
        )?;
        migration.commit()?;
    }

    if current < 6 {
        // v6: Downloaded/discovered project media assets with source & license provenance.
        let migration = conn.unchecked_transaction()?;
        migration.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS project_media_assets (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                source_url TEXT NOT NULL,
                provider_id TEXT NOT NULL DEFAULT '',
                original_filename TEXT NOT NULL,
                local_path TEXT NOT NULL,
                relative_path TEXT NOT NULL,
                mime_type TEXT NOT NULL,
                file_size INTEGER NOT NULL DEFAULT 0,
                width INTEGER,
                height INTEGER,
                duration_secs REAL,
                content_hash TEXT NOT NULL,
                author TEXT,
                license TEXT,
                license_url TEXT,
                attribution TEXT,
                license_verified INTEGER NOT NULL DEFAULT 0,
                commercial_use TEXT NOT NULL DEFAULT 'unknown',
                downloaded_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_project_media_hash ON project_media_assets(project_id, content_hash);
            CREATE INDEX IF NOT EXISTS idx_project_media_rel ON project_media_assets(project_id, relative_path);
            ",
        )?;
        migration.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
            rusqlite::params![6i64, Utc::now().to_rfc3339()],
        )?;
        migration.commit()?;
    }

    if current < 7 {
        let migration = conn.unchecked_transaction()?;
        migration.execute_batch(
            "ALTER TABLE agent_profiles ADD COLUMN deadline_policy_json TEXT;
             CREATE TABLE removed_library_projects (
                 project_id TEXT PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
                 removed_at TEXT NOT NULL
             );",
        )?;
        migration.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
            rusqlite::params![7i64, Utc::now().to_rfc3339()],
        )?;
        migration.commit()?;
    }

    if current < 8 {
        let migration = conn.unchecked_transaction()?;
        migration.execute_batch(
            "ALTER TABLE script_docs ADD COLUMN production_json TEXT NOT NULL DEFAULT '{}';
             CREATE TABLE script_versions (
                 id TEXT PRIMARY KEY,
                 project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                 label TEXT NOT NULL,
                 snapshot_json TEXT NOT NULL,
                 created_at TEXT NOT NULL
             );
             CREATE INDEX script_versions_by_project ON script_versions(project_id, created_at DESC);",
        )?;
        migration.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (8, ?1)",
            [Utc::now().to_rfc3339()],
        )?;
        migration.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod compatibility {
    use super::*;

    #[test]
    fn unknown_schema_cannot_be_treated_as_new_or_recovered() {
        for sql in [
            "CREATE TABLE schema_migrations(version INTEGER); INSERT INTO schema_migrations VALUES(999)",
            "CREATE TABLE schema_migrations(broken TEXT)",
        ] {
            let db = Connection::open_in_memory().unwrap();
            db.execute_batch(sql).unwrap();
            assert!(run_migrations(&db, Path::new("unused"), Path::new("unused")).is_err());
            assert!(db.prepare("SELECT * FROM projects").is_err());
        }
    }
}
