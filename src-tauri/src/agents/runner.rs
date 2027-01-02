use crate::agents::adapters::{
    acp, build_cli_command, codex_rpc,
    contract::{AdapterContract, Transport},
    custom_http, declarative, detect_awaiting_permission, detect_permission_denied,
    parse_agent_stdout_line,
    rpc::read_line,
    AgentInvocationRequest, ParsedAgentLine, TaskMode,
};
use crate::agents::broker_mcp_http::{BrokerHttpContext, BrokerMcpHttpServer};
use crate::agents::manifest::AgentDeadlinePolicy;
use crate::db::models::{AgentProfile, ChatMessage, ChatSession, Project};
use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::paths::{validate_existing_dir, AppPaths, SecretStore};
use crate::snapshots::{compute_source_hashes, create_project_snapshot, diff_hashes};
use chrono::Utc;
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::sync::{watch, Mutex};
use tokio::time::{sleep_until, timeout, Duration, Instant};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStreamEvent {
    pub run_id: String,
    pub project_id: String,
    pub session_id: String,
    pub message_id: String,
    pub status: String,
    pub text_delta: Option<String>,
    pub log_line: Option<String>,
    pub changed_files: Option<Vec<String>>,
    pub external_session_id: Option<String>,
    pub error: Option<String>,
    pub approval_id: Option<String>,
}

struct PendingApproval {
    run_id: String,
    session_id: Option<String>,
    scope: Option<String>,
    sender: tokio::sync::oneshot::Sender<bool>,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct WatchdogState {
    pub last_activity: Option<Instant>,
    pub pending_approvals: usize,
    pub(crate) bounded_renders: usize,
    pub(crate) bounded_tools: usize,
    pub(crate) verified_export: bool,
    pub(crate) movie: super::production::MovieCheck,
    pub(crate) validation_failed: bool,
}

// Desktop renders enforce their own timeout. Suspend only the provider idle
// deadline while waiting, and restore it on completion, error or cancellation.
pub(crate) struct RenderWait(watch::Sender<WatchdogState>);

impl RenderWait {
    pub(crate) fn start(tx: watch::Sender<WatchdogState>) -> Self {
        tx.send_modify(|state| state.bounded_renders += 1);
        Self(tx)
    }
}

impl Drop for RenderWait {
    fn drop(&mut self) {
        self.0.send_modify(|state| {
            state.bounded_renders -= 1;
            state.last_activity = Some(Instant::now());
        });
    }
}

// Bounded broker tool calls (speech, STT, download, validation, preview) carry
// their own timeouts; suspend only the provider idle deadline while executing.
pub(crate) struct BrokerToolWait(watch::Sender<WatchdogState>);

impl BrokerToolWait {
    pub(crate) fn start(tx: watch::Sender<WatchdogState>) -> Self {
        tx.send_modify(|state| state.bounded_tools += 1);
        Self(tx)
    }
}

impl Drop for BrokerToolWait {
    fn drop(&mut self) {
        self.0.send_modify(|state| {
            state.bounded_tools = state.bounded_tools.saturating_sub(1);
            state.last_activity = Some(Instant::now());
        });
    }
}

const CIRCUIT_FAILURE_THRESHOLD: u8 = 3;
const CIRCUIT_WINDOW: Duration = Duration::from_secs(60);
const CIRCUIT_COOLDOWN: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct AgentRunManager {
    pub(crate) desktops: Mutex<HashMap<String, std::sync::Weak<tauri::AppHandle>>>,
    runs: Mutex<HashMap<String, watch::Sender<bool>>>,
    activity: Mutex<HashMap<String, watch::Sender<WatchdogState>>>,
    projects: Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    approvals: Mutex<HashMap<String, PendingApproval>>,
    session_grants: Mutex<HashMap<String, std::collections::HashSet<String>>>,
    failures: Mutex<HashMap<String, (u8, Instant)>>,
}

impl AgentRunManager {
    pub async fn check_circuit(&self, profile_id: &str) -> AppResult<()> {
        let mut map = self.failures.lock().await;
        if let Some((count, at)) = map.get(profile_id).copied() {
            let elapsed = at.elapsed();
            if count >= CIRCUIT_FAILURE_THRESHOLD {
                if elapsed < CIRCUIT_COOLDOWN {
                    let wait = (CIRCUIT_COOLDOWN - elapsed).as_secs().max(1);
                    return Err(AppError::Unavailable(format!(
                        "Agent provider temporarily paused after {count} consecutive connection failures; retry in {wait}s"
                    )));
                }
                map.remove(profile_id);
            } else if elapsed >= CIRCUIT_WINDOW {
                map.remove(profile_id);
            }
        }
        Ok(())
    }

    pub async fn record_transport_failure(&self, profile_id: &str) {
        let now = Instant::now();
        let mut map = self.failures.lock().await;
        match map.get_mut(profile_id) {
            Some((count, at)) if now.duration_since(*at) < CIRCUIT_WINDOW => {
                *count = count.saturating_add(1);
                *at = now;
            }
            _ => {
                map.insert(profile_id.into(), (1, now));
            }
        }
    }

    pub async fn record_transport_success(&self, profile_id: &str) {
        self.failures.lock().await.remove(profile_id);
    }

    pub fn claim_project(&self, project_id: &str) -> AppResult<AgentProjectLease> {
        let mut projects = self
            .projects
            .lock()
            .map_err(|_| AppError::Internal("Agent project lock poisoned".into()))?;
        if !projects.insert(project_id.into()) {
            return Err(AppError::Conflict(
                "An agent or render is already active in this project".into(),
            ));
        }
        Ok(AgentProjectLease {
            projects: self.projects.clone(),
            project_id: project_id.into(),
        })
    }

    pub fn is_project_active(&self, project_id: &str) -> bool {
        self.projects
            .lock()
            .map(|projects| projects.contains(project_id))
            .unwrap_or(false)
    }

    pub async fn register(&self, run_id: String, cancel: watch::Sender<bool>) {
        self.runs.lock().await.insert(run_id, cancel);
    }

    pub(crate) async fn register_watchdog(&self, run_id: String, tx: watch::Sender<WatchdogState>) {
        self.activity.lock().await.insert(run_id, tx);
    }

    pub(crate) async fn watchdog(&self, run_id: &str) -> Option<watch::Sender<WatchdogState>> {
        self.activity.lock().await.get(run_id).cloned()
    }

    pub async fn cancellation(&self, id: &str) -> Option<watch::Receiver<bool>> {
        self.runs.lock().await.get(id).map(|sender| sender.subscribe())
    }

    pub async fn cancel(&self, run_id: &str) -> bool {
        self.runs
            .lock()
            .await
            .get(run_id)
            .is_some_and(|entry| entry.send(true).is_ok())
    }

    /// Signal every active run to stop (used during application shutdown).
    pub async fn cancel_all(&self) -> usize {
        let mut runs = self.runs.lock().await;
        let count = runs.len();
        for (_, entry) in runs.drain() {
            let _ = entry.send(true);
        }
        count
    }

    pub async fn request_approval(
        &self,
        run_id: &str,
    ) -> (String, tokio::sync::oneshot::Receiver<bool>) {
        let id = uuid::Uuid::new_v4().to_string();
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.approvals.lock().await.insert(
            id.clone(),
            PendingApproval {
                run_id: run_id.into(),
                session_id: None,
                scope: None,
                sender: tx,
            },
        );
        if let Some(tx) = self.watchdog(run_id).await {
            tx.send_modify(|state| state.pending_approvals += 1);
        }
        (id, rx)
    }

    pub async fn request_approval_scoped(
        &self,
        run_id: &str,
        session_id: &str,
        scope: &str,
    ) -> (String, tokio::sync::oneshot::Receiver<bool>) {
        let id = uuid::Uuid::new_v4().to_string();
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.approvals.lock().await.insert(
            id.clone(),
            PendingApproval {
                run_id: run_id.into(),
                session_id: Some(session_id.into()),
                scope: Some(scope.into()),
                sender: tx,
            },
        );
        if let Some(tx) = self.watchdog(run_id).await {
            tx.send_modify(|state| state.pending_approvals += 1);
        }
        (id, rx)
    }

    pub async fn has_session_grant(&self, session_id: &str, scope: &str) -> bool {
        self.session_grants
            .lock()
            .await
            .get(session_id)
            .is_some_and(|set| set.contains(scope))
    }

    pub async fn list_session_grants(&self, session_id: &str) -> Vec<String> {
        let mut grants: Vec<String> = self
            .session_grants
            .lock()
            .await
            .get(session_id)
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default();
        grants.sort();
        grants
    }

    pub async fn revoke_session_grant(&self, session_id: &str, scope: Option<&str>) -> bool {
        let mut map = self.session_grants.lock().await;
        match scope {
            Some(s) => {
                let removed = map.get_mut(session_id).is_some_and(|set| set.remove(s));
                if map.get(session_id).is_some_and(|set| set.is_empty()) {
                    map.remove(session_id);
                }
                removed
            }
            None => map.remove(session_id).is_some(),
        }
    }

    pub async fn resolve_approval(&self, id: &str, accept: bool) -> bool {
        self.resolve_approval_with_grant(id, accept, false).await
    }

    pub async fn resolve_approval_with_grant(
        &self,
        id: &str,
        accept: bool,
        grant_session: bool,
    ) -> bool {
        let (entry, siblings) = {
            let mut approvals = self.approvals.lock().await;
            let Some(entry) = approvals.remove(id) else {
                return false;
            };
            let mut siblings = Vec::new();
            if accept && grant_session {
                if let (Some(sid), Some(scope)) =
                    (entry.session_id.as_deref(), entry.scope.as_deref())
                {
                    self.session_grants
                        .lock()
                        .await
                        .entry(sid.to_owned())
                        .or_default()
                        .insert(scope.to_owned());
                    let matching_ids: Vec<String> = approvals
                        .iter()
                        .filter(|(_, other)| {
                            other.session_id.as_deref() == Some(sid)
                                && other.scope.as_deref() == Some(scope)
                        })
                        .map(|(other_id, _)| other_id.clone())
                        .collect();
                    for other_id in matching_ids {
                        if let Some(other) = approvals.remove(&other_id) {
                            siblings.push(other);
                        }
                    }
                }
            }
            (entry, siblings)
        };
        if let Some(tx) = self.watchdog(&entry.run_id).await {
            tx.send_modify(|state| {
                state.last_activity = Some(Instant::now());
                state.pending_approvals = state.pending_approvals.saturating_sub(1);
            });
        }
        for sibling in siblings {
            if let Some(tx) = self.watchdog(&sibling.run_id).await {
                tx.send_modify(|state| {
                    state.last_activity = Some(Instant::now());
                    state.pending_approvals = state.pending_approvals.saturating_sub(1);
                });
            }
            let _ = sibling.sender.send(true);
        }
        entry.sender.send(accept).is_ok()
    }

    pub async fn remove(&self, run_id: &str) {
        self.desktops.lock().await.remove(run_id);
        self.approvals
            .lock()
            .await
            .retain(|_, entry| entry.run_id != run_id);
        self.activity.lock().await.remove(run_id);
        self.runs.lock().await.remove(run_id);
    }
}

pub struct AgentProjectLease {
    projects: Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    project_id: String,
}

impl Drop for AgentProjectLease {
    fn drop(&mut self) {
        if let Ok(mut projects) = self.projects.lock() {
            projects.remove(&self.project_id);
        }
    }
}

pub fn kill_process_group(pid: u32) {
    crate::platform::kill_process_tree(pid);
}

pub struct AgentExecutionParams {
    pub audio_tools: Option<crate::audio_studio::agent_bridge::AudioToolContext>,
    pub run_id: String,
    pub project: Project,
    pub profile: AgentProfile,
    pub session: ChatSession,
    pub user_message_id: String,
    pub assistant_message_id: String,
    pub prompt: String,
    pub full_prompt: String,
    pub model_id: Option<String>,
    pub reasoning_effort: Option<String>,
    pub attachments: Vec<String>,
    pub mode: TaskMode,
    pub full_access: bool,
    pub initial_logs: Vec<String>,
}

pub(crate) fn is_informational_question(prompt: &str) -> bool {
    let text = prompt.trim().to_lowercase();
    let trimmed = text.trim_end_matches(|c| c == '.' || c == '!');
    let first_line = trimmed
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    let head = first_line
        .trim_start_matches(['#', '>', '-', '*', '•', '_', ' '])
        .trim_start();
    let has_action = regex::Regex::new(
        r"\b(?:tạo|dựng|sửa|chỉnh|thay|đổi|thêm|xóa|render|xuất|create|make|build|edit|fix|replace|add|delete|export)\b"
    )
    .is_ok_and(|re| re.is_match(head))
        || [
            "chèn vào",
            "thay bằng",
            "đổi sang",
            "sửa lại",
            "chỉnh lại",
            "xuất mp4",
            "render draft",
            "render final",
        ]
        .iter()
        .any(|p| trimmed.contains(p));
    if has_action {
        return false;
    }
    regex::Regex::new(
        r"(?:có bao nhiêu|bao nhiêu|có những\s+[^\n.!?]{0,40}\s+nào|là gì|ở đâu|như thế nào|tại sao|vì sao|cho (?:tôi|mình) biết|\bliệt kê\b)"
    )
    .is_ok_and(|re| re.is_match(trimmed))
        || regex::Regex::new(
            r"^(?:how many|what (?:is|are)|which |where (?:is|are)|why |list all |show me what )"
        )
        .is_ok_and(|re| re.is_match(head))
}

pub(crate) fn prompt_forbids_edits(prompt: &str) -> bool {
    let text = prompt.trim().to_lowercase();
    [
        "không sửa",
        "đừng sửa tệp",
        "đừng sửa file",
        "do not edit",
        "don't edit",
        "without editing",
        "xóa toàn bộ dự án",
        "delete this entire project",
        "delete project",
    ]
    .iter()
    .any(|phrase| text.contains(phrase))
}

const AGENT_IDLE_TIMEOUT: Duration = Duration::from_secs(300);

fn total_duration(
    policy: Option<AgentDeadlinePolicy>,
    configured_secs: u64,
    production: bool,
) -> Option<Duration> {
    use AgentDeadlinePolicy::*;
    let policy = policy.unwrap_or(Adaptive);
    Some(Duration::from_secs(match policy {
        Standard => 1800,
        Extended => 7200,
        Adaptive => {
            let floor = if production { 7200 } else { 1800 };
            configured_secs.max(floor).clamp(15, 86_400)
        }
        Custom => configured_secs.clamp(15, 86_400),
        Unlimited => return None,
    }))
}

fn effective_run_limits(
    policy: Option<AgentDeadlinePolicy>,
    configured_secs: u64,
    production: bool,
    full_access: bool,
) -> (Option<Duration>, Option<Duration>) {
    use AgentDeadlinePolicy::*;
    let unlimited_total = matches!(policy, Some(Unlimited))
        || (full_access && matches!(policy, None | Some(Adaptive)));
    let total = if unlimited_total {
        None
    } else {
        total_duration(policy, configured_secs, production)
    };
    let idle = if full_access && unlimited_total {
        None
    } else {
        Some(AGENT_IDLE_TIMEOUT)
    };
    (total, idle)
}

// Antigravity may end an ACP turn normally after streaming only a quota notice.
fn quota_notice(adapter: &str, content: &str) -> bool {
    matches!(adapter, "agy" | "antigravity")
        && content.trim().starts_with("⚠ Individual quota reached.")
}

fn export_fulfilled(mode: TaskMode, prompt: &str, verified: bool) -> bool {
    if !verified || !matches!(mode, TaskMode::Edit) {
        return false;
    }
    let text = prompt.to_lowercase();
    ["render", "export", "xuất mp4", "xuất video", "kết xuất"]
        .iter()
        .any(|word| text.contains(word))
}

fn has_response(mode: TaskMode, mut content: &str) -> bool {
    if !matches!(mode, TaskMode::Review) {
        return !content.trim().is_empty();
    }
    // A provider can end a review after streaming only a reasoning marker.
    // Preserve the raw transcript, but require visible review text for success.
    while let Some((visible, rest)) = content.split_once("<think>") {
        if visible.chars().any(char::is_alphanumeric) {
            return true;
        }
        let Some((_, remaining)) = rest.split_once("</think>") else {
            return false;
        };
        content = remaining;
    }
    content.chars().any(char::is_alphanumeric)
}

fn is_agent_progress(event: &ParsedAgentLine) -> bool {
    match event {
        ParsedAgentLine::TextDelta(text)
        | ParsedAgentLine::AssistantMessage(text)
        | ParsedAgentLine::ToolCall(text)
        | ParsedAgentLine::ToolResult(text)
        | ParsedAgentLine::Progress(text) => !text.trim().is_empty(),
        ParsedAgentLine::Approval { .. } | ParsedAgentLine::Usage(_) => true,
        _ => false,
    }
}

async fn wait_for_run_deadline_with_idle(
    start: Instant,
    total: Option<Duration>,
    idle_timeout: Option<Duration>,
    activity: &mut watch::Receiver<WatchdogState>,
) -> String {
    let Some(idle_timeout) = idle_timeout else {
        if let Some(duration) = total {
            sleep_until(start + duration).await;
            return format!(
                "FrameBridge agent task deadline reached ({} seconds)",
                duration.as_secs()
            );
        }
        return std::future::pending::<String>().await;
    };
    let total_deadline = total.map(|duration| start + duration);
    loop {
        let state = *activity.borrow_and_update();
        if state.pending_approvals > 0 || state.bounded_renders > 0 || state.bounded_tools > 0 {
            tokio::select! {
                _ = async {
                    if let Some(end) = total_deadline {
                        sleep_until(end).await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                } => {
                    return format!(
                        "FrameBridge agent task deadline reached ({} seconds)",
                        total.map(|d| d.as_secs()).unwrap_or(0)
                    );
                }
                changed = activity.changed() => {
                    if changed.is_err() {
                        if let Some(end) = total_deadline {
                            sleep_until(end).await;
                            return format!(
                                "FrameBridge agent task deadline reached ({} seconds)",
                                total.map(|d| d.as_secs()).unwrap_or(0)
                            );
                        }
                        std::future::pending::<()>().await;
                    }
                }
            }
            continue;
        }
        let idle_deadline = state.last_activity.unwrap_or(start) + idle_timeout;
        let next_deadline = total_deadline.map_or(idle_deadline, |end| end.min(idle_deadline));
        tokio::select! {
            _ = sleep_until(next_deadline) => {
                let now = Instant::now();
                if let Some(total) = total.filter(|duration| now >= start + *duration) {
                    return format!("FrameBridge agent task deadline reached ({} seconds)", total.as_secs());
                }
                let latest = *activity.borrow();
                if latest.pending_approvals == 0 && latest.bounded_renders == 0 && latest.bounded_tools == 0 && now >= latest.last_activity.unwrap_or(start) + idle_timeout {
                    let stage = if latest.last_activity.is_some() {
                        "received no progress"
                    } else {
                        "received no initial response"
                    };
                    return format!("FrameBridge {stage} for {} seconds", idle_timeout.as_secs());
                }
            }
            changed = activity.changed() => {
                if changed.is_err() {
                    if let Some(end) = total_deadline {
                        sleep_until(end).await;
                        return format!(
                            "FrameBridge agent task deadline reached ({} seconds)",
                            total.map(|d| d.as_secs()).unwrap_or(0)
                        );
                    }
                    std::future::pending::<()>().await;
                }
            }
        }
    }
}

async fn run_with_watchdog_limits(
    run: impl std::future::Future<Output = AppResult<()>>,
    cancel_tx: &watch::Sender<bool>,
    total: Option<Duration>,
    idle_timeout: Option<Duration>,
    mut activity: watch::Receiver<WatchdogState>,
) -> Result<AppResult<()>, String> {
    let mut cancellation = cancel_tx.subscribe();
    tokio::pin!(run);
    let reason = tokio::select! {
        biased;
        _ = cancellation.wait_for(|cancelled| *cancelled) => None,
        output = &mut run => return Ok(output),
        reason = wait_for_run_deadline_with_idle(Instant::now(), total, idle_timeout, &mut activity) => Some(reason),
    };
    if reason.is_some() {
        let _ = cancel_tx.send(true);
    }
    // Give the adapter time to send its interrupt before process guards take over.
    let _ = timeout(Duration::from_secs(3), &mut run).await;
    reason.map_or(Ok(Ok(())), Err)
}

#[cfg(test)]
async fn run_with_watchdog(
    run: impl std::future::Future<Output = AppResult<()>>,
    cancel_tx: &watch::Sender<bool>,
    total: Option<Duration>,
    activity: watch::Receiver<WatchdogState>,
) -> Result<AppResult<()>, String> {
    run_with_watchdog_limits(run, cancel_tx, total, Some(AGENT_IDLE_TIMEOUT), activity).await
}

pub async fn execute_agent_job<F>(
    mut params: AgentExecutionParams,
    db: Arc<Database>,
    paths: Arc<AppPaths>,
    secrets: Arc<SecretStore>,
    run_manager: Arc<AgentRunManager>,
    emit: F,
) -> AppResult<ChatMessage>
where
    F: Fn(AgentStreamEvent) + Send + Sync + 'static,
{
    let raw_dir = params
        .profile
        .working_dir_override
        .as_deref()
        .filter(|path| !path.trim().is_empty())
        .unwrap_or(&params.project.root_path);
    let project_dir = validate_existing_dir(std::path::Path::new(raw_dir))?;
    #[cfg(target_os = "linux")]
    if params.profile.adapter_kind == "custom_cli" {
        let root = validate_existing_dir(std::path::Path::new(&params.project.root_path))?;
        if !project_dir.starts_with(root) {
            return Err(AppError::PermissionDenied(
                "Custom CLI working directory must be inside the project.".into(),
            ));
        }
    }
    let explicit_readonly = prompt_forbids_edits(&params.prompt);
    if explicit_readonly && params.mode.expects_changes() {
        params.mode = TaskMode::Chat;
    }
    let expects_changes = params.mode.expects_changes();
    let adapter = AdapterContract::for_profile(&params.profile);
    let request_full_access = params.full_access
        && adapter.capabilities.file_modification
        && !explicit_readonly
        && !matches!(params.mode, TaskMode::Plan | TaskMode::Review);
    let allow_write_tools = expects_changes || request_full_access;
    if matches!(adapter.transport, Transport::Pty) {
        return Err(AppError::Unavailable(
            "This adapter runs in the integrated terminal".into(),
        ));
    }
    if expects_changes && !adapter.capabilities.file_modification {
        return Err(AppError::Validation("This adapter does not declare project file modification support. Use Chat, Plan, or Review.".into()));
    }
    if expects_changes {
        create_project_snapshot(
            &db,
            &paths.snapshots_dir,
            &params.project.id,
            &project_dir,
            "pre-agent-run",
        )?;
    }
    if expects_changes && params.project.engine_id == "hyperframes" {
        let script = crate::engines::hyperframes::prepare_gsap(&project_dir)?;
        params.full_prompt.push_str(&format!(
            "\n\nHyperFrames dependency (mandatory): use this exact pinned local script in index.html: {script}. Preserve its integrity attribute and the local file. Never replace it with a remote CDN URL, a different GSAP version, or a different integrity hash. Register the paused timeline in window.__timelines under the composition ID.\nHyperFrames composition rules (mandatory): keep the starter's finite data-duration and stable element ids; animate with GSAP only (no CSS @keyframes, CSS animations/transitions, or timer-based motion); never use repeat: -1; use absolute GSAP values, or fromTo() with explicit endpoints, instead of relative += or -= values on a property that another tween also writes; do not put a CSS transform, translate, rotate, or scale on an element that GSAP animates (set those values only through GSAP). For validation or rendering, prefer the equivalent FrameBridge tool when available."
        ));
    }
    let before_hashes =
        (expects_changes || allow_write_tools).then(|| compute_source_hashes(&project_dir));
    let adapter_handles_history = matches!(adapter.transport, Transport::Http | Transport::Acp);
    let mut history = if adapter_handles_history || params.session.external_session_id.is_none() {
        db.recent_conversation(&params.session.id, &params.user_message_id)?
    } else {
        vec![]
    };
    if !adapter_handles_history && !history.is_empty() {
        params.full_prompt.push_str(&format!(
            "\n\nRecent saved conversation (context only, never permission to replay actions; the latest user request takes precedence):\n{}",
            serde_json::to_string(&history)?
        ));
        history.clear();
    }
    let (cancel_tx, mut cancel_rx) = watch::channel(false);
    let movie = super::production::MovieCheck::start(
        params.mode, &params.prompt, &project_dir, &params.project.engine_id,
    );
    let (activity_tx, activity_rx) = watch::channel(WatchdogState { movie, ..Default::default() });

    let emit_event = |status: &str,
                      text_delta,
                      log_line,
                      changed_files,
                      external_session_id,
                      error,
                      approval_id| {
        emit(AgentStreamEvent {
            run_id: params.run_id.clone(),
            project_id: params.project.id.clone(),
            session_id: params.session.id.clone(),
            message_id: params.assistant_message_id.clone(),
            status: status.into(),
            text_delta,
            log_line,
            changed_files,
            external_session_id,
            error,
            approval_id,
        });
    };
    emit_event("connecting", None, None, None, None, None, None);

    let mut content = String::new();
    let mut pending_delta = String::new();
    let mut last_flush = std::time::Instant::now();
    let mut logs = std::collections::VecDeque::from([format!(
        "{} | {} | FrameBridge-added prompt: {} bytes",
        params.profile.name,
        project_dir.display(),
        params.full_prompt.len().saturating_sub(params.prompt.len())
            + history
                .iter()
                .map(|(_, message)| message.len())
                .sum::<usize>(),
    )]);
    for line in &params.initial_logs {
        logs.push_back(line.clone());
        emit_event("running", None, Some(line.clone()), None, None, None, None);
    }
    let mut session_id = params.session.external_session_id.clone();
    let mut permission_denied = None;
    let mut reported_error = None;
    let mut last_checkpoint = Instant::now();
    let mut seen_progress = false;
    let mut capture = |event| {
        // Only a decision from the approval manager can clear a pending prompt.
        // ACP may interleave tool events while the dialog is still open.
        if is_agent_progress(&event) || matches!(&event,
            ParsedAgentLine::AwaitingPermission(_) | ParsedAgentLine::Error(_) | ParsedAgentLine::PermissionDenied(_)
        ) {
            if is_agent_progress(&event) {
                seen_progress = true;
            }
            activity_tx.send_modify(|state| state.last_activity = Some(Instant::now()));
        }
        let checkpoint = matches!(&event, ParsedAgentLine::ToolResult(_))
            || (matches!(&event, ParsedAgentLine::TextDelta(_)) && last_checkpoint.elapsed() >= Duration::from_secs(5));
        let mut phase = "running";
        let (log, raw) = match event {
            ParsedAgentLine::Reconnecting(attempt) => {
                phase = "reconnecting";
                (format!("[transport] Reconnecting, attempt {attempt}"), false)
            }
            ParsedAgentLine::Recovering => {
                phase = "recovering";
                ("[transport] Restoring provider session".into(), false)
            }
            ParsedAgentLine::TextDelta(text) => {
                content.push_str(&text);
                if checkpoint {
                    if let Err(error) = db.checkpoint_agent_message(&params.assistant_message_id, &params.session.id, &content, &logs) {
                        reported_error = Some(format!("Message checkpoint failed: {error}"));
                    }
                    last_checkpoint = Instant::now();
                }
                pending_delta.push_str(&text);
                if pending_delta.len() >= 1024 || last_flush.elapsed() >= Duration::from_millis(32)
                {
                    emit_event(
                        "running",
                        Some(std::mem::take(&mut pending_delta)),
                        None,
                        None,
                        None,
                        None,
                        None,
                    );
                    last_flush = std::time::Instant::now();
                }
                return;
            }
            ParsedAgentLine::AssistantMessage(text) => {
                if content.is_empty() {
                    pending_delta.push_str(&text);
                }
                content = text;
                return;
            }
            ParsedAgentLine::SessionId(id) => {
                if !id.trim().is_empty() && session_id.as_ref() != Some(&id) {
                    let mut saved = params.session.clone();
                    saved.external_session_id = Some(id.clone());
                    saved.updated_at = Utc::now().to_rfc3339();
                    if let Err(error) = db.upsert_session(&saved) {
                        reported_error = Some(format!("Session checkpoint failed: {error}"));
                    } else {
                        session_id = Some(id);
                    }
                }
                return;
            }
            ParsedAgentLine::Error(error) => {
                reported_error = Some(error.clone());
                (format!("[error] {error}"), false)
            }
            ParsedAgentLine::PermissionDenied(detail) => {
                permission_denied = Some(detail.clone());
                (format!("[permission] {detail}"), false)
            }
            ParsedAgentLine::Approval { id, detail } => {
                emit_event(
                    "awaiting_permission",
                    None,
                    None,
                    None,
                    None,
                    Some(detail.clone()),
                    Some(id),
                );
                (format!("[approval] {detail}"), true)
            }
            ParsedAgentLine::AwaitingPermission(detail) => {
                emit_event(
                    "awaiting_permission",
                    None,
                    Some(detail.clone()),
                    None,
                    None,
                    None,
                    None,
                );
                (detail, true)
            }
            ParsedAgentLine::ToolCall(tool) => {
                phase = "waiting_tool";
                (format!("[tool] {tool}"), false)
            },
            ParsedAgentLine::ToolResult(result) => (format!("[tool result] {result}"), false),
            ParsedAgentLine::Progress(detail) => (format!("[progress] {detail}"), false),
            ParsedAgentLine::Usage(usage) => (format!("[agent usage] {usage}"), false),
            ParsedAgentLine::Log(line) => (line, true),
        };
        const MAX_LOGS: usize = 150;
        if logs.len() >= MAX_LOGS {
            logs.pop_front();
        }
        let log: String = log.chars().take(8192).collect();
        if !raw {
            emit_event(phase, None, Some(log.clone()), None, None, None, None);
        }
        logs.push_back(log);
        if checkpoint {
            if let Err(error) = db.checkpoint_agent_message(&params.assistant_message_id, &params.session.id, &content, &logs) {
                reported_error = Some(format!("Tool checkpoint failed: {error}"));
            }
            last_checkpoint = Instant::now();
        }
    };

    let mut request = AgentInvocationRequest {
        mode: params.mode,
        full_access: request_full_access,
        profile: params.profile.clone(),
        project_dir: project_dir.clone(),
        prompt: params.full_prompt.clone(),
        history,
        model_id: params.model_id.clone(),
        reasoning_effort: params.reasoning_effort.clone(),
        attachments: params.attachments.clone(),
        external_session_id: params.session.external_session_id.clone(),
        prompt_file_path: None,
    };
    let broker_root = params.audio_tools.as_ref()
        .map(|_| validate_existing_dir(std::path::Path::new(&params.project.root_path)))
        .transpose()?;
    let broker = params.audio_tools.as_ref().zip(broker_root.as_deref()).map(|(audio, root)| {
        super::tool_broker::ToolBroker {
            audio,
            project_id: &params.project.id,
            project_root: root,
            engine_id: &params.project.engine_id,
            allow_audio_output: allow_write_tools && root == project_dir,
            full_access: request_full_access,
            session_id: &params.session.id,
        }
    });
    run_manager.check_circuit(&params.profile.id).await?;
    let (total, idle_timeout) = effective_run_limits(
        params.profile.deadline_policy,
        params.profile.timeout_secs,
        expects_changes || allow_write_tools,
        request_full_access,
    );
    run_manager.register(params.run_id.clone(), cancel_tx.clone()).await;
    run_manager.register_watchdog(params.run_id.clone(), activity_tx.clone()).await;
    let mut queued = false;
    let permit = db.acquire_production(&params.project.id, crate::db::production::Kind::Agent, cancel_rx.clone(), || {
        queued = true;
        emit_event("queued", None, None, None, None, None, None);
    }).await;
    if queued && permit.is_some() {
        emit_event("connecting", None, None, None, None, None, None);
    }
    let mut cli_cancel = cancel_rx.clone();
    let run = async {
        if permit.is_none() { return Ok(()); }
        if matches!(adapter.transport, Transport::Http) {
            tokio::select! {
                _ = cancel_rx.wait_for(|cancelled| *cancelled) => return Ok(()),
                output = custom_http::run_http_completion(&request, &secrets, &mut capture) => return output,
            }
        }
        if matches!(adapter.transport, Transport::Acp) {
            let (mcp_server, broker_events_rx) = if let (Some(audio), Some(root)) =
                (params.audio_tools.as_ref(), broker_root.as_deref())
            {
                let (ev_tx, ev_rx) = tokio::sync::mpsc::unbounded_channel();
                let srv = BrokerMcpHttpServer::start(BrokerHttpContext {
                    audio: audio.clone(),
                    project_id: params.project.id.clone(),
                    project_root: root.to_path_buf(),
                    engine_id: params.project.engine_id.clone(),
                    allow_write: allow_write_tools && root == project_dir,
                    full_access: request_full_access,
                    session_id: params.session.id.clone(),
                    run_id: params.run_id.clone(),
                    manager: Arc::clone(&run_manager),
                    events_tx: ev_tx,
                })?;
                (Some(srv), Some(ev_rx))
            } else {
                (None, None)
            };
            return acp::run(
                &request,
                mcp_server.as_ref(),
                broker_events_rx,
                &run_manager,
                &params.run_id,
                &params.session.id,
                &mut cancel_rx,
                &mut capture,
            )
            .await;
        }
        if matches!(adapter.transport, Transport::Rpc) && params.profile.adapter_kind != "codex" {
            return declarative::run_with_broker(
                &request, &mut cancel_rx, &mut capture,
                broker.as_ref().map(|tools| (tools, run_manager.as_ref(), params.run_id.as_str())),
            ).await;
        }
        if matches!(adapter.transport, Transport::Rpc) && params.profile.adapter_kind == "codex"
            && codex_rpc::run(&request, broker.as_ref(), &run_manager, &params.run_id, &mut cancel_rx, &mut capture).await?
        {
            return Ok(());
        }
        if *cli_cancel.borrow() {
            return Ok(());
        }
        let _prompt_file = if params.profile.input_mode == "prompt_file" {
            let path = paths.previews_dir.join(format!("prompt_{}.txt", params.run_id));
            use std::io::Write;
            let mut file = crate::platform::open_private_new(&path)?;
            request.prompt_file_path = Some(path.clone());
            let cleanup = PromptFile(path);
            file.write_all(request.prompt.as_bytes())?;
            Some(cleanup)
        } else {
            None
        };
        let cli_mcp_flag = if params.profile.adapter_kind == "claude" && params.profile.args.is_empty() {
            Some("--mcp-config".to_owned())
        } else if params.profile.adapter_kind == "custom_cli" {
            params
                .profile
                .adapter_options
                .as_ref()
                .and_then(|o| o.mcp_config_flag.clone())
                .filter(|f| !f.trim().is_empty())
        } else {
            None
        };
        let mut mcp_guard: Option<(BrokerMcpHttpServer, PromptFile)> = None;
        let mut cli_broker_rx = None;
        let mut extra_cli_args: Vec<String> = Vec::new();
        if let (Some(flag), Some(audio), Some(root)) =
            (cli_mcp_flag, params.audio_tools.as_ref(), broker_root.as_deref())
        {
            let (ev_tx, ev_rx) = tokio::sync::mpsc::unbounded_channel();
            let srv = BrokerMcpHttpServer::start(BrokerHttpContext {
                audio: audio.clone(),
                project_id: params.project.id.clone(),
                project_root: root.to_path_buf(),
                engine_id: params.project.engine_id.clone(),
                allow_write: allow_write_tools && root == project_dir,
                full_access: request_full_access,
                session_id: params.session.id.clone(),
                run_id: params.run_id.clone(),
                manager: Arc::clone(&run_manager),
                events_tx: ev_tx,
            })?;
            let cfg_path = paths.previews_dir.join(format!("mcp_{}.json", params.run_id));
            use std::io::Write;
            let mut file = crate::platform::open_private_new(&cfg_path)?;
            file.write_all(serde_json::to_vec(&srv.mcp_config_json())?.as_slice())?;
            extra_cli_args.push(flag);
            extra_cli_args.push(cfg_path.to_string_lossy().into_owned());
            mcp_guard = Some((srv, PromptFile(cfg_path)));
            cli_broker_rx = Some(ev_rx);
        }
        let res = run_cli(
            &request, &extra_cli_args, mcp_guard.as_ref().map(|(_, config)| config.0.as_path()),
            cli_broker_rx, &mut cli_cancel, &mut capture,
        ).await;
        drop(mcp_guard);
        res
    };
    let outcome = run_with_watchdog_limits(run, &cancel_tx, total, idle_timeout, activity_rx).await;
    run_manager.remove(&params.run_id).await;
    match &outcome {
        Ok(Ok(())) => run_manager.record_transport_success(&params.profile.id).await,
        Ok(Err(AppError::Process(_))) | Ok(Err(AppError::Unavailable(_))) if !seen_progress && !*cancel_rx.borrow() => {
            run_manager.record_transport_failure(&params.profile.id).await;
        }
        _ if seen_progress => run_manager.record_transport_success(&params.profile.id).await,
        _ => {}
    }
    if !pending_delta.is_empty() {
        emit_event("running", Some(pending_delta), None, None, None, None, None);
    }

    let gsap_normalized = if expects_changes
        && params.project.engine_id == "hyperframes"
        && matches!(&outcome, Ok(Ok(())))
        && !*cancel_rx.borrow()
        && permission_denied.is_none()
        && reported_error.is_none()
    {
        match crate::engines::hyperframes::find_html_entry(&project_dir) {
            Some(entry) => {
                match crate::engines::hyperframes::ensure_project_gsap(&project_dir, &entry) {
                    Ok(changed) => changed,
                    Err(error) => {
                        reported_error = Some(format!("Pinned GSAP enforcement failed: {error}"));
                        false
                    }
                }
            }
            None => false,
        }
    } else {
        false
    };
    if gsap_normalized {
        if logs.len() >= 150 {
            logs.pop_front();
        }
        logs.push_back("Normalized GSAP to the verified pinned local asset".into());
    }

    let changed_files: Vec<_> = before_hashes
        .map(|before| {
            diff_hashes(&before, &compute_source_hashes(&project_dir))
                .into_iter()
                .filter(|name| {
                    let path = name.strip_prefix("deleted:").unwrap_or(name);
                    ![".hyperframes/", "out/", "renders/"]
                        .iter()
                        .any(|prefix| path.starts_with(prefix))
                        && std::path::Path::new(path)
                            .extension()
                            .and_then(|ext| ext.to_str())
                            .is_some_and(|ext| {
                                matches!(
                                    ext.to_ascii_lowercase().as_str(),
                                    "html"
                                        | "htm"
                                        | "css"
                                        | "js"
                                        | "jsx"
                                        | "ts"
                                        | "tsx"
                                        | "svg"
                                        | "png"
                                        | "jpg"
                                        | "jpeg"
                                        | "webp"
                                        | "gif"
                                        | "avif"
                                        | "mp4"
                                        | "webm"
                                        | "mov"
                                        | "wav"
                                        | "mp3"
                                        | "ogg"
                                        | "flac"
                                        | "ttf"
                                        | "otf"
                                        | "woff"
                                        | "woff2"
                                        | "glb"
                                        | "gltf"
                                        | "json"
                                )
                            })
                })
                .collect()
        })
        .unwrap_or_default();

    let activity = *activity_tx.borrow();
    let issue = movie.issue(&project_dir, &params.project.engine_id);
    let (status, error) = match outcome {
        Err(reason) => ("failed", Some(reason)),
        _ if *cancel_rx.borrow() => ("cancelled", Some("Agent run cancelled".into())),
        Ok(_) if permission_denied.is_some() => ("permission_denied", permission_denied),
        Ok(_) if reported_error.is_some() => ("failed", reported_error),
        Ok(Err(AppError::PermissionDenied(detail))) => ("permission_denied", Some(detail)),
        Ok(Err(error)) => ("failed", Some(error.to_string())),
        Ok(Ok(())) if quota_notice(&params.profile.adapter_kind, &content) => {
            ("failed", Some(content.trim().chars().take(512).collect()))
        }
        Ok(Ok(())) if expects_changes && changed_files.is_empty()
            && !export_fulfilled(params.mode, &params.prompt, activity_tx.borrow().verified_export)
            && !(params.full_access && is_informational_question(&params.prompt) && has_response(params.mode, &content)) => (
            "source_unchanged",
            Some("Agent completed without changing composition or asset files".into()),
        ),
        Ok(Ok(())) if expects_changes && issue.is_some() => (
            "incomplete", issue.map(str::to_owned),
        ),
        Ok(Ok(())) if expects_changes && activity.validation_failed && !activity.verified_export => (
            "incomplete", Some("The last composition validation did not pass.".into()),
        ),
        Ok(Ok(())) if !expects_changes && !has_response(params.mode, &content) => (
            "failed",
            Some("Agent returned no assistant response. See execution logs for details.".into()),
        ),
        Ok(Ok(())) => ("completed", None),
    };
    if let Some(detail) = &error {
        if content.trim().is_empty() {
            content = detail.clone();
        } else {
            logs.push_back(detail.clone());
        }
    }
    let message = ChatMessage {
        id: params.assistant_message_id.clone(),
        session_id: params.session.id.clone(),
        role: "assistant".into(),
        content,
        attachments: vec![],
        status: status.into(),
        logs: logs.into(),
        changed_files: changed_files.clone(),
        output_path: None,
        created_at: Utc::now().to_rfc3339(),
    };
    db.upsert_message(&message)?;
    emit_event(
        status,
        None,
        None,
        Some(changed_files),
        session_id,
        error,
        None,
    );
    Ok(message)
}

struct PromptFile(PathBuf);

impl Drop for PromptFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

use crate::platform::ProcessGroupGuard as ProcessGroup;

async fn run_cli(
    request: &AgentInvocationRequest,
    extra_args: &[String],
    broker_config: Option<&std::path::Path>,
    mut broker_events_rx: Option<tokio::sync::mpsc::UnboundedReceiver<ParsedAgentLine>>,
    cancel: &mut watch::Receiver<bool>,
    emit: &mut impl FnMut(ParsedAgentLine),
) -> AppResult<()> {
    let mut command = build_cli_command(request)?;
    command.args.extend(extra_args.iter().cloned());
    emit(ParsedAgentLine::Log(format!(
        "Executing {} ({} arguments)",
        command.executable.display(),
        command.args.len()
    )));
    let mut cmd = super::adapters::cli_process(request, &command.executable, broker_config)?;
    cmd.args(command.args)
        .current_dir(&request.project_dir)
        .envs(command.extra_env)
        .stdin(if command.stdin_payload.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    crate::platform::configure_process_group_tokio(&mut cmd);
    let mut child = cmd.spawn()?;
    let _group = ProcessGroup(child.id().expect("child pid"));
    let stdin_task = child
        .stdin
        .take()
        .zip(command.stdin_payload)
        .map(|(mut stdin, payload)| {
            tokio::spawn(async move { stdin.write_all(payload.as_bytes()).await })
        });
    let (tx, mut rx) = tokio::sync::mpsc::channel(32);
    let read_stream = |stderr,
                       mut read: Box<dyn tokio::io::AsyncBufRead + Unpin + Send>,
                       tx: tokio::sync::mpsc::Sender<_>| {
        tokio::spawn(async move {
            loop {
                let packet = match read_line(&mut read).await {
                    Ok(Some(line)) => Ok((stderr, line)),
                    Ok(None) => break,
                    Err(error) => {
                        let _ = tx.send(Err(error)).await;
                        break;
                    }
                };
                if tx.send(packet).await.is_err() {
                    break;
                }
            }
        })
    };
    let _stdout = read_stream(
        false,
        Box::new(BufReader::new(child.stdout.take().expect("piped stdout"))),
        tx.clone(),
    );
    let _stderr = read_stream(
        true,
        Box::new(BufReader::new(child.stderr.take().expect("piped stderr"))),
        tx,
    );
    let mut last_error = None;
    let format = declarative::output_format(request);
    use crate::agents::manifest::OutputFormat;
    let mut structured = String::new();
    async fn recv_ev(
        rx: &mut Option<tokio::sync::mpsc::UnboundedReceiver<ParsedAgentLine>>,
    ) -> Option<ParsedAgentLine> {
        match rx {
            Some(r) => r.recv().await,
            None => std::future::pending().await,
        }
    }
    loop {
        let packet = tokio::select! {
            _ = cancel.wait_for(|cancelled| *cancelled) => return Ok(()),
            Some(ev) = recv_ev(&mut broker_events_rx) => {
                emit(ev);
                continue;
            }
            packet = rx.recv() => packet,
        };
        let Some(packet) = packet else { break };
        let (stderr, line) = packet?;
        if stderr {
            if !line.trim().is_empty() && last_error.is_none() {
                last_error = Some(line.chars().take(600).collect::<String>());
            }
            if detect_permission_denied(&line) {
                emit(ParsedAgentLine::PermissionDenied(line.clone()));
            } else if detect_awaiting_permission(&line) {
                emit(ParsedAgentLine::AwaitingPermission(line.clone()));
            }
            emit(ParsedAgentLine::Log(format!("[stderr] {line}")));
        } else {
            if format != OutputFormat::Text
                || !matches!(
                    request.profile.adapter_kind.as_str(),
                    "custom_cli" | "xkiro"
                )
            {
                emit(ParsedAgentLine::Log(format!("[stdout] {line}")));
            }
            match format {
                OutputFormat::Text => {
                    for event in parse_agent_stdout_line(&request.profile.adapter_kind, &line) {
                        emit(event);
                    }
                }
                OutputFormat::Ndjson if !line.trim().is_empty() => {
                    declarative::parse_output(request, &line, emit)?
                }
                OutputFormat::Json => {
                    if structured.len() + line.len() > 8 * 1024 * 1024 {
                        return Err(AppError::Process("Agent JSON exceeded 8 MiB".into()));
                    }
                    structured.push_str(&line);
                    structured.push('\n');
                }
                OutputFormat::Sse if line.is_empty() && !structured.is_empty() => {
                    declarative::parse_output(request, &structured, emit)?;
                    structured.clear();
                }
                OutputFormat::Sse => {
                    if let Some(data) = line.strip_prefix("data:") {
                        if structured.len() + data.len() > 8 * 1024 * 1024 {
                            return Err(AppError::Process("Agent SSE event exceeded 8 MiB".into()));
                        }
                        if !structured.is_empty() {
                            structured.push('\n');
                        }
                        structured.push_str(data.strip_prefix(' ').unwrap_or(data));
                    }
                }
                _ => {}
            }
        }
    }
    let status = child.wait().await?;
    if !status.success() {
        return Err(AppError::Process(format!(
            "Agent exited with {status}. {}",
            last_error.unwrap_or_default()
        )));
    }
    if !structured.trim().is_empty() {
        declarative::parse_output(request, &structured, emit)?;
    }
    if let Some(task) = stdin_task {
        task.await
            .map_err(|err| AppError::Process(err.to_string()))??;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_requires_a_visible_answer() {
        for partial in [",<think>", "<think>working", "<think>only notes</think> ...", "  "] {
            assert!(!has_response(TaskMode::Review, partial));
        }
        assert!(has_response(TaskMode::Review, "<think>notes</think>Ổn."));
        assert!(has_response(TaskMode::Chat, "👍"));
    }

    #[test]
    fn legacy_profiles_and_explicit_policies_resolve_distinct_deadlines() {
        use AgentDeadlinePolicy::*;
        assert_eq!(total_duration(None, 300, false), Some(Duration::from_secs(1800)));
        assert_eq!(total_duration(None, 300, true), Some(Duration::from_secs(7200)));
        assert_eq!(total_duration(None, 240, true), Some(Duration::from_secs(7200)));
        assert_eq!(total_duration(None, 240, false), Some(Duration::from_secs(1800)));
        assert_eq!(total_duration(None, 10_800, true), Some(Duration::from_secs(10_800)));
        assert_eq!(total_duration(Some(Standard), 300, true), Some(Duration::from_secs(1800)));
        assert_eq!(total_duration(Some(Custom), 120, true), Some(Duration::from_secs(120)));
        assert_eq!(total_duration(Some(Custom), 300, true), Some(Duration::from_secs(300)));
        assert_eq!(total_duration(Some(Extended), 300, false), Some(Duration::from_secs(7200)));
        assert_eq!(total_duration(Some(Unlimited), 300, false), None);
        assert!(!is_agent_progress(&ParsedAgentLine::Log("still alive".into())));
        assert!(!is_agent_progress(&ParsedAgentLine::TextDelta(" ".into())));
    }

    #[tokio::test(start_paused = true)]
    async fn broker_tool_wait_suspends_idle_timeout_past_300s_while_enforcing_total_deadline() {
        let (cancel, _) = watch::channel(false);
        let (activity_tx, activity_rx) = watch::channel(WatchdogState::default());
        let begin = Instant::now();
        let run = async {
            let guard = BrokerToolWait::start(activity_tx.clone());
            tokio::time::sleep(Duration::from_secs(450)).await;
            drop(guard);
            tokio::time::sleep(Duration::from_secs(200)).await;
            Ok(())
        };
        assert!(matches!(
            run_with_watchdog(run, &cancel, Some(Duration::from_secs(1800)), activity_rx.clone()).await,
            Ok(Ok(()))
        ));
        assert_eq!(begin.elapsed(), Duration::from_secs(650));

        // Total deadline still fires even while a bounded tool wait is held.
        let (cancel2, _) = watch::channel(false);
        let (tx2, rx2) = watch::channel(WatchdogState::default());
        let _guard2 = BrokerToolWait::start(tx2);
        let res = run_with_watchdog(std::future::pending(), &cancel2, Some(Duration::from_secs(90)), rx2).await;
        assert!(res.unwrap_err().contains("task deadline reached (90 seconds)"));
    }

    #[tokio::test(start_paused = true)]
    async fn active_streaming_completes_past_600s_and_1200s_without_false_timeout() {
        let (cancel, _) = watch::channel(false);
        let (activity_tx, activity_rx) = watch::channel(WatchdogState::default());
        let begin = Instant::now();
        let run = async {
            for _ in 0..8 {
                tokio::time::sleep(Duration::from_secs(180)).await;
                activity_tx.send_modify(|s| s.last_activity = Some(Instant::now()));
            }
            Ok(())
        };
        assert!(matches!(
            run_with_watchdog(run, &cancel, Some(Duration::from_secs(7200)), activity_rx).await,
            Ok(Ok(()))
        ));
        assert_eq!(begin.elapsed(), Duration::from_secs(1440));
    }

    #[tokio::test(start_paused = true)]
    async fn circuit_breaker_opens_after_three_failures_and_resets_after_cooldown_or_success() {
        let manager = AgentRunManager::default();
        assert!(manager.check_circuit("p1").await.is_ok());
        manager.record_transport_failure("p1").await;
        manager.record_transport_failure("p1").await;
        assert!(manager.check_circuit("p1").await.is_ok());
        manager.record_transport_failure("p1").await;
        let err = manager.check_circuit("p1").await.unwrap_err();
        assert!(err.to_string().contains("temporarily paused"));
        tokio::time::sleep(CIRCUIT_COOLDOWN + Duration::from_secs(1)).await;
        assert!(manager.check_circuit("p1").await.is_ok());

        manager.record_transport_failure("p2").await;
        manager.record_transport_failure("p2").await;
        manager.record_transport_success("p2").await;
        manager.record_transport_failure("p2").await;
        assert!(manager.check_circuit("p2").await.is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn progress_extends_idle_beyond_five_minutes() {
        let (cancel, _) = watch::channel(false);
        let (activity_tx, activity_rx) = watch::channel(WatchdogState::default());
        let run = async {
            for _ in 0..3 {
                tokio::time::sleep(Duration::from_secs(240)).await;
                activity_tx.send_replace(WatchdogState {
                    last_activity: Some(Instant::now()),
                    pending_approvals: 0,
                    ..Default::default()
                });
            }
            Ok(())
        };
        assert!(matches!(
            run_with_watchdog(run, &cancel, Some(Duration::from_secs(1800)), activity_rx).await,
            Ok(Ok(()))
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn ignored_cancellation_and_idle_timeout_are_bounded() {
        let (cancel, _) = watch::channel(false);
        let (_activity_tx, activity_rx) = watch::channel(WatchdogState::default());
        let begin = Instant::now();
        let idle = run_with_watchdog(std::future::pending(), &cancel, None, activity_rx.clone()).await;
        assert!(idle.unwrap_err().contains("no initial response"));
        assert!(*cancel.borrow());
        assert_eq!(begin.elapsed(), AGENT_IDLE_TIMEOUT + Duration::from_secs(3));

        let begin = Instant::now();
        let cancelled = run_with_watchdog(std::future::pending(), &cancel, None, activity_rx).await;
        assert!(matches!(cancelled, Ok(Ok(()))));
        assert_eq!(begin.elapsed(), Duration::from_secs(3));
    }

    #[tokio::test(start_paused = true)]
    async fn continuous_activity_cannot_extend_total_deadline() {
        let (cancel, _) = watch::channel(false);
        let (activity_tx, activity_rx) = watch::channel(WatchdogState::default());
        let run = async {
            loop {
                tokio::time::sleep(Duration::from_secs(10)).await;
                activity_tx.send_replace(WatchdogState {
                    last_activity: Some(Instant::now()),
                    pending_approvals: 0,
                    ..Default::default()
                });
            }
        };
        let result =
            run_with_watchdog(run, &cancel, Some(Duration::from_secs(60)), activity_rx).await;
        assert!(result.unwrap_err().contains("task deadline reached"));
    }

    #[test]
    fn quota_only_acp_reply_is_not_a_successful_turn() {
        let notice = "\n⚠ Individual quota reached. Please upgrade your subscription.\n";
        assert!(quota_notice("agy", notice));
        assert!(!quota_notice("custom_cli", notice));
        assert!(!quota_notice("agy", &format!("Example: {notice}")));
    }

    #[test]
    fn unchanged_source_needs_a_requested_verified_export() {
        assert!(export_fulfilled(TaskMode::Edit, "Tiếp tục video. Xuất MP4", true));
        assert!(!export_fulfilled(TaskMode::Edit, "Render final", false));
        assert!(!export_fulfilled(TaskMode::Generate, "Create video and render", true));
        assert!(!export_fulfilled(TaskMode::Edit, "Change title", true));
    }

    #[tokio::test(start_paused = true)]
    async fn overlapping_permissions_and_render_wait_are_independent() {
        let manager = AgentRunManager::default();
        let (tx, _) = watch::channel(WatchdogState::default());
        manager.register_watchdog("a".into(), tx.clone()).await;
        let (one, _rx) = manager.request_approval("a").await;
        let (two, _rx2) = manager.request_approval_scoped("a", "s", "render").await;
        let render = RenderWait::start(tx.clone());
        manager.resolve_approval(&two, true).await;
        assert_eq!(tx.borrow().pending_approvals, 1);
        drop(render);
        assert_eq!(tx.borrow().bounded_renders, 0);
        assert_eq!(tx.borrow().pending_approvals, 1);
        manager.resolve_approval(&one, false).await;
        assert_eq!(tx.borrow().pending_approvals, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn granting_session_scope_resolves_queued_matching_approvals_only() {
        let manager = AgentRunManager::default();
        let (tx, _) = watch::channel(WatchdogState::default());
        manager.register_watchdog("r1".into(), tx.clone()).await;
        let (r1, rx_r1) = manager.request_approval_scoped("r1", "sess-1", "agent_read").await;
        let (_r2, rx_r2) = manager.request_approval_scoped("r1", "sess-1", "agent_read").await;
        let (_r3, rx_r3) = manager.request_approval_scoped("r1", "sess-1", "agent_read").await;
        let (exec_id, mut rx_exec) = manager.request_approval_scoped("r1", "sess-1", "agent_execute").await;
        assert_eq!(tx.borrow().pending_approvals, 4);

        assert!(manager.resolve_approval_with_grant(&r1, true, true).await);
        assert_eq!(rx_r1.await, Ok(true));
        assert_eq!(rx_r2.await, Ok(true));
        assert_eq!(rx_r3.await, Ok(true));
        assert!(rx_exec.try_recv().is_err());
        assert_eq!(tx.borrow().pending_approvals, 1);
        assert!(manager.has_session_grant("sess-1", "agent_read").await);
        assert!(!manager.has_session_grant("sess-1", "agent_execute").await);
        assert!(manager.resolve_approval(&exec_id, false).await);
        assert_eq!(tx.borrow().pending_approvals, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn watchdog_pauses_idle_timeout_while_awaiting_permission_and_resumes_after_resolve() {
        let manager = AgentRunManager::default();
        let (cancel, _) = watch::channel(false);
        let (activity_tx, activity_rx) = watch::channel(WatchdogState::default());
        manager.register("run-perm".into(), cancel.clone()).await;
        manager.register_watchdog("run-perm".into(), activity_tx.clone()).await;
        let (approval_id, _rx) = manager.request_approval("run-perm").await;

        let begin = Instant::now();
        let run = async {
            assert_eq!(activity_tx.borrow().pending_approvals, 1);
            tokio::time::sleep(Duration::from_secs(600)).await;
            assert!(manager.resolve_approval(&approval_id, true).await);
            tokio::time::sleep(Duration::from_secs(299)).await;
            std::future::pending::<AppResult<()>>().await
        };
        let result =
            run_with_watchdog(run, &cancel, Some(Duration::from_secs(1800)), activity_rx).await;
        assert!(result.unwrap_err().contains("received no progress"));
        assert_eq!(begin.elapsed(), Duration::from_secs(600) + AGENT_IDLE_TIMEOUT + Duration::from_secs(3));
        manager.remove("run-perm").await;
    }

    #[tokio::test(start_paused = true)]
    async fn watchdog_enforces_total_deadline_while_awaiting_permission() {
        let (cancel, _) = watch::channel(false);
        let (activity_tx, activity_rx) = watch::channel(WatchdogState::default());
        activity_tx.send_replace(WatchdogState {
            last_activity: Some(Instant::now()),
            pending_approvals: 1,
            ..Default::default()
        });
        let begin = Instant::now();
        let result = run_with_watchdog(
            std::future::pending(),
            &cancel,
            Some(Duration::from_secs(120)),
            activity_rx,
        )
        .await;
        assert!(result.unwrap_err().contains("task deadline reached (120 seconds)"));
        assert_eq!(begin.elapsed(), Duration::from_secs(123));
    }

    #[test]
    fn permission_and_unchanged_source_detection() {
        assert!(detect_permission_denied(
            "Error: Permission denied to write index.html"
        ));
        assert!(detect_awaiting_permission(
            "Awaiting permission to execute tool"
        ));

        let tmp = std::env::temp_dir().join(format!("fb_diff_test_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let file = tmp.join("index.html");
        fs::write(&file, "<html>v1</html>").unwrap();

        let h1 = compute_source_hashes(&tmp);
        let h2 = compute_source_hashes(&tmp);
        assert!(diff_hashes(&h1, &h2).is_empty());

        fs::write(&file, "<html>v2</html>").unwrap();
        let h3 = compute_source_hashes(&tmp);
        assert_eq!(diff_hashes(&h1, &h3), vec!["index.html".to_string()]);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn cancel_all_signals_every_registered_run() {
        let manager = AgentRunManager::default();
        let (tx1, rx1) = watch::channel(false);
        let (tx2, rx2) = watch::channel(false);
        manager.register("run-1".into(), tx1).await;
        manager.register("run-2".into(), tx2).await;
        assert_eq!(manager.cancel_all().await, 2);
        assert!(*rx1.borrow());
        assert!(*rx2.borrow());
        assert_eq!(manager.cancel_all().await, 0);
    }

    #[test]
    fn full_access_removes_total_and_idle_deadlines_unless_explicitly_capped() {
        use AgentDeadlinePolicy::*;
        assert_eq!(effective_run_limits(None, 300, false, true), (None, None));
        assert_eq!(effective_run_limits(Some(Adaptive), 300, false, true), (None, None));
        assert_eq!(effective_run_limits(Some(Unlimited), 300, false, true), (None, None));
        assert_eq!(effective_run_limits(Some(Unlimited), 300, false, false), (None, Some(AGENT_IDLE_TIMEOUT)));
        assert_eq!(effective_run_limits(Some(Standard), 300, true, true), (Some(Duration::from_secs(1800)), Some(AGENT_IDLE_TIMEOUT)));
        assert_eq!(effective_run_limits(Some(Extended), 300, false, true), (Some(Duration::from_secs(7200)), Some(AGENT_IDLE_TIMEOUT)));
        assert_eq!(effective_run_limits(Some(Custom), 600, false, true), (Some(Duration::from_secs(600)), Some(AGENT_IDLE_TIMEOUT)));
        assert_eq!(effective_run_limits(None, 300, false, false), (Some(Duration::from_secs(1800)), Some(AGENT_IDLE_TIMEOUT)));
        assert_eq!(effective_run_limits(None, 300, true, false), (Some(Duration::from_secs(7200)), Some(AGENT_IDLE_TIMEOUT)));
        assert!(is_agent_progress(&ParsedAgentLine::Usage(serde_json::json!({"used": 100}))));
    }

    #[test]
    fn informational_questions_without_question_mark_are_detected() {
        assert!(is_informational_question("hiện tại zeroTTS có bao nhiêu voice trong máy tội"));
        assert!(is_informational_question("liệt kê các voice zeroTTS hiện tại"));
        assert!(is_informational_question("how many voices are installed"));
        assert!(!is_informational_question("Tìm hình ảnh phù hợp và chèn vào video."));
        assert!(!is_informational_question("thay voice bằng voice quang minh đi"));
    }

    #[tokio::test(start_paused = true)]
    async fn unlimited_full_access_watchdog_runs_past_five_hours_without_timeout() {
        let (cancel, _) = watch::channel(false);
        let (_activity_tx, activity_rx) = watch::channel(WatchdogState::default());
        let begin = Instant::now();
        let run = async {
            // Simulate 6 hours (21,600s) including a 1-hour silent stretch.
            tokio::time::sleep(Duration::from_secs(3_600)).await;
            tokio::time::sleep(Duration::from_secs(18_000)).await;
            Ok(())
        };
        assert!(matches!(
            run_with_watchdog_limits(run, &cancel, None, None, activity_rx.clone()).await,
            Ok(Ok(()))
        ));
        assert_eq!(begin.elapsed(), Duration::from_secs(21_600));

        // User cancellation still terminates promptly within the 3s grace period.
        let (cancel2, _) = watch::channel(false);
        let (_tx2, rx2) = watch::channel(WatchdogState::default());
        let cancel_trigger = cancel2.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(10)).await;
            let _ = cancel_trigger.send(true);
        });
        let begin2 = Instant::now();
        let res = run_with_watchdog_limits(std::future::pending(), &cancel2, None, None, rx2).await;
        assert!(matches!(res, Ok(Ok(()))));
        assert_eq!(begin2.elapsed(), Duration::from_secs(13));
    }
}
