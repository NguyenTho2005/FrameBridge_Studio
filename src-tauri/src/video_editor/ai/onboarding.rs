//! Universal Agent Auto-Onboarding, Protocol Selection & Compatibility Verification.
//! Detects actual supported integration pathways without guessing unsupported CLI flags
//! and executes live read + reversible-edit probes inside a disposable isolated NLE project.
use crate::agents::adapters::custom_http::run_http_completion;
use crate::agents::adapters::{
    build_cli_command, parse_agent_stdout_line, AgentInvocationRequest, ParsedAgentLine, TaskMode,
};
use crate::agents::discovery::DiscoveredAgent;
use crate::agents::runner::kill_process_group;
use crate::db::models::AgentProfile;
use crate::error::{AppError, AppResult};
use crate::paths::{resolve_executable, SecretStore};
use crate::video_editor::ai::agent_orchestrator::{
    extract_transaction_from_text, synthesize_local_transaction,
};
use crate::video_editor::ai::skill_generator::{generate_editor_skill, SkillTier};
use crate::video_editor::storage::NleDatabase;
use crate::video_editor::transactions::{commit_transaction, preview_transaction, TX_SCHEMA_VERSION};
use crate::video_editor::types::{
    ClipKind, NleClip, NlePermissionPolicy, NleTimeline, RationalFps,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditingProtocol {
    NativeFunctionCalling,
    Mcp,
    CliBridge,
    JsonRpc,
    Http,
    StructuredJsonPlan,
    InteractivePtyCli,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentEditingCompatibility {
    pub profile_id: String,
    pub adapter_kind: String,
    pub selected_protocol: EditingProtocol,
    pub available_protocols: Vec<EditingProtocol>,
    pub chat_supported: bool,
    pub model_discovery_supported: bool,
    pub project_analysis_supported: bool,
    pub direct_editing_supported: bool,
    pub structured_plan_editing_supported: bool,
    pub streaming_supported: bool,
    pub session_continuation_supported: bool,
    pub cancellation_supported: bool,
    pub verified_by_live_test: bool,
    pub notes: Vec<String>,
    pub limitations: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingStepOutcome {
    pub step: String,
    pub status: String, // "PASS" | "FAIL" | "BLOCKED"
    pub latency_ms: u64,
    pub detail: String,
    pub response_excerpt: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentOnboardingTestReport {
    pub profile_id: String,
    pub model_id: Option<String>,
    pub selected_protocol: EditingProtocol,
    pub read_test: OnboardingStepOutcome,
    pub edit_test: OnboardingStepOutcome,
    pub rollback_verified: bool,
    pub compatibility: AgentEditingCompatibility,
}

fn executable_exists(profile: &AgentProfile, discovered: Option<&DiscoveredAgent>) -> bool {
    if let Some(ref p) = profile.executable_path {
        let pb = Path::new(p);
        if pb.is_file() || resolve_executable(p).is_some() {
            return true;
        }
    }
    discovered
        .and_then(|d| d.executable_path.as_deref())
        .is_some_and(|p| Path::new(p).is_file())
}

/// Automatically selects the best verified editing protocol from actual advertised/configured
/// capabilities without guessing unsupported flags or claiming unverified compatibility.
pub fn detect_agent_editing_protocols(
    profile: Option<&AgentProfile>,
    discovered: Option<&DiscoveredAgent>,
) -> AgentEditingCompatibility {
    let Some(prof) = profile else {
        return AgentEditingCompatibility {
            profile_id: "local-planner".into(),
            adapter_kind: "local-planner".into(),
            selected_protocol: EditingProtocol::StructuredJsonPlan,
            available_protocols: vec![EditingProtocol::StructuredJsonPlan],
            chat_supported: false,
            model_discovery_supported: false,
            project_analysis_supported: true,
            direct_editing_supported: true,
            structured_plan_editing_supported: true,
            streaming_supported: false,
            session_continuation_supported: false,
            cancellation_supported: true,
            verified_by_live_test: false,
            notes: vec![
                "Built-in deterministic offline planner emitting schema_version 1.0 editing transactions.".into(),
            ],
            limitations: vec![
                "Does not perform open-ended natural language chat or require external AI models.".into(),
            ],
        };
    };

    let kind = prof.adapter_kind.as_str();
    let mut notes = Vec::new();
    let mut limitations = Vec::new();

    match kind {
        "opencode" | "codex" | "claude" | "gemini" | "agy" => {
            let bin_ok = executable_exists(prof, discovered);
            let caps = discovered.map(|d| &d.capabilities);
            if !bin_ok {
                limitations.push(format!(
                    "Executable for '{kind}' was not found on PATH or configured path."
                ));
            } else {
                notes.push(format!(
                    "Selected structured_json_plan over verified '{kind}' CLI transport; optional --nle-mcp and --nle-exec bridges are also available."
                ));
            }
            if let Some(d) = discovered {
                if !d.auth_status.eq_ignore_ascii_case("authenticated")
                    && !d.auth_status.eq_ignore_ascii_case("ready")
                    && !d.auth_status.eq_ignore_ascii_case("ok")
                    && !d.auth_status.eq_ignore_ascii_case("unknown")
                {
                    limitations.push(format!(
                        "Auth status reported by probe: {} ({})",
                        d.auth_status,
                        d.auth_detail.as_deref().unwrap_or("")
                    ));
                }
            }
            limitations.push(
                "Native function calling is not assumed for CLI wrappers; FrameBridge falls back to validated fenced JSON editing transactions.".into(),
            );
            AgentEditingCompatibility {
                profile_id: prof.id.clone(),
                adapter_kind: kind.into(),
                selected_protocol: EditingProtocol::StructuredJsonPlan,
                available_protocols: if bin_ok {
                    vec![
                        EditingProtocol::StructuredJsonPlan,
                        EditingProtocol::CliBridge,
                        EditingProtocol::Mcp,
                    ]
                } else {
                    vec![]
                },
                chat_supported: bin_ok,
                model_discovery_supported: caps.is_some_and(|c| c.supports_model_discovery),
                project_analysis_supported: bin_ok,
                direct_editing_supported: bin_ok,
                structured_plan_editing_supported: bin_ok,
                streaming_supported: caps.is_some_and(|c| c.supports_streaming),
                session_continuation_supported: caps.is_some_and(|c| c.supports_sessions),
                cancellation_supported: bin_ok,
                verified_by_live_test: false,
                notes,
                limitations,
            }
        }
        "xkiro" => {
            let bin_ok = executable_exists(prof, discovered);
            if !bin_ok {
                limitations.push("Executable for 'xkiro' (xkcode) was not found.".into());
            } else {
                notes.push("One-shot CLI text output parsed for structured JSON editing transactions.".into());
            }
            limitations.push("Model discovery and session continuation are not supported by xkcode CLI.".into());
            AgentEditingCompatibility {
                profile_id: prof.id.clone(),
                adapter_kind: kind.into(),
                selected_protocol: EditingProtocol::StructuredJsonPlan,
                available_protocols: if bin_ok {
                    vec![
                        EditingProtocol::StructuredJsonPlan,
                        EditingProtocol::InteractivePtyCli,
                    ]
                } else {
                    vec![]
                },
                chat_supported: bin_ok,
                model_discovery_supported: false,
                project_analysis_supported: bin_ok,
                direct_editing_supported: bin_ok,
                structured_plan_editing_supported: bin_ok,
                streaming_supported: bin_ok,
                session_continuation_supported: false,
                cancellation_supported: bin_ok,
                verified_by_live_test: false,
                notes,
                limitations,
            }
        }
        "custom_cli" => {
            let bin_ok = executable_exists(prof, discovered);
            if !bin_ok {
                limitations.push("Configured custom_cli executable does not exist or is not on PATH.".into());
            } else {
                notes.push("Custom CLI adapter receives auto-generated skill + context and returns structured JSON editing plans.".into());
            }
            limitations.push("Custom CLI model discovery and persistent session continuation depend on the adapter script itself and are not assumed.".into());
            AgentEditingCompatibility {
                profile_id: prof.id.clone(),
                adapter_kind: kind.into(),
                selected_protocol: EditingProtocol::StructuredJsonPlan,
                available_protocols: if bin_ok {
                    vec![
                        EditingProtocol::StructuredJsonPlan,
                        EditingProtocol::CliBridge,
                    ]
                } else {
                    vec![]
                },
                chat_supported: bin_ok,
                model_discovery_supported: false,
                project_analysis_supported: bin_ok,
                direct_editing_supported: bin_ok,
                structured_plan_editing_supported: bin_ok,
                streaming_supported: bin_ok,
                session_continuation_supported: false,
                cancellation_supported: bin_ok,
                verified_by_live_test: false,
                notes,
                limitations,
            }
        }
        "custom_http" => {
            let url_ok = prof
                .endpoint_url
                .as_deref()
                .is_some_and(|u| crate::agents::adapters::custom_http::endpoint(u, "models").is_ok());
            if !url_ok {
                limitations.push("Configured HTTP endpoint URL is missing or invalid.".into());
            } else {
                notes.push("OpenAI-compatible HTTP endpoint using structured JSON editing transactions.".into());
            }
            limitations.push("Native function calling is not assumed unless explicitly verified against the target endpoint.".into());
            AgentEditingCompatibility {
                profile_id: prof.id.clone(),
                adapter_kind: kind.into(),
                selected_protocol: EditingProtocol::Http,
                available_protocols: if url_ok {
                    vec![EditingProtocol::Http, EditingProtocol::StructuredJsonPlan]
                } else {
                    vec![]
                },
                chat_supported: url_ok,
                model_discovery_supported: url_ok,
                project_analysis_supported: url_ok,
                direct_editing_supported: url_ok,
                structured_plan_editing_supported: url_ok,
                streaming_supported: url_ok && prof.input_mode == "sse",
                session_continuation_supported: url_ok,
                cancellation_supported: url_ok,
                verified_by_live_test: false,
                notes,
                limitations,
            }
        }
        "custom_rpc" => AgentEditingCompatibility {
            profile_id: prof.id.clone(),
            adapter_kind: kind.into(),
            selected_protocol: EditingProtocol::JsonRpc,
            available_protocols: vec![EditingProtocol::JsonRpc, EditingProtocol::StructuredJsonPlan],
            chat_supported: true,
            model_discovery_supported: false,
            project_analysis_supported: true,
            direct_editing_supported: false,
            structured_plan_editing_supported: true,
            streaming_supported: false,
            session_continuation_supported: false,
            cancellation_supported: true,
            verified_by_live_test: false,
            notes: vec!["JSON-RPC transport configured via imported adapter manifest.".into()],
            limitations: vec!["Direct live editing probe depends on the imported RPC manifest contract and is not assumed automatically.".into()],
        },
        "custom_pty" => AgentEditingCompatibility {
            profile_id: prof.id.clone(),
            adapter_kind: kind.into(),
            selected_protocol: EditingProtocol::InteractivePtyCli,
            available_protocols: vec![
                EditingProtocol::InteractivePtyCli,
                EditingProtocol::StructuredJsonPlan,
            ],
            chat_supported: true,
            model_discovery_supported: false,
            project_analysis_supported: false,
            direct_editing_supported: false,
            structured_plan_editing_supported: true,
            streaming_supported: true,
            session_continuation_supported: false,
            cancellation_supported: true,
            verified_by_live_test: false,
            notes: vec!["Interactive PTY agents can invoke the documented --nle-exec CLI bridge when permitted by their environment.".into()],
            limitations: vec!["Automated non-interactive onboarding probes cannot reliably drive raw interactive PTY sessions.".into()],
        },
        other => AgentEditingCompatibility {
            profile_id: prof.id.clone(),
            adapter_kind: other.into(),
            selected_protocol: EditingProtocol::StructuredJsonPlan,
            available_protocols: vec![EditingProtocol::StructuredJsonPlan],
            chat_supported: false,
            model_discovery_supported: false,
            project_analysis_supported: false,
            direct_editing_supported: false,
            structured_plan_editing_supported: false,
            streaming_supported: false,
            session_continuation_supported: false,
            cancellation_supported: false,
            verified_by_live_test: false,
            notes: vec![],
            limitations: vec![format!("Unknown adapter kind '{other}'. Cannot verify editing compatibility.")],
        },
    }
}

fn is_auth_or_env_block(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("not logged in")
        || lower.contains("unauthorized")
        || lower.contains("401")
        || lower.contains("403")
        || lower.contains("api key")
        || lower.contains("api_key")
        || lower.contains("authentication")
        || lower.contains("login required")
        || lower.contains("please run")
        || lower.contains("not found")
        || lower.contains("no such file")
        || lower.contains("missing")
        || lower.contains("credentials")
        || lower.contains("network")
        || lower.contains("dns")
        || lower.contains("connection refused")
        || lower.contains("quota")
}

fn excerpt(s: &str, max_chars: usize) -> String {
    let clean = s.trim().replace('\n', " ");
    if clean.chars().count() <= max_chars {
        clean
    } else {
        format!("{}...", clean.chars().take(max_chars).collect::<String>())
    }
}

/// Executes a single bounded prompt against a configured CLI or custom_http agent.
pub async fn invoke_agent_once(
    profile: &AgentProfile,
    secrets: &SecretStore,
    project_dir: &Path,
    prompt: &str,
    model_id: Option<String>,
    timeout_secs: u64,
) -> AppResult<String> {
    let req = AgentInvocationRequest {
        profile: profile.clone(),
        mode: TaskMode::Plan,
        project_dir: project_dir.to_path_buf(),
        prompt: prompt.to_string(),
        history: Vec::new(),
        model_id,
        reasoning_effort: None,
        attachments: Vec::new(),
        external_session_id: None,
        prompt_file_path: None,
    };

    if profile.adapter_kind == "custom_http" {
        let mut out = String::new();
        let mut err_seen: Option<String> = None;
        let mut on_line = |line: ParsedAgentLine| match line {
            ParsedAgentLine::TextDelta(d) | ParsedAgentLine::AssistantMessage(d) => out.push_str(&d),
            ParsedAgentLine::Error(e) => err_seen = Some(e),
            _ => {}
        };
        let fut = run_http_completion(&req, secrets, &mut on_line);
        match tokio::time::timeout(Duration::from_secs(timeout_secs), fut).await {
            Ok(Ok(())) => {
                if let Some(e) = err_seen {
                    return Err(AppError::Process(e));
                }
                return Ok(out);
            }
            Ok(Err(e)) => return Err(e),
            Err(_) => return Err(AppError::Process(format!("HTTP agent probe timed out after {timeout_secs}s"))),
        }
    }

    if matches!(profile.adapter_kind.as_str(), "custom_rpc" | "custom_pty") {
        return Err(AppError::Unavailable(format!(
            "Non-interactive probe is not available for adapter kind '{}'",
            profile.adapter_kind
        )));
    }

    let built = build_cli_command(&req)?;
    let mut cmd = Command::new(&built.executable);
    cmd.args(&built.args)
        .envs(&built.extra_env)
        .current_dir(&req.project_dir)
        .stdin(if built.stdin_payload.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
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

    let mut child = cmd
        .spawn()
        .map_err(|e| AppError::Process(format!("Failed to spawn '{}': {e}", built.executable.display())))?;
    let child_pid = child.id();

    if let Some(payload) = built.stdin_payload {
        if let Some(mut stdin) = child.stdin.take() {
            use tokio::io::AsyncWriteExt;
            let _ = stdin.write_all(payload.as_bytes()).await;
            let _ = stdin.shutdown().await;
        }
    }

    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");

    let collect_fut = async {
        let mut out_lines = BufReader::new(stdout).lines();
        let mut err_lines = BufReader::new(stderr).lines();
        let mut text_out = String::new();
        let mut raw_out = String::new();
        let mut err_buf = String::new();
        let mut out_done = false;
        let mut err_done = false;
        while !(out_done && err_done) {
            tokio::select! {
                line = out_lines.next_line(), if !out_done => {
                    match line {
                        Ok(Some(l)) => {
                            if raw_out.len() < 8192 {
                                raw_out.push_str(&l);
                                raw_out.push('\n');
                            }
                            for parsed in parse_agent_stdout_line(&profile.adapter_kind, &l) {
                                match parsed {
                                    ParsedAgentLine::TextDelta(d) | ParsedAgentLine::AssistantMessage(d) => {
                                        text_out.push_str(&d);
                                    }
                                    ParsedAgentLine::Error(e) => {
                                        if !err_buf.is_empty() { err_buf.push(' '); }
                                        err_buf.push_str(&e);
                                    }
                                    _ => {}
                                }
                            }
                        }
                        _ => out_done = true,
                    }
                }
                line = err_lines.next_line(), if !err_done => {
                    match line {
                        Ok(Some(l)) => {
                            if err_buf.len() < 4096 {
                                if !err_buf.is_empty() { err_buf.push('\n'); }
                                err_buf.push_str(&l);
                            }
                        }
                        _ => err_done = true,
                    }
                }
            }
        }
        let status = child.wait().await;
        (text_out, raw_out, err_buf, status)
    };

    match tokio::time::timeout(Duration::from_secs(timeout_secs), collect_fut).await {
        Ok((text_out, raw_out, err_buf, status)) => {
            let trimmed = text_out.trim();
            if !trimmed.is_empty() {
                return Ok(text_out);
            }
            let raw_trim = raw_out.trim();
            let exit_ok = status.map(|s| s.success()).unwrap_or(false);
            if exit_ok && !raw_trim.is_empty() {
                return Ok(raw_out);
            }
            let detail = if !err_buf.trim().is_empty() {
                err_buf.trim().to_string()
            } else if !raw_trim.is_empty() {
                raw_trim.to_string()
            } else {
                format!("Agent exited without output (ok={exit_ok})")
            };
            Err(AppError::Process(detail))
        }
        Err(_) => {
            if let Some(pid) = child_pid {
                kill_process_group(pid);
            }
            let _ = child.kill().await;
            Err(AppError::Process(format!("Agent probe timed out after {timeout_secs}s")))
        }
    }
}

struct DisposableProjectGuard<'a> {
    db: &'a NleDatabase,
    project_id: String,
}

impl Drop for DisposableProjectGuard<'_> {
    fn drop(&mut self) {
        let _ = self.db.delete_project(&self.project_id);
        if let Ok(dir) = self.db.paths.project_dir(&self.project_id) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// Executes Step 4 (Read Project Info) and Step 5 (Reversible Edit + Checkpoint Rollback)
/// in a completely isolated disposable test NLE project.
pub async fn run_agent_onboarding_test(
    db: &NleDatabase,
    secrets: &SecretStore,
    profile: Option<&AgentProfile>,
    discovered: Option<&DiscoveredAgent>,
    model_id: Option<String>,
) -> AppResult<AgentOnboardingTestReport> {
    let mut compat = detect_agent_editing_protocols(profile, discovered);
    let selected_protocol = compat.selected_protocol;
    let profile_id = compat.profile_id.clone();

    let mut tl = NleTimeline::default_for_resolution(1920, 1080, RationalFps::default(), "16:9");
    let clip = NleClip::new_basic(
        "clip-probe-1".into(),
        "Onboarding Probe Clip".into(),
        ClipKind::Video,
        None,
        0,
        5_000_000,
    );
    if let Some(track) = tl.tracks.iter_mut().find(|t| t.kind == crate::video_editor::types::TrackKind::Video) {
        track.clips.push(clip);
    } else {
        tl.tracks[0].clips.push(clip);
    }
    let test_name = format!("__nle_onboarding_test_{}", uuid::Uuid::new_v4());
    let proj = db.create_project(&test_name, tl)?;
    let _guard = DisposableProjectGuard {
        db,
        project_id: proj.id.clone(),
    };
    let proj_dir = db
        .paths
        .project_dir(&proj.id)
        .unwrap_or_else(|_| PathBuf::from("."));

    let probe_ctx = serde_json::json!({
        "project_id": proj.id,
        "base_revision": proj.revision,
        "aspect": proj.timeline.aspect_preset,
        "clips": [{ "id": "clip-probe-1", "name": "Onboarding Probe Clip", "start_us": 0, "duration_us": 5_000_000 }],
    });
    let read_prompt = format!(
        "ONBOARDING_READ_TEST\nConfirm you can read this isolated FrameBridge Video Editor project by replying with its exact project_id, base_revision, and clip id.\nContext:\n{}",
        serde_json::to_string_pretty(&probe_ctx).unwrap_or_default()
    );

    let minimal_skill = generate_editor_skill(
        db,
        SkillTier::Minimal,
        Some(crate::video_editor::types::NleAgentMode::Edit),
        Some("add marker or aspect ratio"),
        NlePermissionPolicy::AllowRoutine,
    );
    let edit_prompt = format!(
        "ONBOARDING_EDIT_TEST\nIsolated test project context:\n{}\n\n{}\n\nTask: Return ONLY a single fenced ```json transaction (schema_version \"{TX_SCHEMA_VERSION}\") using the exact project_id and base_revision above that adds a marker labeled \"onboarding-verified\" at time_us 1000000.",
        serde_json::to_string_pretty(&probe_ctx).unwrap_or_default(),
        minimal_skill.markdown,
    );

    let timeout_secs = 45;

    // Step 4: Project Read Test
    let t0 = Instant::now();
    let read_test = match profile {
        None => OnboardingStepOutcome {
            step: "read_project".into(),
            status: "PASS".into(),
            latency_ms: t0.elapsed().as_millis() as u64,
            detail: format!("Local planner read project '{}' rev {} with clip 'clip-probe-1'.", proj.id, proj.revision),
            response_excerpt: Some(format!("project_id={}, base_revision={}, clip=clip-probe-1", proj.id, proj.revision)),
        },
        Some(prof) => {
            if !compat.chat_supported && !matches!(prof.adapter_kind.as_str(), "custom_http" | "custom_cli") {
                OnboardingStepOutcome {
                    step: "read_project".into(),
                    status: "BLOCKED".into(),
                    latency_ms: t0.elapsed().as_millis() as u64,
                    detail: compat.limitations.first().cloned().unwrap_or_else(|| "Agent transport unavailable".into()),
                    response_excerpt: None,
                }
            } else {
                match invoke_agent_once(prof, secrets, &proj_dir, &read_prompt, model_id.clone(), timeout_secs).await {
                    Ok(resp) => {
                        let has_pid = resp.contains(&proj.id);
                        let has_clip = resp.contains("clip-probe-1");
                        let has_rev = resp.contains(&proj.revision.to_string());
                        if has_pid && (has_clip || has_rev) {
                            OnboardingStepOutcome {
                                step: "read_project".into(),
                                status: "PASS".into(),
                                latency_ms: t0.elapsed().as_millis() as u64,
                                detail: "Agent accurately read project_id, revision, and clip metadata.".into(),
                                response_excerpt: Some(excerpt(&resp, 240)),
                            }
                        } else {
                            OnboardingStepOutcome {
                                step: "read_project".into(),
                                status: "FAIL".into(),
                                latency_ms: t0.elapsed().as_millis() as u64,
                                detail: "Agent responded but did not confirm the isolated project_id and clip/revision.".into(),
                                response_excerpt: Some(excerpt(&resp, 240)),
                            }
                        }
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        let status = if is_auth_or_env_block(&msg) || matches!(e, AppError::Unavailable(_)) {
                            "BLOCKED"
                        } else {
                            "FAIL"
                        };
                        OnboardingStepOutcome {
                            step: "read_project".into(),
                            status: status.into(),
                            latency_ms: t0.elapsed().as_millis() as u64,
                            detail: msg,
                            response_excerpt: None,
                        }
                    }
                }
            }
        }
    };

    // Step 5: Reversible Edit Test + Checkpoint Rollback
    let t1 = Instant::now();
    let mut rollback_verified = false;
    let orig_marker_count = proj.timeline.markers.len();
    let orig_aspect = proj.timeline.aspect_preset.clone();
    let orig_duration = proj.timeline.duration_us;

    let edit_test = if read_test.status == "BLOCKED" {
        OnboardingStepOutcome {
            step: "reversible_edit".into(),
            status: "BLOCKED".into(),
            latency_ms: 0,
            detail: "Skipped because Step 4 (read_project) is blocked.".into(),
            response_excerpt: None,
        }
    } else {
        let raw_tx_result: Result<(String, Option<crate::video_editor::transactions::EditorTransaction>), OnboardingStepOutcome> = match profile {
            None => {
                let tx = synthesize_local_transaction(&proj, "Add marker onboarding-verified");
                Ok((serde_json::to_string(&tx).unwrap_or_default(), Some(tx)))
            }
            Some(prof) => {
                match invoke_agent_once(prof, secrets, &proj_dir, &edit_prompt, model_id.clone(), timeout_secs).await {
                    Ok(resp) => {
                        let parsed = extract_transaction_from_text(&resp);
                        Ok((resp, parsed))
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        let status = if is_auth_or_env_block(&msg) || matches!(e, AppError::Unavailable(_)) {
                            "BLOCKED"
                        } else {
                            "FAIL"
                        };
                        Err(OnboardingStepOutcome {
                            step: "reversible_edit".into(),
                            status: status.into(),
                            latency_ms: t1.elapsed().as_millis() as u64,
                            detail: msg,
                            response_excerpt: None,
                        })
                    }
                }
            }
        };

        match raw_tx_result {
            Err(outcome) => outcome,
            Ok((raw_resp, None)) => OnboardingStepOutcome {
                step: "reversible_edit".into(),
                status: "FAIL".into(),
                latency_ms: t1.elapsed().as_millis() as u64,
                detail: format!("Agent output did not contain a valid schema_version '{TX_SCHEMA_VERSION}' editing transaction."),
                response_excerpt: Some(excerpt(&raw_resp, 240)),
            },
            Ok((raw_resp, Some(tx))) => {
                match preview_transaction(db, &tx, NlePermissionPolicy::AllowRoutine) {
                    Ok(prev) if !prev.valid => OnboardingStepOutcome {
                        step: "reversible_edit".into(),
                        status: "FAIL".into(),
                        latency_ms: t1.elapsed().as_millis() as u64,
                        detail: format!(
                            "Transaction validation failed: {} | Hints: {}",
                            prev.errors.join("; "),
                            prev.correction_hints.join(" ")
                        ),
                        response_excerpt: Some(excerpt(&raw_resp, 240)),
                    },
                    Ok(_) => {
                        match commit_transaction(db, &tx, NlePermissionPolicy::AllowRoutine, false) {
                            Ok(committed) => {
                                let changed = committed.project.revision > proj.revision
                                    && (committed.project.timeline.markers.len() != orig_marker_count
                                        || committed.project.timeline.aspect_preset != orig_aspect
                                        || committed.project.timeline.duration_us != orig_duration
                                        || !committed.project.timeline.tracks.iter().all(|t| t.clips.len() == proj.timeline.tracks.iter().find(|ot| ot.id == t.id).map(|ot| ot.clips.len()).unwrap_or(0)));
                                if let Some(cp) = committed.checkpoint {
                                    if let Ok(restored) = db.restore_checkpoint(&proj.id, &cp.id) {
                                        rollback_verified = restored.timeline.markers.len() == orig_marker_count
                                            && restored.timeline.aspect_preset == orig_aspect
                                            && restored.timeline.duration_us == orig_duration;
                                    }
                                }
                                if changed && rollback_verified {
                                    OnboardingStepOutcome {
                                        step: "reversible_edit".into(),
                                        status: "PASS".into(),
                                        latency_ms: t1.elapsed().as_millis() as u64,
                                        detail: format!(
                                            "Committed {} op(s) (rev {}→{}) and verified clean checkpoint rollback.",
                                            committed.applied_count, proj.revision, committed.project.revision
                                        ),
                                        response_excerpt: Some(excerpt(&raw_resp, 240)),
                                    }
                                } else {
                                    OnboardingStepOutcome {
                                        step: "reversible_edit".into(),
                                        status: "FAIL".into(),
                                        latency_ms: t1.elapsed().as_millis() as u64,
                                        detail: format!(
                                            "Edit verification incomplete: timeline_changed={changed}, rollback_verified={rollback_verified}."
                                        ),
                                        response_excerpt: Some(excerpt(&raw_resp, 240)),
                                    }
                                }
                            }
                            Err(e) => OnboardingStepOutcome {
                                step: "reversible_edit".into(),
                                status: "FAIL".into(),
                                latency_ms: t1.elapsed().as_millis() as u64,
                                detail: format!("Failed to commit transaction: {e}"),
                                response_excerpt: Some(excerpt(&raw_resp, 240)),
                            },
                        }
                    }
                    Err(e) => OnboardingStepOutcome {
                        step: "reversible_edit".into(),
                        status: "FAIL".into(),
                        latency_ms: t1.elapsed().as_millis() as u64,
                        detail: format!("Preview error: {e}"),
                        response_excerpt: Some(excerpt(&raw_resp, 240)),
                    },
                }
            }
        }
    };

    compat.verified_by_live_test = true;
    compat.project_analysis_supported = read_test.status == "PASS";
    let edit_ok = edit_test.status == "PASS" && rollback_verified;
    compat.direct_editing_supported = edit_ok;
    compat.structured_plan_editing_supported = edit_ok;

    Ok(AgentOnboardingTestReport {
        profile_id,
        model_id,
        selected_protocol,
        read_test,
        edit_test,
        rollback_verified,
        compatibility: compat,
    })
}
