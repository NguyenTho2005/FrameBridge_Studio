//! Multimodal reviewer adapter for the NLE review system.
//!
//! Reuses the existing Universal Agent Manager profiles and adapters. Images are delivered
//! only through adapters whose command builders really forward attachment flags (OpenCode
//! `-f`, Codex `-i`, xKiro `--attach`, custom CLI `attachmentArgs`). Text-only models or
//! adapters without an attachment transport never receive visual claims: callers can opt
//! into an explicitly labelled text-only analysis or use technical review.
use super::observe;
use super::refine;
use super::{
    check_cancel, now_iso, project_or_not_found, Finding, Observation, QualityReport,
    ResourceUsage, ReviewBudget, Severity,
};
use crate::agents::adapters::custom_http::run_http_completion;
use crate::agents::adapters::{
    build_cli_command, parse_agent_stdout_line, AgentInvocationRequest, ParsedAgentLine, TaskMode,
};
use crate::agents::runner::kill_process_group;
use crate::db::models::AgentProfile;
use crate::error::{AppError, AppResult};
use crate::modality::{detect_model_capabilities, load_capability_overrides};
use crate::paths::SecretStore;
use crate::video_editor::storage::NleDatabase;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::watch;

fn capability_label(cap: &crate::modality::ModelModalityCapability) -> String {
    format!(
        "adapter={} delivery={} model_image_support={} effective_image_input={} source={} live_verified={}",
        cap.adapter_kind, cap.image_delivery, cap.model_image_support, cap.image_input, cap.source, cap.live_verified
    )
}

fn build_review_prompt(
    project: &crate::video_editor::types::NleProject,
    report: &QualityReport,
    _observations: &[Observation],
    images: &[(Observation, String)],
    visual: bool,
    cap: &crate::modality::ModelModalityCapability,
    user_prompt: Option<&str>,
    budget: &ReviewBudget,
) -> String {
    let obs_lines: Vec<String> = images
        .iter()
        .enumerate()
        .map(|(i, (obs, path))| {
            format!(
                "#{} timestamp={:.3}s ({}us) kind={} observation_id={} artifact={}",
                i + 1,
                obs.timestamp_us as f64 / 1_000_000.0,
                obs.timestamp_us,
                obs.media_kind,
                obs.id,
                path
            )
        })
        .collect();
    let technical: Vec<Value> = report
        .findings
        .iter()
        .filter(|f| f.status == "open")
        .take(30)
        .map(|f| {
            json!({
                "id": f.id,
                "key": f.key,
                "category": f.category,
                "severity": format!("{:?}", f.severity).to_uppercase(),
                "classification": f.classification,
                "timestampUs": f.timestamp_us,
                "clipId": f.clip_id,
                "trackId": f.track_id,
                "description": f.description,
                "evidence": f.evidence,
                "suggestedCorrection": f.suggested_correction,
            })
        })
        .collect();
    let measurements_summary = json!({
        "timeline": report.measurements.get("timeline"),
        "visual": report.measurements.get("visual").and_then(|v| v.get("framesSampled").map(|fs| json!({
            "framesSampled": fs,
            "meanLuma": v.get("meanLuma"),
            "meanContrast": v.get("meanContrast"),
            "meanSaturation": v.get("meanSaturation"),
            "highlightClipRatio": v.get("highlightClipRatio"),
            "shadowClipRatio": v.get("shadowClipRatio"),
            "blackFrameRatio": v.get("blackFrameRatio"),
        }))),
        "audio": report.measurements.get("audio"),
        "motion": report.measurements.get("motion"),
    });
    let transcript: Vec<String> = project
        .timeline
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .filter_map(|c| c.text.as_ref())
        .map(|t| t.content.chars().take(200).collect::<String>())
        .take(20)
        .collect();
    let mode_note = if visual {
        format!(
            "You are the visual reviewer for FrameBridge Studio Video Editor. The {} image file(s) listed below are ACTUAL rendered frames from timeline revision {}. They are attached to this message (or forwarded through the adapter's attachment transport). Inspect the images directly. Do not invent details that are not visible. Do not modify any files or the timeline; only return review JSON.",
            images.len(),
            project.revision
        )
    } else {
        format!(
            "You are a text-only technical reviewer. NO images are attached or visible to you. You may reason only from the numerical measurements, timeline diagnostics and transcript below. Never claim that you visually inspected frames or video. Capability: {}.",
            capability_label(cap)
        )
    };
    let images_section = if images.is_empty() {
        "No visual observations were attached.".to_string()
    } else {
        obs_lines.join("\n")
    };
    let user = user_prompt.unwrap_or(
        "Review the rendered timeline for objective visual/technical defects and editorial issues. Report only findings supported by the observations or measurements.",
    );
    format!(
        "{mode_note}\n\n\
        Project: {} ({})\nTimeline revision: {}\nDuration: {:.3}s · Canvas: {}x{}\nReview budget: max_sampled_frames={}, max_preview_edge={}\n\n\
        ## Rendered observations\n{images_section}\n\n\
        ## Local technical findings (already measured)\n{}\n\n\
        ## Measurements summary\n{}\n\n\
        ## Timeline text/transcript\n{}\n\n\
        ## User request\n{user}\n\n\
        Return ONE fenced ```json block with this exact shape (no extra prose outside is required):\n\
        {{\n  \"visual_description\": \"<what you actually observed in the images, or 'no images received' for text-only>\",\n  \"findings\": [\n    {{\n      \"category\": \"composition|typography|color|graphics|masking|motion|timeline|audio|subtitles|content|editorial\",\n      \"severity\": \"CRITICAL|MAJOR|MINOR|SUGGESTION\",\n      \"classification\": \"objective|subjective\",\n      \"timestampUs\": 0,\n      \"clipId\": null,\n      \"description\": \"specific issue tied to what was observed\",\n      \"evidence\": [\"concrete visual/measurement evidence\"],\n      \"suggestedCorrection\": \"minimal correction\",\n      \"proposedOperations\": [],\n      \"expectedImpact\": \"expected improvement\"\n    }}\n  ]\n}}\n\
        Rules: use classification 'objective' only with concrete evidence; subjective style preferences must be 'SUGGESTION' with classification 'subjective'; proposedOperations must be existing editor transaction operations (update_text, set_transform, update_subtitle, update_mask, update_effect, set_color_grading, update_keyframe, set_speed_curve, set_volume, normalize_audio, set_fade, set_pan) and will be validated separately; never propose destructive or non-editing operations. Do not produce an aesthetic score. Keep at most 12 findings. If the images do not support a finding, omit it.",
        project.name,
        project.id,
        project.revision,
        project.timeline.duration_us as f64 / 1_000_000.0,
        project.timeline.width,
        project.timeline.height,
        budget.max_sampled_frames,
        budget.max_preview_max_edge,
        serde_json::to_string_pretty(&technical).unwrap_or_default(),
        serde_json::to_string_pretty(&measurements_summary).unwrap_or_default(),
        serde_json::to_string(&transcript).unwrap_or_default(),
    )
}

pub fn extract_review_json(text: &str) -> Result<Value, String> {
    let mut candidates: Vec<String> = Vec::new();
    let mut search = text;
    while let Some(start) = search.find("```json") {
        let rest = &search[start + 7..];
        if let Some(end) = rest.find("```") {
            candidates.push(rest[..end].trim().to_string());
            search = &rest[end + 3..];
        } else {
            break;
        }
    }
    if let Some(start) = text.find("{") {
        if let Some(end) = text.rfind('}') {
            if end > start {
                candidates.push(text[start..=end].trim().to_string());
            }
        }
    }
    for candidate in candidates {
        if let Ok(val) = serde_json::from_str::<Value>(&candidate) {
            if val.get("findings").is_some_and(|f| f.is_array()) {
                return Ok(val);
            }
        }
    }
    Err("No fenced JSON object containing a 'findings' array was found in the reviewer response".into())
}

fn parse_reviewer_findings(value: &Value, visual: bool) -> Vec<Finding> {
    let mut out = Vec::new();
    let Some(arr) = value.get("findings").and_then(|v| v.as_array()) else {
        return out;
    };
    for raw in arr.iter().take(12) {
        let Some(description) = raw.get("description").and_then(|v| v.as_str()) else { continue };
        if description.trim().is_empty() {
            continue;
        }
        let category = raw
            .get("category")
            .and_then(|v| v.as_str())
            .filter(|c| {
                matches!(
                    *c,
                    "composition" | "typography" | "color" | "graphics" | "masking" | "motion"
                        | "timeline" | "audio" | "subtitles" | "content" | "editorial"
                )
            })
            .unwrap_or("editorial");
        let severity = match raw.get("severity").and_then(|v| v.as_str()).unwrap_or("MINOR").to_ascii_uppercase().as_str() {
            "CRITICAL" => Severity::Critical,
            "MAJOR" => Severity::Major,
            "SUGGESTION" => Severity::Suggestion,
            _ => Severity::Minor,
        };
        let evidence: Vec<String> = raw
            .get("evidence")
            .map(|e| match e {
                Value::Array(a) => a.iter().map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())).collect(),
                Value::String(s) => vec![s.clone()],
                other => vec![other.to_string()],
            })
            .unwrap_or_default();
        let classification = match raw.get("classification").and_then(|v| v.as_str()) {
            Some("objective") if !evidence.is_empty() && visual => "objective",
            Some("subjective") => "subjective",
            Some("objective") => "heuristic",
            _ => "subjective",
        };
        let proposed_operations: Vec<Value> = raw
            .get("proposedOperations")
            .or_else(|| raw.get("proposed_operations"))
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        out.push(Finding {
            id: super::new_id("find"),
            key: raw.get("key").and_then(|v| v.as_str()).map(str::to_string),
            category: category.to_string(),
            severity,
            confidence: None,
            classification: classification.into(),
            timestamp_us: raw.get("timestampUs").or_else(|| raw.get("timestamp_us")).and_then(|v| v.as_i64()),
            range_start_us: raw.get("rangeStartUs").and_then(|v| v.as_i64()),
            range_end_us: raw.get("rangeEndUs").and_then(|v| v.as_i64()),
            track_id: raw.get("trackId").and_then(|v| v.as_str()).map(str::to_string),
            clip_id: raw.get("clipId").and_then(|v| v.as_str()).map(str::to_string),
            keyframe_id: None,
            effect_id: None,
            observation_ids: raw
                .get("observationIds")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                .unwrap_or_default(),
            description: description.chars().take(1200).collect(),
            evidence: evidence.into_iter().map(|e| e.chars().take(500).collect()).collect(),
            suggested_correction: raw.get("suggestedCorrection").and_then(|v| v.as_str()).map(str::to_string),
            proposed_operations,
            expected_impact: raw.get("expectedImpact").and_then(|v| v.as_str()).map(str::to_string),
            required_capabilities: if visual { vec!["vision_model".into()] } else { vec!["text_review".into()] },
            status: "open".into(),
            source: if visual { "reviewer_visual".into() } else { "reviewer_text".into() },
        });
    }
    out
}

/// Reusable one-shot agent invocation with real attachment forwarding. Used by the
/// Video Studio (HyperFrames/RAEA) review/refinement adapters as well as tests.
#[allow(clippy::too_many_arguments)]
pub async fn invoke_agent_once(
    mode: TaskMode,
    profile: AgentProfile,
    secrets: &SecretStore,
    project_dir: PathBuf,
    prompt: String,
    model_id: Option<String>,
    attachments: Vec<String>,
    cancel: Arc<AtomicBool>,
) -> AppResult<String> {
    let req = AgentInvocationRequest {
        profile: profile.clone(),
        mode,
        project_dir,
        prompt,
        history: vec![],
        model_id,
        reasoning_effort: None,
        attachments,
        external_session_id: None,
        prompt_file_path: None,
    };
    match profile.adapter_kind.as_str() {
        "custom_http" => {
            let mut text = String::new();
            let mut err: Option<String> = None;
            let res = tokio::time::timeout(
                Duration::from_secs(profile.timeout_secs.clamp(15, 900)),
                run_http_completion(&req, secrets, &mut |parsed| match parsed {
                    ParsedAgentLine::TextDelta(t) | ParsedAgentLine::AssistantMessage(t) => text.push_str(&t),
                    ParsedAgentLine::Error(e) => err = Some(e),
                    _ => {}
                }),
            )
            .await;
            match res {
                Ok(Ok(())) => {
                    if let Some(e) = err {
                        Err(AppError::Process(format!("HTTP agent error: {e}")))
                    } else {
                        Ok(text)
                    }
                }
                Ok(Err(e)) => Err(e),
                Err(_) => Err(AppError::Process("HTTP agent timed out".into())),
            }
        }
        "custom_rpc" => run_rpc_review(req, cancel).await,
        "custom_pty" => Err(AppError::Unavailable(
            "Custom PTY agents run interactively in the terminal; use a CLI, RPC or HTTP adapter for structured review.".into(),
        )),
        _ => run_cli_review(req, cancel).await,
    }
}

async fn run_cli_review(
    req: AgentInvocationRequest,
    cancel: Arc<AtomicBool>,
) -> AppResult<String> {
    let built = build_cli_command(&req)?;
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
    let mut child = cmd.spawn().map_err(|e| AppError::Process(format!("Failed to launch reviewer agent: {e}")))?;
    let child_pid = child.id();
    if let Some(payload) = built.stdin_payload {
        if let Some(mut stdin) = child.stdin.take() {
            use tokio::io::AsyncWriteExt;
            let _ = stdin.write_all(payload.as_bytes()).await;
            let _ = stdin.shutdown().await;
        }
    }
    let stdout = child.stdout.take().ok_or_else(|| AppError::Process("Reviewer stdout unavailable".into()))?;
    let stderr = child.stderr.take();
    let stderr_task = tokio::spawn(async move {
        let mut lines = Vec::new();
        if let Some(err) = stderr {
            let mut r = BufReader::new(err).lines();
            while let Ok(Some(line)) = r.next_line().await {
                lines.push(line);
                if lines.len() > 40 {
                    lines.remove(0);
                }
            }
        }
        lines.join("\n")
    });
    let mut reader = BufReader::new(stdout).lines();
    let mut text_out = String::new();
    let mut err_msg: Option<String> = None;
    let mut cancelled = false;
    let timeout = Duration::from_secs(req.profile.timeout_secs.clamp(15, 600));
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(120)) => {
                if cancel.load(Ordering::SeqCst) {
                    cancelled = true;
                    if let Some(pid) = child_pid { kill_process_group(pid); }
                    let _ = child.kill().await;
                    break;
                }
                if tokio::time::Instant::now() >= deadline {
                    if let Some(pid) = child_pid { kill_process_group(pid); }
                    let _ = child.kill().await;
                    err_msg = Some(format!("Reviewer agent timed out after {}s", timeout.as_secs()));
                    break;
                }
            }
            line = reader.next_line() => {
                match line {
                    Ok(Some(line)) => {
                        for parsed in parse_agent_stdout_line(&req.profile.adapter_kind, &line) {
                            match parsed {
                                ParsedAgentLine::TextDelta(t) => text_out.push_str(&t),
                                ParsedAgentLine::AssistantMessage(t) => {
                                    if text_out.is_empty() || !text_out.contains(&t) {
                                        if !text_out.is_empty() && !text_out.ends_with('\n') {
                                            text_out.push('\n');
                                        }
                                        text_out.push_str(&t);
                                    }
                                }
                                ParsedAgentLine::Error(e) => err_msg = Some(e),
                                ParsedAgentLine::PermissionDenied(e) => err_msg = Some(format!("Permission denied: {e}")),
                                _ => {}
                            }
                        }
                    }
                    Ok(None) | Err(_) => break,
                }
            }
        }
    }
    let _ = child.wait().await;
    let stderr_tail = stderr_task.await.unwrap_or_default();
    if cancelled {
        return Err(AppError::Process("Review cancelled by user".into()));
    }
    if let Some(e) = err_msg {
        return Err(AppError::Process(format!("Reviewer agent error: {e}")));
    }
    if text_out.trim().is_empty() {
        return Err(AppError::Process(format!(
            "Reviewer agent returned no text output. stderr: {}",
            stderr_tail.chars().rev().take(500).collect::<String>().chars().rev().collect::<String>()
        )));
    }
    Ok(text_out)
}

async fn run_rpc_review(
    req: AgentInvocationRequest,
    cancel: Arc<AtomicBool>,
) -> AppResult<String> {
    let (tx, mut rx) = watch::channel(false);
    tokio::spawn(async move {
        loop {
            if cancel.load(Ordering::SeqCst) {
                let _ = tx.send(true);
                break;
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    });
    let mut text = String::new();
    let mut capture = |event: ParsedAgentLine| match event {
        ParsedAgentLine::TextDelta(t) => text.push_str(&t),
        ParsedAgentLine::AssistantMessage(t) => {
            if text.is_empty() {
                text.push_str(&t);
            } else if !text.contains(&t) {
                text.push('\n');
                text.push_str(&t);
            }
        }
        _ => {}
    };
    // Declarative review invocation is read-only by construction (review mode, no edits).
    let future = crate::agents::adapters::declarative::run(&req, &mut rx, &mut capture);
    match tokio::time::timeout(Duration::from_secs(req.profile.timeout_secs.clamp(15, 600)), future).await {
        Ok(Ok(())) => Ok(text),
        Ok(Err(e)) => Err(e),
        Err(_) => Err(AppError::Process("RPC reviewer timed out".into())),
    }
}

/// Runs an authorized reviewer agent against real rendered observations.
#[allow(clippy::too_many_arguments)]
pub async fn run_agent_review(
    db: Arc<NleDatabase>,
    secrets: Arc<SecretStore>,
    profile: AgentProfile,
    model_id: Option<String>,
    project_id: String,
    app_data_dir: PathBuf,
    budget: ReviewBudget,
    mode: String,
    user_prompt: Option<String>,
    focus_timestamp_us: Option<i64>,
    allow_text_only: bool,
    cancel: Arc<AtomicBool>,
) -> AppResult<QualityReport> {
    run_agent_review_with_attachments(
        db, secrets, profile, model_id, project_id, app_data_dir, budget, mode, user_prompt, focus_timestamp_us, allow_text_only, cancel, None,
    ).await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_agent_review_with_attachments(
    db: Arc<NleDatabase>,
    secrets: Arc<SecretStore>,
    profile: AgentProfile,
    model_id: Option<String>,
    project_id: String,
    app_data_dir: PathBuf,
    budget: ReviewBudget,
    mode: String,
    user_prompt: Option<String>,
    focus_timestamp_us: Option<i64>,
    allow_text_only: bool,
    cancel: Arc<AtomicBool>,
    selected: Option<crate::attachments::AttachmentDelivery>,
) -> AppResult<QualityReport> {
    let started = std::time::Instant::now();
    let project = project_or_not_found(&db, &project_id)?;
    let assets = db.list_assets(&project_id)?;
    let overrides = load_capability_overrides(&app_data_dir);
    let model_str = model_id.clone().unwrap_or_default();
    let cap = detect_model_capabilities(&profile, &model_str, overrides.as_ref());
    let adapter_delivery = crate::modality::adapter_image_delivery(&profile);
    let visual = cap.image_input && cap.image_delivery == "image_attachments" && adapter_delivery.1;
    if !visual && !allow_text_only {
        return Err(AppError::Unavailable(format!(
            "VISUAL_REVIEW_UNAVAILABLE: adapter '{}' / model '{}' cannot deliver image attachments for visual review ({}{}). Use technical review, configure model-capabilities.json + an adapter with verified image transport, or explicitly enable text-only analysis.",
            profile.adapter_kind,
            if model_str.is_empty() { "<default>" } else { &model_str },
            cap.delivery_note,
            if cap.model_image_support == "unknown" { "; model vision support is unknown" } else { "" }
        )));
    }
    check_cancel(Some(cancel.as_ref()))?;
    // Get or create a current technical baseline report
    let baseline = match refine::latest_report(&db, &project)? {
        Some(r) if r.timeline_revision == project.revision => r,
        _ => super::inspect::run_technical_review(&db, &project_id, &budget, Some(cancel.as_ref()), Some(&mode))?,
    };
    let project = project_or_not_found(&db, &project_id)?;
    let mut observations: Vec<Observation> = Vec::new();
    let mut images: Vec<(Observation, String)> = Vec::new();
    if project.timeline.duration_us > 0
        && project.timeline.tracks.iter().any(|t| t.clips.iter().any(|c| c.enabled))
    {
        let sample_count = budget.max_sampled_frames.min(9).max(3);
        let times = observe::scene_sample_times(&project, sample_count);
        let sheet = observe::capture_contact_sheet(&db, &project, &assets, Some(times.clone()), &budget, Some(cancel.as_ref()))?;
        observations.push(sheet.sheet.clone());
        for f in &sheet.frames {
            if !observations.iter().any(|o| o.id == f.id) {
                observations.push(f.clone());
            }
        }
        images.push((sheet.sheet.clone(), sheet.sheet.artifact_path.clone()));
        for f in sheet.frames.iter().take(5) {
            images.push((f.clone(), f.artifact_path.clone()));
        }
        if let Some(t) = focus_timestamp_us {
            let obs = observe::capture_frame(&db, &project, &assets, t, &budget, Some(cancel.as_ref()))?;
            if !images.iter().any(|(o, _)| o.artifact_path == obs.artifact_path) {
                images.push((obs.clone(), obs.artifact_path.clone()));
                if !observations.iter().any(|o| o.id == obs.id) {
                    observations.push(obs);
                }
            }
        }
    } else {
        return Err(AppError::Validation(
            "Timeline is empty; there are no rendered frames to review".into(),
        ));
    }
    if !visual {
        images.clear();
    }
    let attachments: Vec<String> = images.iter().map(|(_, p)| p.clone()).collect();
    let prompt = build_review_prompt(&project, &baseline, &observations, &images, visual, &cap, user_prompt.as_deref(), &budget);
    let mut prompt = prompt;
    let mut input_attachments = attachments.clone();
    if let Some(selected) = selected {
        prompt.push_str(&selected.context);
        input_attachments.extend(selected.native_paths);
    }
    let project_dir = db.paths.project_dir(&project.id)?;
    let req = AgentInvocationRequest {
        profile: profile.clone(),
        mode: TaskMode::Review,
        project_dir: project_dir.clone(),
        prompt: prompt.clone(),
        history: vec![],
        model_id: model_id.clone(),
        reasoning_effort: None,
        attachments: input_attachments,
        external_session_id: None,
        prompt_file_path: None,
    };
    check_cancel(Some(cancel.as_ref()))?;
    let raw_response = match profile.adapter_kind.as_str() {
        "custom_http" => {
            let mut text = String::new();
            let mut err: Option<String> = None;
            let res = tokio::time::timeout(
                Duration::from_secs(profile.timeout_secs.clamp(15, 600)),
                run_http_completion(&req, &secrets, &mut |parsed| match parsed {
                    ParsedAgentLine::TextDelta(t) | ParsedAgentLine::AssistantMessage(t) => text.push_str(&t),
                    ParsedAgentLine::Error(e) => err = Some(e),
                    _ => {}
                }),
            )
            .await;
            match res {
                Ok(Ok(())) => {
                    if let Some(e) = err {
                        Err(AppError::Process(format!("HTTP reviewer error: {e}")))
                    } else {
                        Ok(text)
                    }
                }
                Ok(Err(e)) => Err(e),
                Err(_) => Err(AppError::Process("HTTP reviewer timed out".into())),
            }
        }
        "custom_rpc" => run_rpc_review(req, Arc::clone(&cancel)).await,
        "custom_pty" => Err(AppError::Unavailable(
            "Custom PTY agents run interactively in the terminal; use technical review, CLI, RPC or HTTP adapters for structured review.".into(),
        )),
        _ => run_cli_review(req, Arc::clone(&cancel)).await,
    };
    check_cancel(Some(cancel.as_ref()))?;
    let elapsed_ms = started.elapsed().as_millis() as u64;
    let mut report = baseline.clone();
    report.report_id = super::new_id("report");
    report.created_at = now_iso();
    report.mode = mode;
    report.reviewer_profile_id = Some(profile.id.clone());
    report.reviewer_model_id = model_id.clone();
    for obs in observations {
        if !report.observations.iter().any(|o| o.id == obs.id) {
            report.observations.push(obs);
        }
    }
    report.resource_usage = ResourceUsage {
        agent_requests: report.resource_usage.agent_requests.saturating_add(1),
        elapsed_ms: report.resource_usage.elapsed_ms.saturating_add(elapsed_ms),
        ..report.resource_usage.clone()
    };
    let delivery_evidence = json!({
        "adapterKind": profile.adapter_kind,
        "profileId": profile.id,
        "modelId": model_id,
        "capabilities": cap,
        "visualReviewRequested": visual,
        "attachmentsSent": attachments,
        "attachmentsCount": if visual { attachments.len() } else { 0 },
        "focusTimestampUs": focus_timestamp_us,
        "promptBytes": prompt.len(),
        "liveModelVerified": false,
    });
    match raw_response {
        Ok(text) => match extract_review_json(&text) {
            Ok(parsed) => {
                let visual_desc = parsed.get("visual_description").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let new_findings = parse_reviewer_findings(&parsed, visual);
                let added = new_findings.len();
                for f in new_findings {
                    report.findings.push(f);
                }
                report.visual_review_status = if visual { "multimodal_completed".into() } else { "technical_text_only".into() };
                report.status = "complete".into();
                if let Some(m) = report.measurements.as_object_mut() {
                    m.insert("visualReview".into(), delivery_evidence);
                    m.insert(
                        "reviewerOutput".into(),
                        json!({
                            "visualDescription": visual_desc.chars().take(4000).collect::<String>(),
                            "findingsReturned": added,
                            "rawResponsePreview": text.chars().take(8000).collect::<String>(),
                        }),
                    );
                }
                report.limitations.push(format!(
                    "Reviewer: profile '{}' adapter '{}' model '{}'. Capability detection is {} (not live-verified). {} image attachment(s) delivered via {}.",
                    profile.name, profile.adapter_kind,
                    model_id.as_deref().unwrap_or("<default>"),
                    if cap.source == "configured" { "configured override" } else { "heuristic" },
                    if visual { attachments.len() } else { 0 },
                    cap.image_delivery
                ));
                if !visual {
                    report.limitations.push("Text-only analysis: the model did not receive images and its findings are heuristic/subjective, not visual evidence.".into());
                }
            }
            Err(parse_err) => {
                report.visual_review_status = "multimodal_failed".into();
                report.status = "partial".into();
                report.limitations.push(format!(
                    "Reviewer response could not be parsed as structured findings JSON: {parse_err}. Raw preview: {}",
                    text.chars().take(600).collect::<String>()
                ));
                if let Some(m) = report.measurements.as_object_mut() {
                    m.insert("visualReview".into(), delivery_evidence);
                    m.insert("reviewerOutput".into(), json!({ "parseError": parse_err, "rawResponsePreview": text.chars().take(4000).collect::<String>() }));
                }
            }
        },
        Err(e) => {
            report.visual_review_status = "multimodal_failed".into();
            report.status = "partial".into();
            report.limitations.push(format!("Reviewer invocation failed: {e}"));
            if let Some(m) = report.measurements.as_object_mut() {
                m.insert("visualReview".into(), delivery_evidence);
            }
        }
    }
    refine::save_report(&db, &project, &report)?;
    Ok(report)
}
