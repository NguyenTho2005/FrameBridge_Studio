//! Direct AI Agent Editing Orchestrator.
//! Narrowly reuses existing Universal Agent Manager profiles & adapters WITHOUT modifying
//! existing agent runner code, history, or credentials.
use crate::agents::adapters::custom_http::run_http_completion;
use crate::agents::adapters::{
    build_cli_command, parse_agent_stdout_line, AgentInvocationRequest, ParsedAgentLine, TaskMode,
};
use crate::agents::runner::kill_process_group;
use crate::db::models::AgentProfile;
use crate::error::{AppError, AppResult};
use crate::paths::SecretStore;
use crate::video_editor::ai::onboarding::EditingProtocol;
use crate::video_editor::ai::skill_generator::{generate_editor_skill, SkillTier};
use crate::video_editor::storage::NleDatabase;
use crate::video_editor::transactions::{commit_transaction, preview_transaction, EditorTransaction, TX_SCHEMA_VERSION};
use crate::video_editor::types::{
    NleAgentMessage, NleAgentMode, NleAgentStreamEvent, NlePermissionPolicy, NleProject, TrackKind,
};
use chrono::Utc;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{watch, Mutex};

#[derive(Default)]
pub struct NleAgentRunRegistry {
    runs: Mutex<HashMap<String, watch::Sender<bool>>>,
}

impl NleAgentRunRegistry {
    pub async fn register(&self, run_id: String, tx: watch::Sender<bool>) {
        self.runs.lock().await.insert(run_id, tx);
    }

    pub async fn cancel(&self, run_id: &str) -> bool {
        self.runs
            .lock()
            .await
            .get(run_id)
            .is_some_and(|tx| tx.send(true).is_ok())
    }

    pub async fn cancel_all(&self) -> usize {
        let mut g = self.runs.lock().await;
        let n = g.len();
        for (_, tx) in g.drain() {
            let _ = tx.send(true);
        }
        n
    }

    pub async fn remove(&self, run_id: &str) {
        self.runs.lock().await.remove(run_id);
    }
}

pub fn is_simple_greeting(prompt: &str) -> bool {
    let trimmed = prompt.trim().to_lowercase();
    let cleaned = trimmed.trim_matches(|c: char| !c.is_alphanumeric() && !c.is_whitespace());
    matches!(
        cleaned,
        "hi" | "hello"
            | "hey"
            | "xin chao"
            | "xin chào"
            | "chao"
            | "chào"
            | "chào bạn"
            | "chao ban"
            | "xin chào bạn"
            | "alo"
            | "test"
            | "thanks"
            | "cam on"
            | "cảm ơn"
            | "cám ơn"
    )
}

/// Builds a selective, token-efficient prompt for any compatible AI coding agent.
/// Greetings and context-free chat prompts receive ZERO timeline JSON dump.
pub fn build_selective_nle_prompt(
    project: &NleProject,
    mode: NleAgentMode,
    user_prompt: &str,
    include_timeline: bool,
    selected_clip_ids: &[String],
    include_media: bool,
    include_markers: bool,
    media_summary: &[serde_json::Value],
) -> String {
    if mode == NleAgentMode::Chat && (is_simple_greeting(user_prompt) || !include_timeline) {
        return format!(
            "You are the FrameBridge Video Editor assistant (mode: chat). Answer concisely without modifying the timeline.\n\nUser: {user_prompt}"
        );
    }

    let mut ctx = serde_json::Map::new();
    ctx.insert("project_id".into(), serde_json::json!(project.id));
    ctx.insert("base_revision".into(), serde_json::json!(project.revision));
    ctx.insert("dimensions".into(), serde_json::json!([project.width, project.height]));
    ctx.insert("aspect".into(), serde_json::json!(project.timeline.aspect_preset));
    ctx.insert("duration_us".into(), serde_json::json!(project.timeline.duration_us));

    if include_timeline {
        let tracks: Vec<serde_json::Value> = project
            .timeline
            .tracks
            .iter()
            .map(|t| {
                serde_json::json!({
                    "id": t.id,
                    "name": t.name,
                    "kind": t.kind,
                    "locked": t.locked,
                    "clips": t.clips.iter().map(|c| serde_json::json!({
                        "id": c.id,
                        "name": c.name,
                        "kind": c.kind,
                        "start_us": c.start_us,
                        "duration_us": c.duration_us,
                        "speed": c.speed,
                        "selected": selected_clip_ids.contains(&c.id),
                    })).collect::<Vec<_>>()
                })
            })
            .collect();
        ctx.insert("tracks".into(), serde_json::json!(tracks));
    }

    if include_media && !media_summary.is_empty() {
        ctx.insert("media".into(), serde_json::json!(media_summary));
    }
    if include_markers && !project.timeline.markers.is_empty() {
        ctx.insert("markers".into(), serde_json::json!(project.timeline.markers));
    }

    format!(
        "You are editing a real video inside FrameBridge Studio Video Editor.\nMode: {mode:?}\nReturn a concise explanation and, when editing/planning, include a fenced ```json block matching schema_version \"{TX_SCHEMA_VERSION}\" with project_id, base_revision, description, and operations[].\nSupported op types: set_aspect_ratio, set_project_settings, add_track, remove_track, add_clip, move_clip, split_clip, trim_clip, duplicate_clip, delete_clip, ripple_delete, set_volume, normalize_audio, set_transform, set_opacity, set_speed, add_effect, add_transition, set_color_grading, add_keyframe, add_text, add_subtitle, add_marker, group_clips.\nUse \"output_ref\": \"alias\" and \"$ref:alias\" to chain newly created IDs.\n\nContext:\n{}\n\nUser Request:\n{user_prompt}",
        serde_json::to_string_pretty(&serde_json::Value::Object(ctx)).unwrap_or_default()
    )
}

/// Builds a selective prompt injecting ONLY the relevant auto-generated Video Editor skill
/// and scoped project context. Greetings and context-free chat receive ZERO skill and ZERO timeline JSON.
#[allow(clippy::too_many_arguments)]
pub fn build_auto_skill_nle_prompt(
    db: &NleDatabase,
    project: &NleProject,
    mode: NleAgentMode,
    policy: NlePermissionPolicy,
    protocol: EditingProtocol,
    user_prompt: &str,
    include_timeline: bool,
    selected_clip_ids: &[String],
    include_media: bool,
    include_markers: bool,
    media_summary: &[serde_json::Value],
) -> String {
    if mode == NleAgentMode::Chat && (is_simple_greeting(user_prompt) || !include_timeline) {
        return format!(
            "You are the FrameBridge Video Editor assistant (mode: chat). Answer concisely without modifying the timeline.\n\nUser: {user_prompt}"
        );
    }

    let skill = generate_editor_skill(db, SkillTier::Contextual, Some(mode), Some(user_prompt), policy);
    let shows = |category: &str| skill.tool_schemas.iter().any(|tool| tool.category == category);
    let mut ctx = serde_json::Map::new();
    ctx.insert("project_id".into(), serde_json::json!(project.id));
    ctx.insert("base_revision".into(), serde_json::json!(project.revision));
    ctx.insert("dimensions".into(), serde_json::json!([project.width, project.height]));
    ctx.insert("aspect".into(), serde_json::json!(project.timeline.aspect_preset));
    ctx.insert("duration_us".into(), serde_json::json!(project.timeline.duration_us));
    ctx.insert("protocol".into(), serde_json::json!(protocol));

    if include_timeline {
        let tracks: Vec<serde_json::Value> = project
            .timeline
            .tracks
            .iter()
            .map(|t| {
                serde_json::json!({
                    "id": t.id,
                    "name": t.name,
                    "kind": t.kind,
                    "locked": t.locked,
                    "clips": t.clips.iter().map(|c| {
                        let selected = selected_clip_ids.contains(&c.id);
                        let mut details = serde_json::json!({
                            "id": c.id, "name": c.name, "kind": c.kind,
                            "start_us": c.start_us, "duration_us": c.duration_us,
                            "speed": c.speed, "selected": selected,
                        });
                        if selected && shows("animation") {
                            details["keyframes"] = serde_json::json!(c.keyframes);
                            details["transform"] = serde_json::json!(c.transform);
                            details["opacity"] = serde_json::json!(c.opacity);
                        }
                        if selected && shows("speed") {
                            details["speed_ramp"] = serde_json::json!(c.speed_ramp);
                        }
                        if selected && shows("effect") {
                            details["effects"] = serde_json::json!(c.effects);
                            details["color"] = serde_json::json!(c.color);
                        }
                        if selected && shows("mask") {
                            details["masks"] = serde_json::json!(c.masks);
                            details["chroma_key"] = serde_json::json!(c.chroma_key);
                        }
                        details
                    }).collect::<Vec<_>>()
                })
            })
            .collect();
        ctx.insert("tracks".into(), serde_json::json!(tracks));
    }

    if include_media && !media_summary.is_empty() {
        ctx.insert("media".into(), serde_json::json!(media_summary));
    }
    if include_markers && !project.timeline.markers.is_empty() {
        ctx.insert("markers".into(), serde_json::json!(project.timeline.markers));
    }

    format!(
        "Mode: {mode:?}\nActive Project Context:\n{}\n\n{}\n\nUser Request:\n{user_prompt}",
        serde_json::to_string_pretty(&serde_json::Value::Object(ctx)).unwrap_or_default(),
        skill.markdown,
    )
}

fn ensure_transaction_project(tx: &EditorTransaction, project_id: &str) -> AppResult<()> {
    if tx.project_id != project_id {
        return Err(AppError::Validation(
            "PERMISSION_DENIED: agent transaction targets a different Video Editor project".into(),
        ));
    }
    Ok(())
}

/// Extracts a validated `EditorTransaction` from an agent's markdown/JSON response if present.
pub fn extract_transaction_from_text(text: &str) -> Option<EditorTransaction> {
    let mut search = text;
    while let Some(start) = search.find("```json") {
        let rest = &search[start + 7..];
        let end = rest.find("```")?;
        let candidate = rest[..end].trim();
        if let Ok(tx) = serde_json::from_str::<EditorTransaction>(candidate) {
            if tx.schema_version == TX_SCHEMA_VERSION && !tx.operations.is_empty() {
                return Some(tx);
            }
        }
        search = &rest[end + 3..];
    }
    if let Ok(tx) = serde_json::from_str::<EditorTransaction>(text.trim()) {
        if tx.schema_version == TX_SCHEMA_VERSION && !tx.operations.is_empty() {
            return Some(tx);
        }
    }
    None
}

/// Deterministic offline planner synthesizing real `EditorTransaction` JSON without external APIs.
pub fn synthesize_local_transaction(project: &NleProject, prompt: &str) -> EditorTransaction {
    let lower = prompt.to_lowercase();
    let mut ops = Vec::new();
    let mut parts = Vec::new();

    if lower.contains("vertical") || lower.contains("9:16") || lower.contains("short") || lower.contains("tiktok") || lower.contains("reel") || lower.contains("dọc") {
        ops.push(serde_json::json!({ "type": "set_aspect_ratio", "ratio": "9:16" }));
        parts.push("Convert canvas to vertical 9:16");
    }
    if lower.contains("transition") || lower.contains("chuyển cảnh") || lower.contains("fade") || lower.contains("smooth") {
        ops.push(serde_json::json!({ "type": "add_transition", "transition_id": "crossDissolve", "duration_us": 500_000 }));
        parts.push("Add Cross Dissolve transitions");
    }
    if lower.contains("color") || lower.contains("cinematic") || lower.contains("dramatic") || lower.contains("warm") || lower.contains("màu") {
        ops.push(serde_json::json!({ "type": "set_color_grading", "contrast": 0.16, "saturation": 1.12, "temperature": 0.08, "vignette": 0.25 }));
        parts.push("Apply cinematic color grading");
    }
    if lower.contains("normalize") || lower.contains("audio") || lower.contains("chuẩn hóa") || lower.contains("loudness") {
        ops.push(serde_json::json!({ "type": "normalize_audio", "target_lufs": -14.0 }));
        parts.push("Normalize audio to -14 LUFS");
    }
    if lower.contains("subtitle") || lower.contains("caption") || lower.contains("phụ đề") {
        let text = if lower.contains("viet") || lower.contains("việt") {
            "Xin chào Việt Nam — Phụ đề mẫu"
        } else {
            "Sample caption track"
        };
        ops.push(serde_json::json!({ "type": "add_subtitle", "text": text, "time_us": 0, "duration_us": 3_000_000 }));
        parts.push("Add Vietnamese/English subtitle cue");
    }
    if lower.contains("title") || lower.contains("text") || lower.contains("tiêu đề") {
        ops.push(serde_json::json!({ "type": "add_text", "text": "Tiêu đề nổi bật", "time_us": 0, "duration_us": 3_000_000, "animation": "pop" }));
        parts.push("Add animated title overlay");
    }
    if lower.contains("zoom") || lower.contains("emphasis") {
        if let Some(first_vid) = project.timeline.tracks.iter().find(|t| t.kind == TrackKind::Video).and_then(|t| t.clips.first()) {
            ops.push(serde_json::json!({ "type": "add_keyframe", "clip_id": first_vid.id, "property": "scale", "time_us": 0, "value": 1.0, "easing": "easeInOut" }));
            ops.push(serde_json::json!({ "type": "add_keyframe", "clip_id": first_vid.id, "property": "scale", "time_us": 1_000_000, "value": 1.15, "easing": "easeOut" }));
            parts.push("Add zoom-in emphasis keyframes");
        }
    }
    if lower.contains("silent") || lower.contains("silence") || lower.contains("im lặng") {
        ops.push(serde_json::json!({ "type": "add_marker", "time_us": 0, "label": "Silence scan target (use Detect Silence tool)", "color": "#C84435" }));
        parts.push("Mark timeline for FFmpeg silence removal");
    }
    if ops.is_empty() {
        ops.push(serde_json::json!({ "type": "add_marker", "time_us": 0, "label": prompt.chars().take(60).collect::<String>(), "color": "#B4A0FF" }));
        parts.push("Add review marker");
    }

    EditorTransaction {
        schema_version: TX_SCHEMA_VERSION.into(),
        project_id: project.id.clone(),
        base_revision: project.revision,
        description: parts.join(" • "),
        idempotency_key: Some(uuid::Uuid::new_v4().to_string()),
        operations: ops,
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn run_agent_edit_job(
    app: AppHandle,
    db: Arc<NleDatabase>,
    secrets: Arc<SecretStore>,
    registry: Arc<NleAgentRunRegistry>,
    project: NleProject,
    session_id: String,
    profile: Option<AgentProfile>,
    model_id: Option<String>,
    mode: NleAgentMode,
    policy: NlePermissionPolicy,
    user_prompt: String,
    full_prompt: String,
    delivery: crate::attachments::AttachmentDelivery,
    lease: crate::agents::runner::AgentProjectLease,
) -> AppResult<String> {
    let run_id = uuid::Uuid::new_v4().to_string();
    let user_msg_id = uuid::Uuid::new_v4().to_string();
    let asst_msg_id = uuid::Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let mode_str = format!("{mode:?}").to_lowercase();

    let _ = db.add_agent_message(&NleAgentMessage {
        id: user_msg_id,
        session_id: session_id.clone(),
        role: "user".into(),
        mode: mode_str.clone(),
        content: user_prompt.clone(),
        attachments: delivery.paths,
        transaction_json: None,
        status: "completed".into(),
        created_at: now.clone(),
    });
    let _ = db.add_agent_message(&NleAgentMessage {
        id: asst_msg_id.clone(),
        session_id: session_id.clone(),
        role: "assistant".into(),
        mode: mode_str.clone(),
        content: String::new(),
        attachments: vec![],
        transaction_json: None,
        status: "running".into(),
        created_at: now,
    });

    let (cancel_tx, mut cancel_rx) = watch::channel(false);
    registry.register(run_id.clone(), cancel_tx).await;

    let run_id_ret = run_id.clone();
    tokio::spawn(async move {
        let _lease = lease;
        let emit = |evt: NleAgentStreamEvent| {
            let _ = app.emit("nle:agent-stream", evt);
        };

        let mut text_out = String::new();
        let mut extracted_tx: Option<EditorTransaction> = None;
        let mut applied_rev: Option<i64> = None;
        let mut err_msg: Option<String> = None;
        let mut cancelled = false;

        match profile {
            // Built-in offline local planner
            None => {
                let tx = synthesize_local_transaction(&project, &user_prompt);
                text_out = format!(
                    "Local NLE Planner prepared {} operation(s): {}",
                    tx.operations.len(),
                    tx.description
                );
                extracted_tx = Some(tx);
            }
            // Existing configured Universal Agent Manager CLI adapter
            Some(prof) => {
                let req = AgentInvocationRequest {
                    profile: prof.clone(),
                    mode: TaskMode::Plan,
                    project_dir: db.paths.project_dir(&project.id).unwrap_or_else(|_| PathBuf::from(".")),
                    prompt: full_prompt,
                    history: Vec::new(),
                    model_id,
                    reasoning_effort: None,
                    attachments: delivery.native_paths,
                    external_session_id: None,
                    prompt_file_path: None,
                };
                if prof.adapter_kind == "custom_http" {
                    let mut http_err: Option<String> = None;
                    let res = run_http_completion(&req, &secrets, &mut |parsed| {
                        match parsed {
                            ParsedAgentLine::TextDelta(d) | ParsedAgentLine::AssistantMessage(d) => {
                                text_out.push_str(&d);
                                emit(NleAgentStreamEvent {
                                    run_id: run_id.clone(),
                                    project_id: project.id.clone(),
                                    session_id: session_id.clone(),
                                    message_id: asst_msg_id.clone(),
                                    status: "running".into(),
                                    text_delta: Some(d),
                                    log_line: None,
                                    transaction_json: None,
                                    applied_revision: None,
                                    error: None,
                                });
                            }
                            ParsedAgentLine::Error(e) => http_err = Some(e),
                            _ => {}
                        }
                    })
                    .await;
                    if let Err(e) = res {
                        err_msg = Some(e.to_string());
                    } else if let Some(e) = http_err {
                        err_msg = Some(e);
                    }
                    extracted_tx = extract_transaction_from_text(&text_out);
                } else if prof.adapter_kind == "custom_rpc" {
                    let result = crate::agents::adapters::declarative::run(&req, &mut cancel_rx, &mut |parsed| {
                        match parsed {
                            ParsedAgentLine::TextDelta(delta) | ParsedAgentLine::AssistantMessage(delta) => text_out.push_str(&delta),
                            ParsedAgentLine::Error(error) => err_msg = Some(error),
                            _ => {}
                        }
                    }).await;
                    if let Err(error) = result { err_msg = Some(error.to_string()); }
                    cancelled = *cancel_rx.borrow();
                    extracted_tx = extract_transaction_from_text(&text_out);
                } else {
                match build_cli_command(&req) {
                    Ok(built) => {
                        let mut cmd = Command::new(&built.executable);
                        cmd.args(&built.args)
                            .envs(&built.extra_env)
                            .current_dir(&req.project_dir)
                            .stdin(if built.stdin_payload.is_some() { Stdio::piped() } else { Stdio::null() })
                            .stdout(Stdio::piped())
                            .stderr(Stdio::piped())
                            .kill_on_drop(true);
                        #[cfg(unix)]
                        unsafe {
                            cmd.pre_exec(|| {
                                libc::setpgid(0, 0);
                                Ok(())
                            });
                        }
                        match cmd.spawn() {
                            Ok(mut child) => {
                                let child_pid = child.id();
                                if let Some(payload) = built.stdin_payload {
                                    if let Some(mut stdin) = child.stdin.take() {
                                        use tokio::io::AsyncWriteExt;
                                        let _ = stdin.write_all(payload.as_bytes()).await;
                                        let _ = stdin.shutdown().await;
                                    }
                                }
                                let stdout = child.stdout.take().expect("piped stdout");
                                let mut lines = BufReader::new(stdout).lines();
                                loop {
                                    tokio::select! {
                                        _ = cancel_rx.changed() => {
                                            if *cancel_rx.borrow() {
                                                cancelled = true;
                                                if let Some(pid) = child_pid { kill_process_group(pid); }
                                                let _ = child.kill().await;
                                                break;
                                            }
                                        }
                                        res = lines.next_line() => {
                                            match res {
                                                Ok(Some(line)) => {
                                                    for parsed in parse_agent_stdout_line(&prof.adapter_kind, &line) {
                                                        match parsed {
                                                            ParsedAgentLine::TextDelta(d) | ParsedAgentLine::AssistantMessage(d) => {
                                                                text_out.push_str(&d);
                                                                emit(NleAgentStreamEvent {
                                                                    run_id: run_id.clone(),
                                                                    project_id: project.id.clone(),
                                                                    session_id: session_id.clone(),
                                                                    message_id: asst_msg_id.clone(),
                                                                    status: "running".into(),
                                                                    text_delta: Some(d),
                                                                    log_line: None,
                                                                    transaction_json: None,
                                                                    applied_revision: None,
                                                                    error: None,
                                                                });
                                                            }
                                                            ParsedAgentLine::Error(e) => err_msg = Some(e),
                                                            _ => {}
                                                        }
                                                    }
                                                }
                                                Ok(None) | Err(_) => break,
                                            }
                                        }
                                    }
                                }
                                if let Ok(status) = child.wait().await {
                                    if !cancelled && !status.success() && err_msg.is_none() {
                                        err_msg = Some(format!("Agent exited with {status}"));
                                    }
                                }
                                extracted_tx = extract_transaction_from_text(&text_out);
                            }
                            Err(e) => err_msg = Some(format!("Failed to launch agent: {e}")),
                        }
                    }
                    Err(e) => err_msg = Some(e.to_string()),
                }
                }
            }
        }

        // Auto-apply only when mode is Edit/AutoEdit AND permission policy allows without confirmation
        let mut tx_json_str = None;
        if !cancelled && err_msg.is_none() {
            if let Some(tx) = extracted_tx.as_ref() {
                if let Err(error) = ensure_transaction_project(tx, &project.id) {
                    extracted_tx = None;
                    err_msg = Some(error.to_string());
                }
            }
            if let Some(ref tx) = extracted_tx {
                tx_json_str = serde_json::to_string(tx).ok();
                if matches!(mode, NleAgentMode::Edit | NleAgentMode::AutoEdit) {
                    if let Ok(prev) = preview_transaction(&db, tx, policy) {
                        if prev.valid && !prev.requires_confirmation {
                            if let Ok(committed) = commit_transaction(&db, tx, policy, false) {
                                applied_rev = Some(committed.project.revision);
                            }
                        }
                    }
                }
            }
        }

        let final_status = if cancelled {
            "cancelled"
        } else if err_msg.is_some() {
            "failed"
        } else {
            "completed"
        };

        let _ = db.add_agent_message(&NleAgentMessage {
            id: asst_msg_id.clone(),
            session_id: session_id.clone(),
            role: "assistant".into(),
            mode: mode_str,
            content: text_out.clone(),
            attachments: vec![],
            transaction_json: tx_json_str.clone(),
            status: final_status.into(),
            created_at: Utc::now().to_rfc3339(),
        });

        emit(NleAgentStreamEvent {
            run_id: run_id.clone(),
            project_id: project.id.clone(),
            session_id,
            message_id: asst_msg_id,
            status: final_status.into(),
            text_delta: None,
            log_line: None,
            transaction_json: tx_json_str,
            applied_revision: applied_rev,
            error: err_msg,
        });
        registry.remove(&run_id).await;
    });

    Ok(run_id_ret)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video_editor::security::NlePaths;
    use crate::video_editor::types::RationalFps;

    #[test]
    fn agent_plan_is_scoped_to_its_active_project() {
        let tx = EditorTransaction {
            schema_version: TX_SCHEMA_VERSION.into(),
            project_id: "second-project".into(),
            base_revision: 1,
            description: String::new(),
            idempotency_key: None,
            operations: vec![serde_json::json!({"type":"set_aspect_ratio","ratio":"9:16"})],
        };
        assert!(ensure_transaction_project(&tx, "active-project").is_err());
        assert!(ensure_transaction_project(&tx, "second-project").is_ok());
    }

    #[test]
    fn selective_context_omits_timeline_on_greeting() {
        let tmp = std::env::temp_dir().join(format!("fb_sel_{}", uuid::Uuid::new_v4()));
        let paths = NlePaths::from_roots(tmp.join("data"), tmp.join("cache")).unwrap();
        let db = NleDatabase::open(paths).unwrap();
        let tl = crate::video_editor::types::NleTimeline::default_for_resolution(1920, 1080, RationalFps::default(), "16:9");
        let proj = db.create_project("Context Test", tl).unwrap();

        let greet = build_selective_nle_prompt(&proj, NleAgentMode::Chat, "Hello!", true, &[], false, false, &[]);
        assert!(!greet.contains("base_revision"));
        assert!(!greet.contains("\"tracks\""));

        let edit = build_selective_nle_prompt(&proj, NleAgentMode::Edit, "Make this vertical 9:16", true, &[], false, false, &[]);
        assert!(edit.contains("base_revision"));
        assert!(edit.contains("\"tracks\""));

        let tx = synthesize_local_transaction(&proj, "Make a 45s YouTube Short with Vietnamese subtitles and cinematic color");
        let md = format!("Here is the plan:\n```json\n{}\n```", serde_json::to_string(&tx).unwrap());
        let parsed = extract_transaction_from_text(&md).unwrap();
        assert!(parsed.operations.len() >= 3);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
