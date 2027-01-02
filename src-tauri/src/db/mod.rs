pub mod production;
pub mod audio;
pub mod migrations;
pub mod models;

use crate::error::{AppError, AppResult};
use crate::paths::{AppPaths, SecretStore};
use chrono::Utc;
use models::*;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAX_STORED_MESSAGE_LOG_LINES: usize = 120;
const MAX_STORED_MESSAGE_LOG_BYTES: usize = 32 * 1024;

fn cap_message_logs<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<String> {
    let all: Vec<&str> = lines.collect();
    let start = all.len().saturating_sub(MAX_STORED_MESSAGE_LOG_LINES);
    let mut kept = Vec::new();
    let mut total_bytes = 0usize;
    for line in all[start..].iter().rev() {
        let len = line.len().min(2048);
        if !kept.is_empty() && total_bytes.saturating_add(len) > MAX_STORED_MESSAGE_LOG_BYTES {
            break;
        }
        total_bytes = total_bytes.saturating_add(len);
        kept.push(if line.len() > 2048 {
            let mut end = 2048;
            while end > 0 && !line.is_char_boundary(end) {
                end -= 1;
            }
            line[..end].to_string()
        } else {
            (*line).to_string()
        });
    }
    kept.reverse();
    kept
}

pub struct Database {
    production: std::sync::Arc<production::Production>,
    conn: Mutex<Connection>,
    pub db_path: PathBuf,
    pub backups_dir: PathBuf,
}

impl Database {
    pub fn open(paths: &AppPaths) -> AppResult<Self> {
        let db = Self::open_for_tools(paths)?;
        db.recover_interrupted_jobs()?;
        Ok(db)
    }

    /// A tool process can connect while the desktop is running and must not run startup recovery.
    pub fn open_for_tools(paths: &AppPaths) -> AppResult<Self> {
        let conn = Connection::open(&paths.db_path)?;
        let _ = conn.execute_batch("PRAGMA cache_size = -8000; PRAGMA temp_store = MEMORY;");
        migrations::run_migrations(&conn, &paths.db_path, &paths.backups_dir)?;

        Ok(Self {
            production: Default::default(),
            conn: Mutex::new(conn),
            db_path: paths.db_path.clone(),
            backups_dir: paths.backups_dir.clone(),
        })
    }

    /// Gently checkpoint WAL and shrink SQLite page cache when idle.
    pub fn maintenance_reclaim(&self) {
        if let Ok(conn) = self.conn.lock() {
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE); PRAGMA shrink_memory;");
        }
    }

    fn lock(&self) -> AppResult<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| AppError::Internal("Database mutex poisoned".into()))
    }

    /// Crash recovery: any agent message or render job left in `running` state
    /// from an unexpected exit is transitioned to `interrupted`.
    pub fn recover_interrupted_jobs(&self) -> AppResult<usize> {
        let conn = self.lock()?;
        let now = Utc::now().to_rfc3339();
        let msg_count = conn.execute(
            "UPDATE messages SET status = 'interrupted' WHERE status IN ('running', 'awaiting_permission')",
            [],
        )?;
        let render_count = conn.execute(
            "UPDATE render_jobs SET status = 'interrupted', finished_at = COALESCE(finished_at, ?1), error = COALESCE(error, 'Interrupted by unexpected application exit') WHERE status IN ('running','queued')",
            params![now],
        )?;
        Ok(msg_count + render_count)
    }

    pub fn create_backup(&self, label: &str) -> AppResult<String> {
        let _conn = self.lock()?;
        fs::create_dir_all(&self.backups_dir)?;
        let ts = Utc::now().format("%Y%m%dT%H%M%SZ");
        let clean_label: String = label
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        let suffix = if clean_label.is_empty() {
            "manual".to_string()
        } else {
            clean_label
        };
        let target = self
            .backups_dir
            .join(format!("framebridge_{suffix}_{ts}.db"));
        fs::copy(&self.db_path, &target)?;
        Ok(target.to_string_lossy().into_owned())
    }

    // ---------- Projects ----------

    pub fn list_projects(
        &self,
        include_archived: bool,
        query: Option<&str>,
    ) -> AppResult<Vec<Project>> {
        self.list_library_projects(include_archived, query, false)
    }

    pub fn list_library_projects(
        &self,
        include_archived: bool,
        query: Option<&str>,
        removed: bool,
    ) -> AppResult<Vec<Project>> {
        let conn = self.lock()?;
        let sql = "
            SELECT id, name, root_path, engine_id, agent_profile_id, model_id,
                   selected_skills_json, archived, template_id, created_at, updated_at, last_opened_at
            FROM projects
            WHERE (?1 = 1 OR archived = 0)
              AND (?2 = EXISTS (
                  SELECT 1 FROM removed_library_projects WHERE project_id = projects.id
              ))
            ORDER BY last_opened_at DESC, updated_at DESC
        ";
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map(params![include_archived, removed], |r| {
            let skills_raw: String = r.get(6)?;
            let selected_skills: Vec<String> =
                serde_json::from_str(&skills_raw).unwrap_or_default();
            Ok(Project {
                id: r.get(0)?,
                name: r.get(1)?,
                root_path: r.get(2)?,
                engine_id: r.get(3)?,
                agent_profile_id: r.get(4)?,
                model_id: r.get(5)?,
                selected_skills,
                archived: r.get::<_, i64>(7)? != 0,
                template_id: r.get(8)?,
                created_at: r.get(9)?,
                updated_at: r.get(10)?,
                last_opened_at: r.get(11)?,
            })
        })?;

        let q_lower = query
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty());
        let mut list = Vec::new();
        for item in rows {
            let p = item?;
            if let Some(ref q) = q_lower {
                if !p.name.to_lowercase().contains(q)
                    && !p.root_path.to_lowercase().contains(q)
                    && !p.engine_id.to_lowercase().contains(q)
                {
                    continue;
                }
            }
            list.push(p);
        }
        Ok(list)
    }

    pub fn set_project_library_removed(&self, project_id: &str, removed: bool) -> AppResult<()> {
        let conn = self.lock()?;
        if removed {
            let active: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM render_jobs WHERE project_id = ?1 AND status IN ('running','queued'))",
                [project_id],
                |row| row.get(0),
            )?;
            if active {
                return Err(AppError::Conflict("Stop the active render before removing this project".into()));
            }
            conn.execute(
                "INSERT OR IGNORE INTO removed_library_projects (project_id, removed_at) VALUES (?1, ?2)",
                params![project_id, Utc::now().to_rfc3339()],
            )?;
        } else {
            conn.execute("DELETE FROM removed_library_projects WHERE project_id = ?1", [project_id])?;
        }
        Ok(())
    }

    pub fn has_active_render_job(&self, project_id: &str) -> AppResult<bool> {
        let conn = self.lock()?;
        let active: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM render_jobs WHERE project_id = ?1 AND status IN ('running','queued'))",
            [project_id],
            |row| row.get(0),
        )?;
        Ok(active)
    }

    pub fn delete_project_record(&self, project_id: &str) -> AppResult<bool> {
        let conn = self.lock()?;
        let rows = conn.execute("DELETE FROM projects WHERE id = ?1", [project_id])?;
        Ok(rows > 0)
    }

    pub fn list_all_projects_including_removed(&self) -> AppResult<Vec<Project>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, name, root_path, engine_id, agent_profile_id, model_id,
                    selected_skills_json, archived, template_id, created_at, updated_at, last_opened_at
             FROM projects
             ORDER BY last_opened_at DESC, updated_at DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            let skills_raw: String = r.get(6)?;
            let selected_skills: Vec<String> =
                serde_json::from_str(&skills_raw).unwrap_or_default();
            Ok(Project {
                id: r.get(0)?,
                name: r.get(1)?,
                root_path: r.get(2)?,
                engine_id: r.get(3)?,
                agent_profile_id: r.get(4)?,
                model_id: r.get(5)?,
                selected_skills,
                archived: r.get::<_, i64>(7)? != 0,
                template_id: r.get(8)?,
                created_at: r.get(9)?,
                updated_at: r.get(10)?,
                last_opened_at: r.get(11)?,
            })
        })?;
        let mut list = Vec::new();
        for item in rows {
            list.push(item?);
        }
        Ok(list)
    }

    pub fn list_project_message_attachments(&self, project_id: &str) -> AppResult<Vec<String>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT m.attachments_json
             FROM messages m
             INNER JOIN sessions s ON s.id = m.session_id
             WHERE s.project_id = ?1 AND m.attachments_json != '[]'",
        )?;
        let rows = stmt.query_map([project_id], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            let raw = row?;
            if let Ok(items) = serde_json::from_str::<Vec<String>>(&raw) {
                out.extend(items);
            }
        }
        Ok(out)
    }

    pub fn list_project_render_outputs(&self, project_id: &str) -> AppResult<Vec<(String, Option<String>)>> {
        let conn = self.lock()?;
        let mut out = Vec::new();
        let mut stmt = conn.prepare(
            "SELECT status, output_path FROM render_jobs WHERE project_id = ?1",
        )?;
        let rows = stmt.query_map([project_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })?;
        for row in rows {
            out.push(row?);
        }
        let mut s_stmt = conn.prepare(
            "SELECT status, output_path FROM studio_render_artifacts WHERE project_id = ?1",
        )?;
        let s_rows = s_stmt.query_map([project_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })?;
        for row in s_rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_project(&self, id: &str) -> AppResult<Option<Project>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, name, root_path, engine_id, agent_profile_id, model_id,
                    selected_skills_json, archived, template_id, created_at, updated_at, last_opened_at
             FROM projects WHERE id = ?1",
            params![id],
            |r| {
                let skills_raw: String = r.get(6)?;
                let selected_skills: Vec<String> =
                    serde_json::from_str(&skills_raw).unwrap_or_default();
                Ok(Project {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    root_path: r.get(2)?,
                    engine_id: r.get(3)?,
                    agent_profile_id: r.get(4)?,
                    model_id: r.get(5)?,
                    selected_skills,
                    archived: r.get::<_, i64>(7)? != 0,
                    template_id: r.get(8)?,
                    created_at: r.get(9)?,
                    updated_at: r.get(10)?,
                    last_opened_at: r.get(11)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn get_project_by_root(&self, root_path: &str) -> AppResult<Option<Project>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, name, root_path, engine_id, agent_profile_id, model_id,
                    selected_skills_json, archived, template_id, created_at, updated_at, last_opened_at
             FROM projects WHERE root_path = ?1",
            params![root_path],
            |r| {
                let skills_raw: String = r.get(6)?;
                let selected_skills: Vec<String> =
                    serde_json::from_str(&skills_raw).unwrap_or_default();
                Ok(Project {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    root_path: r.get(2)?,
                    engine_id: r.get(3)?,
                    agent_profile_id: r.get(4)?,
                    model_id: r.get(5)?,
                    selected_skills,
                    archived: r.get::<_, i64>(7)? != 0,
                    template_id: r.get(8)?,
                    created_at: r.get(9)?,
                    updated_at: r.get(10)?,
                    last_opened_at: r.get(11)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn insert_project(&self, p: &Project) -> AppResult<()> {
        let conn = self.lock()?;
        let skills_json = serde_json::to_string(&p.selected_skills)?;
        conn.execute(
            "INSERT INTO projects (id, name, root_path, engine_id, agent_profile_id, model_id,
                                   selected_skills_json, archived, template_id, created_at, updated_at, last_opened_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                p.id,
                p.name,
                p.root_path,
                p.engine_id,
                p.agent_profile_id,
                p.model_id,
                skills_json,
                if p.archived { 1 } else { 0 },
                p.template_id,
                p.created_at,
                p.updated_at,
                p.last_opened_at,
            ],
        )?;
        Ok(())
    }

    pub fn update_project(&self, p: &Project) -> AppResult<()> {
        let conn = self.lock()?;
        let skills_json = serde_json::to_string(&p.selected_skills)?;
        conn.execute(
            "UPDATE projects
             SET name = ?2, root_path = ?3, engine_id = ?4, agent_profile_id = ?5,
                 model_id = ?6, selected_skills_json = ?7, archived = ?8,
                 updated_at = ?9, last_opened_at = MAX(last_opened_at, ?10)
             WHERE id = ?1",
            params![
                p.id,
                p.name,
                p.root_path,
                p.engine_id,
                p.agent_profile_id,
                p.model_id,
                skills_json,
                if p.archived { 1 } else { 0 },
                p.updated_at,
                p.last_opened_at,
            ],
        )?;
        Ok(())
    }

    pub fn is_registered_project_path(&self, candidate: &Path) -> AppResult<bool> {
        let mut projects = self.list_projects(true, None)?;
        projects.extend(self.list_library_projects(true, None, true)?);
        let Ok(canon_cand) = fs::canonicalize(candidate) else {
            return Ok(false);
        };
        for p in projects {
            if let Ok(canon_root) = fs::canonicalize(&p.root_path) {
                if canon_cand == canon_root || canon_cand.starts_with(&canon_root) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    // ---------- Agent Profiles ----------

    pub fn list_agent_profiles(&self, secrets: &SecretStore) -> AppResult<Vec<AgentProfile>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, name, adapter_kind, executable_path, args_json, input_mode,
                    model_arg_flag, env_json, working_dir_override, timeout_secs,
                    endpoint_url, secret_ref, default_model, last_used_model,
                    manual_models_json, is_default, created_at, updated_at, adapter_options_json, deadline_policy_json
             FROM agent_profiles
             ORDER BY is_default DESC, name ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            let args: Vec<String> =
                serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default();
            let env: BTreeMap<String, String> =
                serde_json::from_str(&r.get::<_, String>(7)?).unwrap_or_default();
            let manual_models: Vec<String> =
                serde_json::from_str(&r.get::<_, String>(14)?).unwrap_or_default();
            let secret_ref: Option<String> = r.get(11)?;
            let has_secret = secret_ref
                .as_deref()
                .map(|k| secrets.has(k))
                .unwrap_or(false);
            Ok(AgentProfile {
                adapter_options: r
                    .get::<_, Option<String>>(18)?
                    .and_then(|value| serde_json::from_str(&value).ok()),
                id: r.get(0)?,
                name: r.get(1)?,
                adapter_kind: r.get(2)?,
                executable_path: r.get(3)?,
                args,
                input_mode: r.get(5)?,
                model_arg_flag: r.get(6)?,
                env,
                working_dir_override: r.get(8)?,
                timeout_secs: r.get::<_, i64>(9)?.max(10) as u64,
                deadline_policy: r.get::<_, Option<String>>(19)?
                    .and_then(|value| serde_json::from_str(&value).ok()),
                endpoint_url: r.get(10)?,
                secret_ref,
                has_secret,
                default_model: r.get(12)?,
                last_used_model: r.get(13)?,
                manual_models,
                is_default: r.get::<_, i64>(15)? != 0,
                created_at: r.get(16)?,
                updated_at: r.get(17)?,
            })
        })?;
        let mut out = Vec::new();
        for item in rows {
            out.push(item?);
        }
        Ok(out)
    }

    pub fn get_agent_profile(
        &self,
        id: &str,
        secrets: &SecretStore,
    ) -> AppResult<Option<AgentProfile>> {
        let profiles = self.list_agent_profiles(secrets)?;
        Ok(profiles.into_iter().find(|p| p.id == id))
    }

    pub fn upsert_agent_profile(&self, profile: &AgentProfile) -> AppResult<()> {
        let conn = self.lock()?;
        if profile.is_default {
            conn.execute("UPDATE agent_profiles SET is_default = 0", [])?;
        }
        let args_json = serde_json::to_string(&profile.args)?;
        let env_json = serde_json::to_string(&profile.env)?;
        let manual_json = serde_json::to_string(&profile.manual_models)?;
        conn.execute(
            "INSERT INTO agent_profiles (
                id, name, adapter_kind, executable_path, args_json, input_mode,
                model_arg_flag, env_json, working_dir_override, timeout_secs,
                endpoint_url, secret_ref, default_model, last_used_model,
                manual_models_json, is_default, created_at, updated_at, adapter_options_json, deadline_policy_json
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                adapter_kind = excluded.adapter_kind,
                executable_path = excluded.executable_path,
                args_json = excluded.args_json,
                input_mode = excluded.input_mode,
                model_arg_flag = excluded.model_arg_flag,
                env_json = excluded.env_json,
                working_dir_override = excluded.working_dir_override,
                timeout_secs = excluded.timeout_secs,
                endpoint_url = excluded.endpoint_url,
                secret_ref = excluded.secret_ref,
                default_model = excluded.default_model,
                last_used_model = excluded.last_used_model,
                manual_models_json = excluded.manual_models_json,
                is_default = excluded.is_default,
                updated_at = excluded.updated_at,
                adapter_options_json = excluded.adapter_options_json,
                deadline_policy_json = excluded.deadline_policy_json",
            params![
                profile.id,
                profile.name,
                profile.adapter_kind,
                profile.executable_path,
                args_json,
                profile.input_mode,
                profile.model_arg_flag,
                env_json,
                profile.working_dir_override,
                profile.timeout_secs as i64,
                profile.endpoint_url,
                profile.secret_ref,
                profile.default_model,
                profile.last_used_model,
                manual_json,
                if profile.is_default { 1 } else { 0 },
                profile.created_at,
                profile.updated_at,
                profile.adapter_options.as_ref().map(serde_json::to_string).transpose()?,
                profile.deadline_policy.as_ref().map(serde_json::to_string).transpose()?,
            ],
        )?;
        Ok(())
    }

    pub fn delete_agent_profile(&self, id: &str, secrets: &SecretStore) -> AppResult<()> {
        if let Some(p) = self.get_agent_profile(id, secrets)? {
            if let Some(ref sref) = p.secret_ref {
                let _ = secrets.delete(sref);
            }
        }
        let conn = self.lock()?;
        conn.execute("DELETE FROM agent_profiles WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn update_agent_last_model(&self, profile_id: &str, model_id: &str) -> AppResult<()> {
        let conn = self.lock()?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE agent_profiles SET last_used_model = ?2, updated_at = ?3 WHERE id = ?1",
            params![profile_id, model_id, now],
        )?;
        Ok(())
    }

    // ---------- Sessions & Messages ----------

    pub fn list_sessions(&self, project_id: &str) -> AppResult<Vec<ChatSession>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, project_id, agent_profile_id, external_session_id, title, created_at, updated_at
             FROM sessions WHERE project_id = ?1 ORDER BY updated_at DESC",
        )?;
        let rows = stmt.query_map(params![project_id], |r| {
            Ok(ChatSession {
                id: r.get(0)?,
                project_id: r.get(1)?,
                agent_profile_id: r.get(2)?,
                external_session_id: r.get(3)?,
                title: r.get(4)?,
                created_at: r.get(5)?,
                updated_at: r.get(6)?,
            })
        })?;
        let mut out = Vec::new();
        for item in rows {
            out.push(item?);
        }
        Ok(out)
    }

    pub fn upsert_session(&self, s: &ChatSession) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO sessions (id, project_id, agent_profile_id, external_session_id, title, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
               agent_profile_id = excluded.agent_profile_id,
               external_session_id = COALESCE(excluded.external_session_id, sessions.external_session_id),
               title = excluded.title,
               updated_at = excluded.updated_at",
            params![
                s.id,
                s.project_id,
                s.agent_profile_id,
                s.external_session_id,
                s.title,
                s.created_at,
                s.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn fork_agent_session(&self, source_id: &str, session: &ChatSession) -> AppResult<()> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let found = tx.execute(
            "INSERT INTO sessions (id, project_id, agent_profile_id, title, created_at, updated_at)
             SELECT ?1, project_id, ?2, title, ?3, ?3 FROM sessions
             WHERE id = ?4 AND project_id = ?5",
            params![session.id, session.agent_profile_id, session.created_at, source_id, session.project_id],
        )?;
        if found != 1 {
            return Err(AppError::NotFound("Conversation does not belong to this project".into()));
        }
        // Save the original brief and recent transcript. Native resume IDs, raw logs,
        // attached files, and permission grants belong to the source session.
        tx.execute(
            "INSERT INTO messages (id, session_id, role, content, status, changed_files_json, output_path, logs_json, created_at)
             SELECT lower(hex(randomblob(16))), ?1, role, substr(content, 1, 16000), status,
                    changed_files_json, output_path,
                    CASE WHEN EXISTS (
                        SELECT 1 FROM json_each(CASE WHEN json_valid(logs_json) THEN logs_json ELSE '[]' END)
                        WHERE (substr(value, 1, 7) = '[skill]' AND value NOT LIKE '%(chat mode:%')
                           OR substr(value, 1, 6) = '[tool]'
                    ) THEN '[\"[tool] Prior agent performed production work\"]' ELSE '[]' END,
                    created_at
             FROM messages WHERE session_id = ?2 AND role IN ('user', 'assistant') AND status != 'running'
               AND (id IN (SELECT id FROM messages WHERE session_id = ?2 AND role IN ('user', 'assistant')
                          AND status != 'running' ORDER BY created_at DESC, rowid DESC LIMIT 40)
                 OR id = (SELECT id FROM messages WHERE session_id = ?2 AND role = 'user' AND status = 'completed'
                          ORDER BY created_at, rowid LIMIT 1))
             ORDER BY created_at, rowid",
            params![session.id, source_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn recent_conversation(
        &self,
        session_id: &str,
        excluding: &str,
    ) -> AppResult<Vec<(String, String)>> {
        let conn = self.lock()?;
        let mut query = conn.prepare(
            "SELECT role, substr(content, 1, 1500), status FROM messages
             WHERE session_id = ?1 AND id != ?2
             AND status IN ('completed', 'incomplete', 'cancelled', 'interrupted') AND trim(content) != ''
             AND role IN ('user', 'assistant') ORDER BY created_at DESC, rowid DESC LIMIT 6",
        )?;
        let mut messages = query
            .query_map(params![session_id, excluding], |row| {
                let content: String = row.get(1)?;
                let status: String = row.get(2)?;
                Ok((row.get(0)?, if status == "completed" { content } else { format!("[{status}] {content}") }))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        messages.reverse();
        Ok(messages)
    }

    pub fn list_messages(&self, session_id: &str) -> AppResult<Vec<ChatMessage>> {
        self.message_page(session_id, None, -1)
    }

    // Only user messages, never provider output, can supply the original brief.
    pub fn recent_user_briefs(&self, session: &str, excluding: &str) -> AppResult<Vec<String>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT substr(content, 1, 1800) FROM messages
             WHERE session_id=?1 AND id!=?2 AND role='user' AND status='completed'
             ORDER BY created_at DESC, rowid DESC LIMIT 20",
        )?;
        let rows = stmt.query_map(params![session, excluding], |row| row.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn has_production_history(&self, session_id: &str) -> AppResult<bool> {
        Ok(self.lock()?.query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE session_id=?1 AND
             (json_array_length(CASE WHEN json_valid(changed_files_json) THEN changed_files_json ELSE '[]' END)>0
              OR EXISTS(SELECT 1 FROM json_each(CASE WHEN json_valid(logs_json) THEN logs_json ELSE '[]' END)
                        WHERE (substr(value,1,7)='[skill]' AND value NOT LIKE '%(chat mode:%') OR substr(value,1,6)='[tool]')))",
            [session_id], |row| row.get(0),
        )?)
    }

    pub fn message_page(&self, session_id: &str, before: Option<&str>, limit: i64) -> AppResult<Vec<ChatMessage>> {
        let conn = self.lock()?;
        // rowid breaks timestamp ties without ordering randomly generated IDs.
        let mut stmt = conn.prepare(
            "SELECT id, session_id, role, content, attachments_json, status, logs_json, changed_files_json, output_path, created_at
             FROM messages WHERE session_id = ?1 AND (?2 IS NULL OR (created_at,rowid) <
                (SELECT created_at,rowid FROM messages WHERE session_id=?1 AND id=?2))
             ORDER BY created_at DESC, rowid DESC LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![session_id,before,limit], |r| {
            Ok(ChatMessage {
                id: r.get(0)?,
                session_id: r.get(1)?,
                role: r.get(2)?,
                content: r.get(3)?,
                attachments: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
                status: r.get(5)?,
                logs: serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_default(),
                changed_files: serde_json::from_str(&r.get::<_, String>(7)?).unwrap_or_default(),
                output_path: r.get(8)?,
                created_at: r.get(9)?,
            })
        })?;
        let mut out = Vec::new();
        for item in rows {
            out.push(item?);
        }
        out.reverse();
        Ok(out)
    }

    pub fn checkpoint_agent_message(
        &self, id: &str, session: &str, content: &str, logs: &std::collections::VecDeque<String>,
    ) -> AppResult<()> {
        let capped = cap_message_logs(logs.iter().map(String::as_str));
        let encoded = serde_json::to_string(&capped)?;
        let changed = self.lock()?.execute(
            "UPDATE messages SET content=?1, logs_json=?2 WHERE id=?3 AND session_id=?4
             AND role='assistant' AND status='running'",
            params![content, encoded, id, session],
        )?;
        if changed == 0 {
            return Err(AppError::Conflict("Agent message is no longer active".into()));
        }
        Ok(())
    }

    pub fn upsert_message(&self, m: &ChatMessage) -> AppResult<()> {
        let capped_logs = cap_message_logs(m.logs.iter().map(String::as_str));
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO messages (id, session_id, role, content, attachments_json, status, logs_json, changed_files_json, output_path, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(id) DO UPDATE SET
               content = excluded.content,
               status = excluded.status,
               logs_json = excluded.logs_json,
               changed_files_json = excluded.changed_files_json,
               output_path = excluded.output_path",
            params![
                m.id,
                m.session_id,
                m.role,
                m.content,
                serde_json::to_string(&m.attachments)?,
                m.status,
                serde_json::to_string(&capped_logs)?,
                serde_json::to_string(&m.changed_files)?,
                m.output_path,
                m.created_at,
            ],
        )?;
        Ok(())
    }

    // ---------- Render Jobs ----------

    pub fn upsert_render_job(&self, job: &RenderJobRecord) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO render_jobs (id, project_id, engine_id, quality, entry_file, output_path, status, error, started_at, finished_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(id) DO UPDATE SET
               output_path = excluded.output_path,
               status = excluded.status,
               error = excluded.error,
               finished_at = excluded.finished_at",
            params![
                job.id,
                job.project_id,
                job.engine_id,
                job.quality,
                job.entry_file,
                job.output_path,
                job.status,
                job.error,
                job.started_at,
                job.finished_at,
            ],
        )?;
        Ok(())
    }

    pub fn list_render_jobs(&self, project_id: &str) -> AppResult<Vec<RenderJobRecord>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, project_id, engine_id, quality, entry_file, output_path, status, error, started_at, finished_at
             FROM render_jobs WHERE project_id = ?1 ORDER BY started_at DESC LIMIT 50",
        )?;
        let rows = stmt.query_map(params![project_id], |r| {
            Ok(RenderJobRecord {
                id: r.get(0)?,
                project_id: r.get(1)?,
                engine_id: r.get(2)?,
                quality: r.get(3)?,
                entry_file: r.get(4)?,
                output_path: r.get(5)?,
                status: r.get(6)?,
                error: r.get(7)?,
                started_at: r.get(8)?,
                finished_at: r.get(9)?,
            })
        })?;
        let mut out = Vec::new();
        for item in rows {
            out.push(item?);
        }
        Ok(out)
    }

    // ---------- Snapshots ----------

    pub fn insert_snapshot(&self, snap: &ProjectSnapshot, manifest_json: &str) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO project_snapshots (id, project_id, reason, manifest_json, snapshot_dir, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                snap.id,
                snap.project_id,
                snap.reason,
                manifest_json,
                snap.snapshot_dir,
                snap.created_at,
            ],
        )?;
        Ok(())
    }

    pub fn list_snapshots(&self, project_id: &str) -> AppResult<Vec<ProjectSnapshot>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, project_id, reason, manifest_json, snapshot_dir, created_at
             FROM project_snapshots WHERE project_id = ?1 ORDER BY created_at DESC LIMIT 30",
        )?;
        let rows = stmt.query_map(params![project_id], |r| {
            let manifest: serde_json::Value =
                serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default();
            let file_count = manifest
                .get("files")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            Ok(ProjectSnapshot {
                id: r.get(0)?,
                project_id: r.get(1)?,
                reason: r.get(2)?,
                file_count,
                snapshot_dir: r.get(4)?,
                created_at: r.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for item in rows {
            out.push(item?);
        }
        Ok(out)
    }

    // ---------- Skill Sources ----------

    pub fn list_skill_sources(&self) -> AppResult<Vec<SkillSource>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, path, kind, enabled, created_at FROM skill_sources ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(SkillSource {
                id: r.get(0)?,
                path: r.get(1)?,
                kind: r.get(2)?,
                enabled: r.get::<_, i64>(3)? != 0,
                created_at: r.get(4)?,
            })
        })?;
        let mut out = Vec::new();
        for item in rows {
            out.push(item?);
        }
        Ok(out)
    }

    pub fn add_skill_source(&self, src: &SkillSource) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO skill_sources (id, path, kind, enabled, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(path) DO UPDATE SET enabled = excluded.enabled",
            params![
                src.id,
                src.path,
                src.kind,
                if src.enabled { 1 } else { 0 },
                src.created_at
            ],
        )?;
        Ok(())
    }

    pub fn remove_skill_source(&self, id: &str) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute("DELETE FROM skill_sources WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ---------- Script Docs ----------

    pub fn get_script_doc(&self, project_id: &str) -> AppResult<Option<ScriptDoc>> {
        let conn = self.lock()?;
        Self::read_script_doc(&conn, project_id)
    }

    fn read_script_doc(conn: &Connection, project_id: &str) -> AppResult<Option<ScriptDoc>> {
        conn.query_row(
            "SELECT id, project_id, title, language, idea, script_text, scenes_json, storyboard_json, notes, updated_at, production_json
             FROM script_docs WHERE project_id = ?1",
            params![project_id],
            |r| {
                Ok(ScriptDoc {
                    id: r.get(0)?,
                    project_id: r.get(1)?,
                    title: r.get(2)?,
                    language: r.get(3)?,
                    idea: r.get(4)?,
                    script_text: r.get(5)?,
                    scenes: serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_default(),
                    storyboard: serde_json::from_str(&r.get::<_, String>(7)?).unwrap_or_default(),
                    notes: r.get(8)?,
                    updated_at: r.get(9)?,
                    production: serde_json::from_str(&r.get::<_, String>(10)?)
                        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(10, rusqlite::types::Type::Text, Box::new(error)))?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn upsert_script_doc(&self, doc: &ScriptDoc) -> AppResult<()> {
        let conn = self.lock()?;
        Self::write_script_doc(&conn, doc)
    }

    fn write_script_doc(conn: &Connection, doc: &ScriptDoc) -> AppResult<()> {
        conn.execute(
            "INSERT INTO script_docs (id, project_id, title, language, idea, script_text, scenes_json, storyboard_json, notes, updated_at, production_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(project_id) DO UPDATE SET
               title = excluded.title,
               language = excluded.language,
               idea = excluded.idea,
               script_text = excluded.script_text,
               scenes_json = excluded.scenes_json,
               storyboard_json = excluded.storyboard_json,
               notes = excluded.notes,
               updated_at = excluded.updated_at,
               production_json = excluded.production_json",
            params![
                doc.id,
                doc.project_id,
                doc.title,
                doc.language,
                doc.idea,
                doc.script_text,
                serde_json::to_string(&doc.scenes)?,
                serde_json::to_string(&doc.storyboard)?,
                doc.notes,
                doc.updated_at,
                serde_json::to_string(&doc.production)?,
            ],
        )?;
        Ok(())
    }

    pub fn save_script_revision(
        &self, mut doc: ScriptDoc, expected_revision: Option<&str>, snapshot_label: Option<&str>,
    ) -> AppResult<ScriptDoc> {
        let mut conn = self.lock()?;
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let current = Self::read_script_doc(&tx, &doc.project_id)?;
        let revision = current.as_ref().map_or("", |saved| &saved.updated_at);
        if expected_revision.is_some_and(|expected| expected != revision) {
            return Err(AppError::Conflict("Script revision changed. Reload or export your draft before applying edits.".into()));
        }
        if let Some(previous) = current {
            doc.id = previous.id.clone();
            if let Some(label) = snapshot_label {
                Self::insert_script_version(&tx, &previous, label)?;
            }
        }
        Self::write_script_doc(&tx, &doc)?;
        tx.commit()?;
        Ok(doc)
    }

    fn insert_script_version(conn: &Connection, doc: &ScriptDoc, label: &str) -> AppResult<()> {
        conn.execute(
            "INSERT INTO script_versions (id, project_id, label, snapshot_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![uuid::Uuid::new_v4().to_string(), doc.project_id, label,
                serde_json::to_string(doc)?, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn list_script_versions(&self, project_id: &str, offset: u32) -> AppResult<Vec<ScriptVersion>> {
        let conn = self.lock()?;
        let mut query = conn.prepare(
            "SELECT id, label, created_at FROM script_versions WHERE project_id = ?1
             ORDER BY created_at DESC, rowid DESC LIMIT 30 OFFSET ?2",
        )?;
        let rows = query.query_map(params![project_id, offset], |row| {
            Ok(ScriptVersion { id: row.get(0)?, label: row.get(1)?, created_at: row.get(2)? })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn get_script_version(&self, project_id: &str, id: &str) -> AppResult<ScriptDoc> {
        let conn = self.lock()?;
        let json: String = conn.query_row(
            "SELECT snapshot_json FROM script_versions WHERE project_id = ?1 AND id = ?2",
            params![project_id, id], |row| row.get(0),
        ).optional()?.ok_or_else(|| AppError::NotFound("Script version not found".into()))?;
        Ok(serde_json::from_str(&json)?)
    }

    // ---------- App Preferences ----------

    pub fn get_preference(&self, key: &str) -> AppResult<Option<serde_json::Value>> {
        let conn = self.lock()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM app_preferences WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?;
        match raw {
            Some(s) => Ok(Some(serde_json::from_str(&s)?)),
            None => Ok(None),
        }
    }

    pub fn set_preference(&self, key: &str, value: &serde_json::Value) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO app_preferences (key, value_json, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
            params![key, serde_json::to_string(value)?, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_paths() -> (PathBuf, AppPaths) {
        let base = std::env::temp_dir().join(format!("fb_db_test_{}", uuid::Uuid::new_v4()));
        let paths = AppPaths::from_roots(base.join("data"), base.join("config")).unwrap();
        (base, paths)
    }

    #[test]
    fn migrations_project_crud_and_crash_recovery() {
        let (base, paths) = temp_paths();
        let db = Database::open(&paths).unwrap();
        let now = Utc::now().to_rfc3339();

        let proj_dir = paths.projects_dir.join("demo");
        fs::create_dir_all(&proj_dir).unwrap();

        let p = Project {
            id: "p1".into(),
            name: "Demo Video".into(),
            root_path: proj_dir.to_string_lossy().into_owned(),
            engine_id: "hyperframes".into(),
            agent_profile_id: None,
            model_id: None,
            selected_skills: vec!["mech-pixel".into()],
            archived: false,
            template_id: Some("blank-hyperframes".into()),
            created_at: now.clone(),
            updated_at: now.clone(),
            last_opened_at: now.clone(),
        };
        db.insert_project(&p).unwrap();

        let list = db.list_projects(false, Some("demo")).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].selected_skills, vec!["mech-pixel".to_string()]);

        db.upsert_session(&ChatSession {
            id: "conversation".into(),
            project_id: p.id.clone(),
            agent_profile_id: None,
            external_session_id: Some("native-session".into()),
            title: "Interrupted turn".into(),
            created_at: now.clone(),
            updated_at: now.clone(),
        }).unwrap();
        db.upsert_message(&ChatMessage {
            id: "turn".into(),
            session_id: "conversation".into(),
            role: "assistant".into(),
            content: String::new(),
            status: "running".into(),
            attachments: vec![],
            logs: vec![],
            changed_files: vec![],
            output_path: None,
            created_at: now.clone(),
        }).unwrap();
        let logs = std::collections::VecDeque::from(["[tool result] imported".to_owned()]);
        assert!(db.checkpoint_agent_message("turn", "other", "wrong", &logs).is_err());
        db.checkpoint_agent_message("turn", "conversation", "Đã nhập", &logs).unwrap();

        // Simulate running render job before crash
        let job = RenderJobRecord {
            id: "r1".into(),
            project_id: "p1".into(),
            engine_id: "hyperframes".into(),
            quality: "draft".into(),
            entry_file: None,
            output_path: None,
            status: "running".into(),
            error: None,
            started_at: now.clone(),
            finished_at: None,
        };
        db.upsert_render_job(&job).unwrap();
        drop(db);

        // Reopen DB triggers crash recovery
        let db2 = Database::open(&paths).unwrap();
        let jobs = db2.list_render_jobs("p1").unwrap();
        assert_eq!(jobs[0].status, "interrupted");

        let restored = db2.list_messages("conversation").unwrap();
        assert_eq!(restored[0].status, "interrupted");
        assert_eq!(restored[0].content, "Đã nhập");
        assert_eq!(restored[0].logs, ["[tool result] imported"]);
        assert_eq!(db2.list_sessions("p1").unwrap()[0].external_session_id.as_deref(), Some("native-session"));
        assert!(db2.checkpoint_agent_message("turn", "conversation", "late", &logs).is_err());

        assert!(!db2.has_production_history("conversation").unwrap());
        let mut next = restored[0].clone();
        for i in 0..165 {
            next.id = format!("t{i}");
            next.logs = if i == 0 { vec!["[tool] imported".into()] } else { vec![] };
            db2.upsert_message(&next).unwrap();
        }
        let page = db2.message_page("conversation", None, 81).unwrap();
        assert_eq!(page.len(), 81);
        assert_eq!(page[0].id, "t84");
        let older = db2.message_page("conversation", Some(&page[1].id), 81).unwrap();
        assert_eq!(older.last().unwrap().id, "t84");
        assert!(db2.message_page("conversation", Some("unknown"), 81).unwrap().is_empty());
        assert!(db2.has_production_history("conversation").unwrap());
        assert!(!db2.has_production_history("another").unwrap());

        next.role = "user".into();
        next.status = "completed".into();
        next.id = "brief".into();
        next.content = "Dựng phim với skill diorama".into();
        db2.upsert_message(&next).unwrap();
        assert_eq!(db2.recent_user_briefs("conversation", "current").unwrap(), [next.content]);
        assert!(db2.recent_user_briefs("conversation", "brief").unwrap().is_empty());
        assert!(db2.recent_user_briefs("other", "current").unwrap().is_empty());

        // Hand off a cancelled turn with progress to a different provider.
        next.id = "latest-progress".into();
        next.role = "assistant".into();
        next.status = "cancelled".into();
        next.content = "Cảnh 1 xong, cảnh 2 cần kiểm tra.".into();
        next.logs = vec!["[tool] private driver details".into()];
        next.attachments = vec!["private-attachment.png".into()];
        next.changed_files = vec!["compositions/main.tsx".into()];
        db2.upsert_message(&next).unwrap();
        let fork = ChatSession {
            id: "handoff".into(),
            project_id: p.id.clone(),
            agent_profile_id: Some("new-provider".into()),
            external_session_id: None,
            title: "Interrupted turn".into(),
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        let foreign = ChatSession { project_id: "another-project".into(), ..fork.clone() };
        assert!(db2.fork_agent_session("conversation", &foreign).is_err());
        db2.fork_agent_session("conversation", &fork).unwrap();
        let forked = db2.list_messages(&fork.id).unwrap();
        assert_eq!(forked.len(), 40);
        let copied = forked.last().unwrap();
        assert_eq!(copied.content, next.content);
        assert_eq!(copied.changed_files, next.changed_files);
        assert_eq!(copied.status, "cancelled");
        assert!(copied.attachments.is_empty());
        assert!(!copied.logs.iter().any(|line| line.contains("private")));
        assert!(db2.has_production_history(&fork.id).unwrap());
        assert_eq!(db2.recent_conversation(&fork.id, "current").unwrap().last().unwrap().1,
                   format!("[cancelled] {}", next.content));
        let sessions = db2.list_sessions(&p.id).unwrap();
        let new_session = sessions.iter().find(|session| session.id == fork.id).unwrap();
        assert_eq!(new_session.agent_profile_id, fork.agent_profile_id);
        assert_eq!(new_session.external_session_id, None);
        assert_eq!(db2.list_messages("conversation").unwrap().last().unwrap().id, next.id);

        let backup_path = db2.create_backup("unit").unwrap();
        assert!(Path::new(&backup_path).exists());

        let script = ScriptDoc {
            id: "script".into(), project_id: p.id.clone(), title: "Tiền kỳ".into(),
            idea: "Mở đầu".into(), language: "vi".into(), script_text: "Lời thoại".into(),
            scenes: vec![], storyboard: vec![], notes: String::new(),
            production: ScriptProduction { hook: "Một câu hỏi".into(), ..Default::default() },
            updated_at: "revision-1".into(),
        };
        db2.save_script_revision(script.clone(), Some(""), None).unwrap();
        let next = ScriptDoc { script_text: "Bản tiếp theo".into(), updated_at: "revision-2".into(), ..script };
        assert!(db2.save_script_revision(next.clone(), Some(""), None).is_err());
        let saved = db2.save_script_revision(next, Some("revision-1"), Some("Before revision")).unwrap();
        let versions = db2.list_script_versions(&p.id, 0).unwrap();
        assert_eq!(versions.len(), 1);
        assert_eq!(db2.get_script_version(&p.id, &versions[0].id).unwrap().script_text, "Lời thoại");
        assert!(db2.get_script_version("foreign-project", &versions[0].id).is_err());
        assert_eq!(saved.production.hook, "Một câu hỏi");

        let _ = fs::remove_dir_all(&base);
    }
}

// ---------- Studio Review: artifact registry, source revisions, reports, refinements ----------

impl Database {
    #[allow(clippy::too_many_arguments)]
    pub fn studio_upsert_artifact(
        &self,
        id: &str,
        project_id: &str,
        engine_id: &str,
        quality: &str,
        render_job_id: Option<&str>,
        output_path: Option<&str>,
        source_revision_id: Option<&str>,
        source_digest: &str,
        status: &str,
        created_at: &str,
        finished_at: Option<&str>,
    ) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO studio_render_artifacts
             (id, project_id, engine_id, quality, render_job_id, output_path, source_revision_id, source_digest, status, created_at, finished_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
                output_path = COALESCE(excluded.output_path, studio_render_artifacts.output_path),
                status = excluded.status,
                finished_at = excluded.finished_at,
                render_job_id = COALESCE(excluded.render_job_id, studio_render_artifacts.render_job_id)",
            params![id, project_id, engine_id, quality, render_job_id, output_path, source_revision_id, source_digest, status, created_at, finished_at],
        )?;
        Ok(())
    }

    pub fn studio_update_artifact_status(
        &self,
        id: &str,
        status: &str,
        output_path: Option<&str>,
        error: Option<&str>,
        finished_at: Option<&str>,
    ) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE studio_render_artifacts SET status = ?2, output_path = COALESCE(?3, output_path), error = ?4, finished_at = COALESCE(?5, finished_at) WHERE id = ?1",
            params![id, status, output_path, error, finished_at],
        )?;
        Ok(())
    }

    pub fn studio_get_artifact(&self, id: &str) -> AppResult<Option<serde_json::Value>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, project_id, engine_id, quality, render_job_id, output_path, source_revision_id, source_digest, status, error, created_at, finished_at
             FROM studio_render_artifacts WHERE id = ?1",
            params![id],
            |r| {
                Ok(serde_json::json!({
                    "id": r.get::<_, String>(0)?,
                    "projectId": r.get::<_, String>(1)?,
                    "engineId": r.get::<_, String>(2)?,
                    "quality": r.get::<_, String>(3)?,
                    "renderJobId": r.get::<_, Option<String>>(4)?,
                    "outputPath": r.get::<_, Option<String>>(5)?,
                    "sourceRevisionId": r.get::<_, Option<String>>(6)?,
                    "sourceDigest": r.get::<_, String>(7)?,
                    "status": r.get::<_, String>(8)?,
                    "error": r.get::<_, Option<String>>(9)?,
                    "createdAt": r.get::<_, String>(10)?,
                    "finishedAt": r.get::<_, Option<String>>(11)?,
                }))
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn studio_list_artifacts(&self, project_id: &str) -> AppResult<Vec<serde_json::Value>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, project_id, engine_id, quality, render_job_id, output_path, source_revision_id, source_digest, status, error, created_at, finished_at
             FROM studio_render_artifacts WHERE project_id = ?1 ORDER BY created_at DESC LIMIT 100",
        )?;
        let rows = stmt.query_map(params![project_id], |r| {
            Ok(serde_json::json!({
                "id": r.get::<_, String>(0)?,
                "projectId": r.get::<_, String>(1)?,
                "engineId": r.get::<_, String>(2)?,
                "quality": r.get::<_, String>(3)?,
                "renderJobId": r.get::<_, Option<String>>(4)?,
                "outputPath": r.get::<_, Option<String>>(5)?,
                "sourceRevisionId": r.get::<_, Option<String>>(6)?,
                "sourceDigest": r.get::<_, String>(7)?,
                "status": r.get::<_, String>(8)?,
                "error": r.get::<_, Option<String>>(9)?,
                "createdAt": r.get::<_, String>(10)?,
                "finishedAt": r.get::<_, Option<String>>(11)?,
            }))
        })?;
        let mut out = Vec::new();
        for row in rows { out.push(row?); }
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn studio_insert_source_revision(
        &self,
        id: &str,
        project_id: &str,
        parent_id: Option<&str>,
        label: &str,
        source_digest: &str,
        manifest_json: &str,
        created_at: &str,
    ) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO studio_source_revisions (id, project_id, parent_id, label, source_digest, manifest_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, project_id, parent_id, label, source_digest, manifest_json, created_at],
        )?;
        Ok(())
    }

    pub fn studio_get_source_revision(&self, id: &str) -> AppResult<Option<serde_json::Value>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, project_id, parent_id, label, source_digest, manifest_json, created_at FROM studio_source_revisions WHERE id = ?1",
            params![id],
            |r| {
                let manifest_raw: String = r.get(5)?;
                let manifest: serde_json::Value = serde_json::from_str(&manifest_raw).unwrap_or(serde_json::Value::Null);
                Ok(serde_json::json!({
                    "id": r.get::<_, String>(0)?,
                    "projectId": r.get::<_, String>(1)?,
                    "parentId": r.get::<_, Option<String>>(2)?,
                    "label": r.get::<_, String>(3)?,
                    "sourceDigest": r.get::<_, String>(4)?,
                    "manifest": manifest,
                    "createdAt": r.get::<_, String>(6)?,
                }))
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn studio_list_source_revisions(&self, project_id: &str) -> AppResult<Vec<serde_json::Value>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, project_id, parent_id, label, source_digest, manifest_json, created_at FROM studio_source_revisions WHERE project_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 100",
        )?;
        let rows = stmt.query_map(params![project_id], |r| {
            let manifest_raw: String = r.get(5)?;
            let manifest: serde_json::Value = serde_json::from_str(&manifest_raw).unwrap_or(serde_json::Value::Null);
            Ok(serde_json::json!({
                "id": r.get::<_, String>(0)?,
                "projectId": r.get::<_, String>(1)?,
                "parentId": r.get::<_, Option<String>>(2)?,
                "label": r.get::<_, String>(3)?,
                "sourceDigest": r.get::<_, String>(4)?,
                "manifest": manifest,
                "createdAt": r.get::<_, String>(6)?,
            }))
        })?;
        let mut out = Vec::new();
        for row in rows { out.push(row?); }
        Ok(out)
    }

    pub fn studio_find_revision_by_digest(&self, project_id: &str, digest: &str) -> AppResult<Option<serde_json::Value>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, project_id, parent_id, label, source_digest, manifest_json, created_at FROM studio_source_revisions WHERE project_id = ?1 AND source_digest = ?2 ORDER BY created_at DESC, rowid DESC LIMIT 1",
            params![project_id, digest],
            |r| {
                let manifest_raw: String = r.get(5)?;
                let manifest: serde_json::Value = serde_json::from_str(&manifest_raw).unwrap_or(serde_json::Value::Null);
                Ok(serde_json::json!({
                    "id": r.get::<_, String>(0)?,
                    "projectId": r.get::<_, String>(1)?,
                    "parentId": r.get::<_, Option<String>>(2)?,
                    "label": r.get::<_, String>(3)?,
                    "sourceDigest": r.get::<_, String>(4)?,
                    "manifest": manifest,
                    "createdAt": r.get::<_, String>(6)?,
                }))
            },
        )
        .optional()
        .map_err(Into::into)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn studio_save_report(
        &self,
        id: &str,
        project_id: &str,
        engine_id: &str,
        source_revision_id: Option<&str>,
        artifact_id: Option<&str>,
        schema_version: &str,
        report_json: &str,
        created_at: &str,
    ) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR REPLACE INTO studio_review_reports (id, project_id, engine_id, source_revision_id, artifact_id, schema_version, report_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![id, project_id, engine_id, source_revision_id, artifact_id, schema_version, report_json, created_at],
        )?;
        Ok(())
    }

    pub fn studio_list_reports(&self, project_id: &str) -> AppResult<Vec<serde_json::Value>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT report_json FROM studio_review_reports WHERE project_id = ?1 ORDER BY created_at DESC LIMIT 100",
        )?;
        let rows = stmt.query_map(params![project_id], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            if let Ok(raw) = row {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) { out.push(val); }
            }
        }
        Ok(out)
    }

    pub fn studio_get_report(&self, id: &str) -> AppResult<Option<serde_json::Value>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT report_json FROM studio_review_reports WHERE id = ?1",
            params![id],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(AppError::from)
        .and_then(|opt| match opt {
            Some(raw) => Ok(Some(serde_json::from_str(&raw)?)),
            None => Ok(None),
        })
    }

    pub fn studio_save_refinement(
        &self,
        id: &str,
        project_id: &str,
        engine_id: &str,
        status: &str,
        record_json: &str,
        created_at: &str,
        updated_at: &str,
    ) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO studio_refinements (id, project_id, engine_id, status, record_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET status = excluded.status, record_json = excluded.record_json, updated_at = excluded.updated_at",
            params![id, project_id, engine_id, status, record_json, created_at, updated_at],
        )?;
        Ok(())
    }

    pub fn studio_list_refinements(&self, project_id: &str) -> AppResult<Vec<serde_json::Value>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT record_json FROM studio_refinements WHERE project_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 100",
        )?;
        let rows = stmt.query_map(params![project_id], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            if let Ok(raw) = row {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) { out.push(val); }
            }
        }
        Ok(out)
    }

    pub fn studio_get_refinement(&self, id: &str) -> AppResult<Option<serde_json::Value>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT record_json FROM studio_refinements WHERE id = ?1",
            params![id],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(AppError::from)
        .and_then(|opt| match opt {
            Some(raw) => Ok(Some(serde_json::from_str(&raw)?)),
            None => Ok(None),
        })
    }
}

impl Database {
    // ---------- Universal TTS Providers & Voiceover Settings ----------

    pub fn list_tts_providers(
        &self,
        secrets: &SecretStore,
    ) -> AppResult<Vec<crate::tts::types::TtsProviderConfig>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, name, provider_type, schema_version, config_json, secret_ref, is_default, enabled, created_at, updated_at
             FROM tts_providers
             ORDER BY is_default DESC, name ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            let id: String = r.get(0)?;
            let name: String = r.get(1)?;
            let provider_type: String = r.get(2)?;
            let schema_version: String = r.get(3)?;
            let config_json: String = r.get(4)?;
            let secret_ref: Option<String> = r.get(5)?;
            let is_default = r.get::<_, i64>(6)? != 0;
            let enabled = r.get::<_, i64>(7)? != 0;
            let created_at: String = r.get(8)?;
            let updated_at: String = r.get(9)?;
            let mut cfg: crate::tts::types::TtsProviderConfig =
                serde_json::from_str(&config_json).unwrap_or_else(|_| {
                    crate::tts::types::TtsProviderConfig {
                        id: id.clone(),
                        name: name.clone(),
                        provider_type: provider_type.clone(),
                        schema_version: schema_version.clone(),
                        endpoint_url: None,
                        executable_path: None,
                        working_dir: None,
                        args_template: vec![],
                        voice_list_args: vec![],
                        model_path: None,
                        start_command: vec![],
                        stop_command: vec![],
                        start_stop_approved: false,
                        external_transfer_approved: false,
                        voice_clone_consent: false,
                        timeout_secs: 120,
                        default_voice: None,
                        default_language: "vi-VN".into(),
                        output_format: "wav".into(),
                        extra_headers: BTreeMap::new(),
                        auth_header: None,
                        secret_ref: secret_ref.clone(),
                        has_secret: false,
                        is_default,
                        enabled,
                        created_at: created_at.clone(),
                        updated_at: updated_at.clone(),
                    }
                });
            cfg.id = id;
            cfg.name = name;
            cfg.provider_type = provider_type;
            cfg.schema_version = schema_version;
            cfg.has_secret = secret_ref.as_deref().is_some_and(|k| secrets.has(k));
            cfg.secret_ref = secret_ref;
            cfg.is_default = is_default;
            cfg.enabled = enabled;
            cfg.created_at = created_at;
            cfg.updated_at = updated_at;
            Ok(cfg)
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_tts_provider(
        &self,
        id: &str,
        secrets: &SecretStore,
    ) -> AppResult<Option<crate::tts::types::TtsProviderConfig>> {
        Ok(self.list_tts_providers(secrets)?.into_iter().find(|p| p.id == id))
    }

    pub fn upsert_tts_provider(&self, cfg: &crate::tts::types::TtsProviderConfig) -> AppResult<()> {
        let conn = self.lock()?;
        if cfg.is_default {
            conn.execute("UPDATE tts_providers SET is_default = 0 WHERE id != ?1", params![cfg.id])?;
        }
        let config_json = serde_json::to_string(cfg)?;
        conn.execute(
            "INSERT INTO tts_providers (id, name, provider_type, schema_version, config_json, secret_ref, is_default, enabled, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               provider_type = excluded.provider_type,
               schema_version = excluded.schema_version,
               config_json = excluded.config_json,
               secret_ref = excluded.secret_ref,
               is_default = excluded.is_default,
               enabled = excluded.enabled,
               updated_at = excluded.updated_at",
            params![
                cfg.id,
                cfg.name,
                cfg.provider_type,
                cfg.schema_version,
                config_json,
                cfg.secret_ref,
                if cfg.is_default { 1 } else { 0 },
                if cfg.enabled { 1 } else { 0 },
                cfg.created_at,
                cfg.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn delete_tts_provider(&self, id: &str, secrets: &SecretStore) -> AppResult<()> {
        let existing = self.get_tts_provider(id, secrets)?;
        let conn = self.lock()?;
        conn.execute("DELETE FROM tts_providers WHERE id = ?1", params![id])?;
        drop(conn);
        if let Some(sref) = existing.and_then(|p| p.secret_ref) {
            let _ = secrets.delete(&sref);
        }
        Ok(())
    }

    pub fn get_project_voiceover_settings(
        &self,
        project_id: &str,
    ) -> AppResult<Option<ProjectVoiceoverSettings>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT project_id, enabled, provider_id, voice_id, language, speed, pitch, volume,
                    target_duration_secs, auto_subtitles, sync_animations, timing_mode, output_format, updated_at
             FROM project_voiceover_settings WHERE project_id = ?1",
            params![project_id],
            |r| {
                Ok(ProjectVoiceoverSettings {
                    project_id: r.get(0)?,
                    enabled: r.get::<_, i64>(1)? != 0,
                    provider_id: r.get(2)?,
                    voice_id: r.get(3)?,
                    language: r.get(4)?,
                    speed: r.get(5)?,
                    pitch: r.get(6)?,
                    volume: r.get(7)?,
                    target_duration_secs: r.get(8)?,
                    auto_subtitles: r.get::<_, i64>(9)? != 0,
                    sync_animations: r.get::<_, i64>(10)? != 0,
                    timing_mode: r.get(11)?,
                    output_format: r.get(12)?,
                    updated_at: r.get(13)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn save_project_voiceover_settings(&self, s: &ProjectVoiceoverSettings) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO project_voiceover_settings (
                project_id, enabled, provider_id, voice_id, language, speed, pitch, volume,
                target_duration_secs, auto_subtitles, sync_animations, timing_mode, output_format, updated_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)
             ON CONFLICT(project_id) DO UPDATE SET
                enabled = excluded.enabled,
                provider_id = excluded.provider_id,
                voice_id = excluded.voice_id,
                language = excluded.language,
                speed = excluded.speed,
                pitch = excluded.pitch,
                volume = excluded.volume,
                target_duration_secs = excluded.target_duration_secs,
                auto_subtitles = excluded.auto_subtitles,
                sync_animations = excluded.sync_animations,
                timing_mode = excluded.timing_mode,
                output_format = excluded.output_format,
                updated_at = excluded.updated_at",
            params![
                s.project_id,
                if s.enabled { 1 } else { 0 },
                s.provider_id,
                s.voice_id,
                s.language,
                s.speed,
                s.pitch,
                s.volume,
                s.target_duration_secs,
                if s.auto_subtitles { 1 } else { 0 },
                if s.sync_animations { 1 } else { 0 },
                s.timing_mode,
                s.output_format,
                s.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_render_job_record(&self, id: &str) -> AppResult<Option<serde_json::Value>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, project_id, engine_id, quality, entry_file, output_path, status, error, started_at, finished_at FROM render_jobs WHERE id = ?1",
            params![id],
            |r| {
                Ok(serde_json::json!({
                    "id": r.get::<_, String>(0)?,
                    "projectId": r.get::<_, String>(1)?,
                    "engineId": r.get::<_, String>(2)?,
                    "quality": r.get::<_, String>(3)?,
                    "entryFile": r.get::<_, Option<String>>(4)?,
                    "outputPath": r.get::<_, Option<String>>(5)?,
                    "status": r.get::<_, String>(6)?,
                    "error": r.get::<_, Option<String>>(7)?,
                    "startedAt": r.get::<_, String>(8)?,
                    "finishedAt": r.get::<_, Option<String>>(9)?,
                }))
            },
        )
        .optional()
        .map_err(Into::into)
    }

    // ---------- Project Media Assets & Media Search Settings (v6) ----------

    pub fn upsert_project_media_asset(&self, asset: &ProjectMediaAssetRecord) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO project_media_assets (
                id, project_id, source_url, provider_id, original_filename, local_path,
                relative_path, mime_type, file_size, width, height, duration_secs,
                content_hash, author, license, license_url, attribution, license_verified,
                commercial_use, downloaded_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20)
             ON CONFLICT(id) DO UPDATE SET
                source_url = excluded.source_url,
                provider_id = excluded.provider_id,
                original_filename = excluded.original_filename,
                local_path = excluded.local_path,
                relative_path = excluded.relative_path,
                mime_type = excluded.mime_type,
                file_size = excluded.file_size,
                width = excluded.width,
                height = excluded.height,
                duration_secs = excluded.duration_secs,
                content_hash = excluded.content_hash,
                author = excluded.author,
                license = excluded.license,
                license_url = excluded.license_url,
                attribution = excluded.attribution,
                license_verified = excluded.license_verified,
                commercial_use = excluded.commercial_use,
                downloaded_at = excluded.downloaded_at",
            params![
                asset.id,
                asset.project_id,
                asset.source_url,
                asset.provider_id,
                asset.original_filename,
                asset.local_path,
                asset.relative_path,
                asset.mime_type,
                asset.file_size as i64,
                asset.width.map(i64::from),
                asset.height.map(i64::from),
                asset.duration_secs,
                asset.content_hash,
                asset.author,
                asset.license,
                asset.license_url,
                asset.attribution,
                if asset.license_verified { 1i64 } else { 0i64 },
                asset.commercial_use,
                asset.downloaded_at,
            ],
        )?;
        Ok(())
    }

    fn map_project_media_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ProjectMediaAssetRecord> {
        Ok(ProjectMediaAssetRecord {
            id: r.get(0)?,
            project_id: r.get(1)?,
            source_url: r.get(2)?,
            provider_id: r.get(3)?,
            original_filename: r.get(4)?,
            local_path: r.get(5)?,
            relative_path: r.get(6)?,
            mime_type: r.get(7)?,
            file_size: r.get::<_, i64>(8)?.max(0) as u64,
            width: r.get::<_, Option<i64>>(9)?.map(|v| v.max(0) as u32),
            height: r.get::<_, Option<i64>>(10)?.map(|v| v.max(0) as u32),
            duration_secs: r.get(11)?,
            content_hash: r.get(12)?,
            author: r.get(13)?,
            license: r.get(14)?,
            license_url: r.get(15)?,
            attribution: r.get(16)?,
            license_verified: r.get::<_, i64>(17)? != 0,
            commercial_use: r.get(18)?,
            downloaded_at: r.get(19)?,
        })
    }

    pub fn get_project_media_asset_by_hash(
        &self,
        project_id: &str,
        content_hash: &str,
    ) -> AppResult<Option<ProjectMediaAssetRecord>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, project_id, source_url, provider_id, original_filename, local_path,
                    relative_path, mime_type, file_size, width, height, duration_secs,
                    content_hash, author, license, license_url, attribution, license_verified,
                    commercial_use, downloaded_at
             FROM project_media_assets
             WHERE project_id = ?1 AND content_hash = ?2
             ORDER BY downloaded_at DESC LIMIT 1",
            params![project_id, content_hash],
            Self::map_project_media_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn get_project_media_asset_by_rel(
        &self,
        project_id: &str,
        relative_path: &str,
    ) -> AppResult<Option<ProjectMediaAssetRecord>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, project_id, source_url, provider_id, original_filename, local_path,
                    relative_path, mime_type, file_size, width, height, duration_secs,
                    content_hash, author, license, license_url, attribution, license_verified,
                    commercial_use, downloaded_at
             FROM project_media_assets
             WHERE project_id = ?1 AND relative_path = ?2
             ORDER BY downloaded_at DESC LIMIT 1",
            params![project_id, relative_path],
            Self::map_project_media_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn get_project_media_asset_by_id(
        &self,
        project_id: &str,
        asset_id: &str,
    ) -> AppResult<Option<ProjectMediaAssetRecord>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, project_id, source_url, provider_id, original_filename, local_path,
                    relative_path, mime_type, file_size, width, height, duration_secs,
                    content_hash, author, license, license_url, attribution, license_verified,
                    commercial_use, downloaded_at
             FROM project_media_assets
             WHERE project_id = ?1 AND id = ?2",
            params![project_id, asset_id],
            Self::map_project_media_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn list_project_media_assets(
        &self,
        project_id: &str,
    ) -> AppResult<Vec<ProjectMediaAssetRecord>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, project_id, source_url, provider_id, original_filename, local_path,
                    relative_path, mime_type, file_size, width, height, duration_secs,
                    content_hash, author, license, license_url, attribution, license_verified,
                    commercial_use, downloaded_at
             FROM project_media_assets
             WHERE project_id = ?1
             ORDER BY downloaded_at DESC",
        )?;
        let rows = stmt.query_map(params![project_id], Self::map_project_media_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn list_other_projects_media_assets(
        &self,
        exclude_project_id: &str,
    ) -> AppResult<Vec<ProjectMediaAssetRecord>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, project_id, source_url, provider_id, original_filename, local_path,
                    relative_path, mime_type, file_size, width, height, duration_secs,
                    content_hash, author, license, license_url, attribution, license_verified,
                    commercial_use, downloaded_at
             FROM project_media_assets
             WHERE project_id != ?1",
        )?;
        let rows = stmt.query_map(params![exclude_project_id], Self::map_project_media_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn delete_project_media_asset_by_rel(
        &self,
        project_id: &str,
        relative_path: &str,
    ) -> AppResult<Option<ProjectMediaAssetRecord>> {
        let existing = self.get_project_media_asset_by_rel(project_id, relative_path)?;
        if existing.is_some() {
            let conn = self.lock()?;
            conn.execute(
                "DELETE FROM project_media_assets WHERE project_id = ?1 AND relative_path = ?2",
                params![project_id, relative_path],
            )?;
        }
        Ok(existing)
    }

    pub fn delete_project_media_asset_by_id(
        &self,
        project_id: &str,
        asset_id: &str,
    ) -> AppResult<Option<ProjectMediaAssetRecord>> {
        let existing = self.get_project_media_asset_by_id(project_id, asset_id)?;
        if existing.is_some() {
            let conn = self.lock()?;
            conn.execute(
                "DELETE FROM project_media_assets WHERE project_id = ?1 AND id = ?2",
                params![project_id, asset_id],
            )?;
        }
        Ok(existing)
    }

    pub fn get_media_search_settings(
        &self,
        secrets: &SecretStore,
    ) -> AppResult<MediaSearchSettings> {
        let mut settings = self
            .get_preference("media_search_settings")?
            .and_then(|v| serde_json::from_value::<MediaSearchSettings>(v).ok())
            .unwrap_or_default();
        settings.max_download_mb = settings.max_download_mb.clamp(1, 200);
        settings.openverse_has_secret = secrets.has("media_search:openverse");
        settings.github_has_secret = secrets.has("media_search:github");
        settings.searxng_has_secret = secrets.has("media_search:searxng");
        for provider in &mut settings.custom_providers {
            let sref = provider
                .secret_ref
                .clone()
                .unwrap_or_else(|| format!("media_search:custom:{}", provider.id));
            provider.has_secret = secrets.has(&sref);
            provider.secret_ref = Some(sref);
        }
        Ok(settings)
    }

    pub fn save_media_search_settings(&self, settings: &MediaSearchSettings) -> AppResult<()> {
        let mut stored = settings.clone();
        stored.max_download_mb = stored.max_download_mb.clamp(1, 200);
        stored.openverse_has_secret = false;
        stored.github_has_secret = false;
        stored.searxng_has_secret = false;
        for provider in &mut stored.custom_providers {
            provider.has_secret = false;
            if provider.secret_ref.is_none() {
                provider.secret_ref = Some(format!("media_search:custom:{}", provider.id));
            }
        }
        let value = serde_json::to_value(stored)?;
        self.set_preference("media_search_settings", &value)
    }
}

#[cfg(test)]
mod media_v6_tests {
    use super::*;

    #[test]
    fn schema_v6_upgrades_from_v5_preserving_existing_data() {
        let base = std::env::temp_dir().join(format!("fb_db_v6_{}", uuid::Uuid::new_v4()));
        let paths = AppPaths::from_roots(base.join("data"), base.join("config")).unwrap();
        let secrets = SecretStore::new(paths.secrets_path.clone());
        let db = Database::open(&paths).unwrap();
        // Verify the latest schema and project_media_assets.
        let version: i64 = db
            .lock()
            .unwrap()
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, migrations::CURRENT_SCHEMA_VERSION);

        let proj_root = base.join("proj");
        fs::create_dir_all(&proj_root).unwrap();
        let project = Project {
            id: "p1".into(),
            name: "Media Test".into(),
            root_path: proj_root.to_string_lossy().into_owned(),
            engine_id: "hyperframes".into(),
            agent_profile_id: None,
            model_id: None,
            selected_skills: vec![],
            archived: false,
            template_id: None,
            created_at: Utc::now().to_rfc3339(),
            updated_at: Utc::now().to_rfc3339(),
            last_opened_at: Utc::now().to_rfc3339(),
        };
        db.insert_project(&project).unwrap();
        let asset = ProjectMediaAssetRecord {
            id: "a1".into(),
            project_id: "p1".into(),
            source_url: "https://example.org/img.png".into(),
            provider_id: "openverse".into(),
            original_filename: "img.png".into(),
            local_path: proj_root.join("assets/media/img.png").to_string_lossy().into_owned(),
            relative_path: "assets/media/img.png".into(),
            mime_type: "image/png".into(),
            file_size: 4096,
            width: Some(800),
            height: Some(600),
            duration_secs: None,
            content_hash: "deadbeef".into(),
            author: Some("Alice".into()),
            license: Some("CC BY 4.0".into()),
            license_url: Some("https://creativecommons.org/licenses/by/4.0/".into()),
            attribution: Some("Alice — CC BY 4.0".into()),
            license_verified: true,
            commercial_use: "attribution_required".into(),
            downloaded_at: Utc::now().to_rfc3339(),
        };
        db.upsert_project_media_asset(&asset).unwrap();
        assert_eq!(db.list_project_media_assets("p1").unwrap().len(), 1);
        db.set_project_library_removed("p1", true).unwrap();
        assert!(db.list_projects(true, None).unwrap().is_empty());
        assert_eq!(db.list_library_projects(true, None, true).unwrap()[0].id, "p1");
        assert_eq!(db.list_project_media_assets("p1").unwrap().len(), 1);
        assert!(db.is_registered_project_path(&proj_root).unwrap());
        db.set_project_library_removed("p1", false).unwrap();
        assert_eq!(db.list_projects(true, None).unwrap()[0].id, "p1");

        assert_eq!(
            db.get_project_media_asset_by_hash("p1", "deadbeef").unwrap().unwrap().id,
            "a1"
        );
        assert_eq!(
            db.get_project_media_asset_by_rel("p1", "assets/media/img.png").unwrap().unwrap().id,
            "a1"
        );

        let mut settings = db.get_media_search_settings(&secrets).unwrap();
        assert!(settings.openverse_enabled && settings.wikimedia_enabled && settings.github_assets_enabled);
        assert!(!settings.searxng_enabled);
        settings.searxng_enabled = true;
        settings.searxng_base_url = "http://127.0.0.1:8080".into();
        settings.max_download_mb = 25;
        secrets.set("media_search:searxng", "top-secret").unwrap();
        db.save_media_search_settings(&settings).unwrap();
        let reloaded = db.get_media_search_settings(&secrets).unwrap();
        assert!(reloaded.searxng_enabled && reloaded.searxng_has_secret);
        assert_eq!(reloaded.max_download_mb, 25);
        // Secret must never appear in SQLite app_preferences.
        let raw_pref: String = db
            .lock()
            .unwrap()
            .query_row(
                "SELECT value_json FROM app_preferences WHERE key = 'media_search_settings'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!raw_pref.contains("top-secret"));

        // Upgrade backup check: simulate a v5 DB and re-open.
        let v5_base = base.join("v5");
        let v5_paths = AppPaths::from_roots(v5_base.join("data"), v5_base.join("config")).unwrap();
        {
            let v5_db = Database::open(&v5_paths).unwrap();
            let conn = v5_db.lock().unwrap();
            conn.execute_batch("DROP TABLE project_media_assets; DROP TABLE removed_library_projects; DROP TABLE script_versions; ALTER TABLE script_docs DROP COLUMN production_json; ALTER TABLE agent_profiles DROP COLUMN deadline_policy_json; DELETE FROM schema_migrations WHERE version >= 6;").unwrap();
            conn.execute(
                "INSERT INTO app_preferences(key, value_json, updated_at) VALUES ('sentinel', '\"ok\"', ?1)",
                params![Utc::now().to_rfc3339()],
            ).unwrap();
        }
        let upgraded = Database::open(&v5_paths).unwrap();
        assert_eq!(upgraded.get_preference("sentinel").unwrap(), Some(serde_json::json!("ok")));
        let has_backup = fs::read_dir(&v5_paths.backups_dir)
            .unwrap()
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().starts_with(&format!("pre_v{}_", migrations::CURRENT_SCHEMA_VERSION)));
        assert!(has_backup, "expected schema upgrade backup");
        let _ = fs::remove_dir_all(&base);
    }
}
