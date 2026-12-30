//! Versioned `studio.*` tool registry for HyperFrames/RAEA visual review.
use super::analysis::{
    analyze_audio, analyze_motion, compare_artifact_renders, detect_black_frames_report,
    get_report, inspect_render, inspect_safe_areas, inspect_scene_timing, latest_report,
    list_reports,
};
use super::observe::{
    capture_contact_sheet, capture_frame, capture_frame_sequence, capture_segment,
    metadata_observation,
};
use super::refine::{
    accept_studio_revision, create_studio_refinement_plan, get_refinement, list_refinements,
    load_plan, revert_studio_refinement, revision_source_diff, run_studio_agent_review,
    run_studio_refinement, run_studio_refinement_controller,
};
use super::sources::{
    create_source_checkpoint, describe_working_source, get_artifact, get_source_revision,
    register_render_start, restore_source_revision, source_diff, update_render_artifact_status,
};
use super::{
    begin_studio_review, cancel_studio_review, engine_registry, new_id, now_iso, studio_project,
    StudioCapabilities, StudioRefinementRecord, StudioRenderArtifact,
    StudioReviewBudget,
};
use super::refine::StudioRefinementOutcome;
use crate::agents::runner::kill_process_group;
use crate::db::models::{AgentProfile, RenderJobRecord};
use crate::db::Database;
use crate::engines::RenderManager;
use crate::error::{AppError, AppResult};
use crate::modality::{detect_model_capabilities, load_capability_overrides};
use crate::paths::{resolve_executable, AppPaths, SecretStore};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct StudioToolContext {
    pub db: Arc<Database>,
    pub paths: Arc<AppPaths>,
    pub secrets: Arc<SecretStore>,
    pub renders: Arc<RenderManager>,
}

pub fn studio_tool_definitions() -> Vec<Value> {
    let obj = |props: Value, required: Vec<&str>| {
        json!({ "type": "object", "required": required, "properties": props })
    };
    let pid = json!({ "project_id": { "type": "string" } });
    let pid_plus = |extra: Value| {
        let mut m = serde_json::Map::new();
        if let (Some(map), Some(extra_map)) = (pid.as_object(), extra.as_object()) {
            for (k, v) in map { m.insert(k.clone(), v.clone()); }
            for (k, v) in extra_map { m.insert(k.clone(), v.clone()); }
        }
        Value::Object(m)
    };
    vec![
        json!({ "name": "studio.get_capabilities", "version": "1.0", "category": "review", "permission": "read", "description": "Report Studio review capabilities, engine status, supported observation types and tool schema version", "inputSchema": obj(json!({ "project_id": { "type": "string" } }), vec![]) }),
        json!({ "name": "studio.get_project", "version": "1.0", "category": "review", "permission": "read", "description": "Get project metadata, source digest and working-tree source status", "inputSchema": obj(pid_plus(json!({})), vec!["project_id"]) }),
        json!({ "name": "studio.get_engine_capabilities", "version": "1.0", "category": "review", "permission": "read", "description": "Inspect installed HyperFrames/RAEA engine status and validation availability", "inputSchema": obj(pid_plus(json!({})), vec!["project_id"]) }),
        json!({ "name": "studio.get_source_revision", "version": "1.0", "category": "review", "permission": "read", "description": "Get a recorded source revision or list recent revisions", "inputSchema": obj(pid_plus(json!({ "revision_id": { "type": "string" } })), vec!["project_id"]) }),
        json!({ "name": "studio.create_source_checkpoint", "version": "1.0", "category": "review", "permission": "write", "description": "Create a lightweight source-only snapshot/revision checkpoint", "inputSchema": obj(pid_plus(json!({ "label": { "type": "string" }, "force_new": { "type": "boolean" } })), vec!["project_id"]) }),
        json!({ "name": "studio.get_render_artifact", "version": "1.0", "category": "review", "permission": "read", "description": "List registered render artifacts with their exact source revisions", "inputSchema": obj(pid_plus(json!({ "artifact_id": { "type": "string" } })), vec!["project_id"]) }),
        json!({ "name": "studio.capture_frame", "version": "1.0", "category": "observation", "permission": "read", "description": "Extract an actual JPEG frame at a timestamp from a registered rendered artifact", "inputSchema": obj(pid_plus(json!({ "artifact_id": { "type": "string" }, "time_us": { "type": "integer" }, "budget": { "type": "object" } })), vec!["project_id", "time_us"]) }),
        json!({ "name": "studio.capture_frame_sequence", "version": "1.0", "category": "observation", "permission": "read", "description": "Extract multiple real frames (scene-aware default sampling)", "inputSchema": obj(pid_plus(json!({ "artifact_id": { "type": "string" }, "times_us": { "type": "array", "items": { "type": "integer" } }, "budget": { "type": "object" } })), vec!["project_id"]) }),
        json!({ "name": "studio.capture_segment", "version": "1.0", "category": "observation", "permission": "read", "description": "Extract a short low-resolution preview segment from a rendered artifact", "inputSchema": obj(pid_plus(json!({ "artifact_id": { "type": "string" }, "start_us": { "type": "integer" }, "end_us": { "type": "integer" }, "budget": { "type": "object" } })), vec!["project_id", "start_us", "end_us"]) }),
        json!({ "name": "studio.generate_contact_sheet", "version": "1.0", "category": "observation", "permission": "read", "description": "Generate a scene-aware contact sheet image from real rendered frames", "inputSchema": obj(pid_plus(json!({ "artifact_id": { "type": "string" }, "times_us": { "type": "array", "items": { "type": "integer" } }, "budget": { "type": "object" } })), vec!["project_id"]) }),
        json!({ "name": "studio.inspect_render", "version": "1.0", "category": "analysis", "permission": "read", "description": "Run complete technical studio inspection (metadata, scene timing, rendered frames, audio, motion, OCR safe areas, engine validation) and persist a versioned report", "inputSchema": obj(pid_plus(json!({ "artifact_id": { "type": "string" }, "mode": { "type": "string" }, "budget": { "type": "object" } })), vec!["project_id"]) }),
        json!({ "name": "studio.inspect_scene_timing", "version": "1.0", "category": "analysis", "permission": "read", "description": "Inspect scene boundaries and durations from the actual rendered video", "inputSchema": obj(pid_plus(json!({ "artifact_id": { "type": "string" } })), vec!["project_id"]) }),
        json!({ "name": "studio.analyze_audio", "version": "1.0", "category": "analysis", "permission": "read", "description": "Measure peak, RMS, loudness, clipping, silence and stereo balance from rendered audio", "inputSchema": obj(pid_plus(json!({ "artifact_id": { "type": "string" } })), vec!["project_id"]) }),
        json!({ "name": "studio.detect_black_frames", "version": "1.0", "category": "analysis", "permission": "read", "description": "Detect unintended black frames in the rendered artifact", "inputSchema": obj(pid_plus(json!({ "artifact_id": { "type": "string" }, "budget": { "type": "object" } })), vec!["project_id"]) }),
        json!({ "name": "studio.inspect_safe_areas", "version": "1.0", "category": "analysis", "permission": "read", "description": "Check rendered text safe areas using OCR bounding boxes when tesseract is available", "inputSchema": obj(pid_plus(json!({ "artifact_id": { "type": "string" }, "budget": { "type": "object" } })), vec!["project_id"]) }),
        json!({ "name": "studio.analyze_motion", "version": "1.0", "category": "analysis", "permission": "read", "description": "Analyze consecutive rendered frames for abrupt changes, freezes and pacing", "inputSchema": obj(pid_plus(json!({ "artifact_id": { "type": "string" }, "budget": { "type": "object" } })), vec!["project_id"]) }),
        json!({ "name": "studio.compare_renders", "version": "1.0", "category": "comparison", "permission": "read", "description": "Compare frames from two rendered artifacts at the same timestamp", "inputSchema": obj(pid_plus(json!({ "from_artifact_id": { "type": "string" }, "to_artifact_id": { "type": "string" }, "time_us": { "type": "integer" }, "budget": { "type": "object" } })), vec!["project_id", "from_artifact_id", "to_artifact_id"]) }),
        json!({ "name": "studio.get_review_findings", "version": "1.0", "category": "report", "permission": "read", "description": "Get stored studio review findings for a report or the latest report", "inputSchema": obj(pid_plus(json!({ "report_id": { "type": "string" } })), vec!["project_id"]) }),
        json!({ "name": "studio.list_reports", "version": "1.0", "category": "report", "permission": "read", "description": "List stored studio review reports", "inputSchema": obj(pid_plus(json!({})), vec!["project_id"]) }),
        json!({ "name": "studio.run_agent_review", "version": "1.0", "category": "review", "permission": "read", "description": "Run a configured multimodal reviewer on actual rendered frames (honest capability detection)", "inputSchema": obj(pid_plus(json!({ "agent_profile_id": { "type": "string" }, "model_id": { "type": "string" }, "artifact_id": { "type": "string" }, "mode": { "type": "string" }, "prompt": { "type": "string" }, "allow_text_only": { "type": "boolean" }, "budget": { "type": "object" } })), vec!["project_id", "agent_profile_id"]) }),
        json!({ "name": "studio.create_refinement_plan", "version": "1.0", "category": "workflow", "permission": "write", "description": "Create a targeted source-refinement plan from objective findings", "inputSchema": obj(pid_plus(json!({ "report_id": { "type": "string" }, "finding_ids": { "type": "array", "items": { "type": "string" } }, "instructions": { "type": "string" } })), vec!["project_id"]) }),
        json!({ "name": "studio.validate_composition", "version": "1.0", "category": "workflow", "permission": "read", "description": "Run the installed engine validation/lint on the current project source", "inputSchema": obj(pid_plus(json!({})), vec!["project_id"]) }),
        json!({ "name": "studio.request_draft_render", "version": "1.0", "category": "workflow", "permission": "write", "description": "Render a real draft artifact through the existing engine pipeline and register it", "inputSchema": obj(pid_plus(json!({ "quality": { "type": "string", "enum": ["draft", "final"] } })), vec!["project_id"]) }),
        json!({ "name": "studio.get_render_status", "version": "1.0", "category": "workflow", "permission": "read", "description": "Read registered render artifact status", "inputSchema": obj(pid_plus(json!({ "artifact_id": { "type": "string" } })), vec!["project_id"]) }),
        json!({ "name": "studio.get_source_diff", "version": "1.0", "category": "workflow", "permission": "read", "description": "Get unified source diff between revisions or for a refinement record", "inputSchema": obj(pid_plus(json!({ "from_revision_id": { "type": "string" }, "to_revision_id": { "type": "string" }, "refinement_id": { "type": "string" } })), vec!["project_id"]) }),
        json!({ "name": "studio.run_refinement", "version": "1.0", "category": "workflow", "permission": "write", "description": "Run one bounded source refinement with a configured coding agent, validate, draft-render and verify", "inputSchema": obj(pid_plus(json!({ "plan_id": { "type": "string" }, "instructions": { "type": "string" }, "coding_profile_id": { "type": "string" }, "coding_model_id": { "type": "string" }, "reviewer_profile_id": { "type": "string" }, "reviewer_model_id": { "type": "string" }, "mode": { "type": "string" }, "auto_render": { "type": "boolean" }, "budget": { "type": "object" } })), vec!["project_id", "coding_profile_id"]) }),
        json!({ "name": "studio.run_auto_refinement", "version": "1.0", "category": "workflow", "permission": "write", "description": "Run the bounded autonomous review/refine/verify loop (Generate + Review + Refine workflow)", "inputSchema": obj(pid_plus(json!({ "instructions": { "type": "string" }, "coding_profile_id": { "type": "string" }, "coding_model_id": { "type": "string" }, "reviewer_profile_id": { "type": "string" }, "reviewer_model_id": { "type": "string" }, "mode": { "type": "string" }, "budget": { "type": "object" } })), vec!["project_id", "coding_profile_id"]) }),
        json!({ "name": "studio.revert_refinement", "version": "1.0", "category": "workflow", "permission": "write", "description": "Restore the pre-refinement source revision (refuses on newer manual edits)", "inputSchema": obj(pid_plus(json!({ "refinement_id": { "type": "string" } })), vec!["project_id", "refinement_id"]) }),
        json!({ "name": "studio.restore_source_revision", "version": "1.0", "category": "workflow", "permission": "write", "description": "Restore a recorded source revision (refuses on conflicting manual edits)", "inputSchema": obj(pid_plus(json!({ "target_revision_id": { "type": "string" }, "label": { "type": "string" } })), vec!["project_id", "target_revision_id"]) }),
        json!({ "name": "studio.accept_revision", "version": "1.0", "category": "workflow", "permission": "write", "description": "Accept a verified studio refinement revision", "inputSchema": obj(pid_plus(json!({ "refinement_id": { "type": "string" } })), vec!["project_id", "refinement_id"]) }),
        json!({ "name": "studio.get_refinements", "version": "1.0", "category": "workflow", "permission": "read", "description": "List studio refinement history", "inputSchema": obj(pid_plus(json!({})), vec!["project_id"]) }),
        json!({ "name": "studio.cancel_review", "version": "1.0", "category": "workflow", "permission": "write", "description": "Cancel active studio review/refinement for the project", "inputSchema": obj(pid_plus(json!({})), vec!["project_id"]) }),
        json!({ "name": "studio.attach_voiceover", "version": "1.0", "category": "voiceover", "permission": "write", "description": "Validate and copy a narration audio file into <project>/assets/voiceover/ and return relative reference + audio quality report", "inputSchema": obj(pid_plus(json!({ "audio_path": { "type": "string" }, "filename": { "type": "string" } })), vec!["project_id", "audio_path"]) }),
        json!({ "name": "studio.burn_subtitles_post", "version": "1.0", "category": "voiceover", "permission": "write", "description": "Burn an ASS/SRT subtitle file into a rendered HyperFrames/RAEA MP4 via FFmpeg libass into a new output file without modifying source compositions or original video", "inputSchema": obj(pid_plus(json!({ "video_path": { "type": "string" }, "subtitle_path": { "type": "string" }, "output_path": { "type": "string" }, "intentional_silent": { "type": "boolean" } })), vec!["project_id", "video_path", "subtitle_path"]) }),
    ]
}

/// Runs an asynchronous future from sync tool dispatch (CLI / Tauri spawn_blocking).
fn block_on<F: std::future::Future>(fut: F) -> F::Output {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("studio tool runtime");
    rt.block_on(fut)
}

pub fn studio_capabilities(ctx: &StudioToolContext, project_id: Option<&str>) -> StudioCapabilities {
    let project = project_id.and_then(|id| studio_project(&ctx.db, id).ok());
    let engine_id = project.as_ref().map(|p| p.engine_id.clone()).unwrap_or_default();
    let adapters = engine_registry(&ctx.paths);
    let status = engine_id
        .is_empty()
        .then_some(None)
        .flatten()
        .or_else(|| adapters.get(&engine_id).map(|a| a.detect()));
    StudioCapabilities {
        schema_version: "1.0".into(),
        tool_api_version: super::STUDIO_REVIEW_TOOL_VERSION.into(),
        engine_id: engine_id.clone(),
        engine_installed: status.as_ref().map(|s| s.installed).unwrap_or(false),
        engine_version: status.as_ref().and_then(|s| s.version.clone()),
        ffmpeg_available: resolve_executable("ffmpeg").is_some(),
        ffprobe_available: resolve_executable("ffprobe").is_some(),
        ocr_available: resolve_executable("tesseract").is_some(),
        modes: vec![
            "manual_generation".into(),
            "review_only".into(),
            "suggest_fixes".into(),
            "auto_fix_technical".into(),
            "autonomous_refinement".into(),
            "manual_approval".into(),
        ],
        tools: studio_tool_definitions(),
        supported_observation_types: vec![
            "frame".into(),
            "contact_sheet".into(),
            "segment".into(),
            "metadata".into(),
            "audio_measurement".into(),
        ],
        rendering_engine: "existing HyperFrames / RAEA pipeline (no duplicate renderer)".into(),
        partial_render_supported: false,
        notes: vec![
            "Observations are extracted from registered render artifacts; stale source revisions are labelled explicitly.".into(),
            "Partial composition preview regeneration is not claimed; the installed engine's draft render is used.".into(),
            "Reviewer capabilities are detected conservatively from adapters/models and can be configured in model-capabilities.json.".into(),
        ],
    }
}

fn pid(args: &Value) -> AppResult<String> {
    args.get("project_id")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| AppError::Validation("project_id is required".into()))
}

fn budget(args: &Value) -> StudioReviewBudget {
    StudioReviewBudget::from_value(args.get("budget"))
}

fn profile(ctx: &StudioToolContext, id: &str) -> AppResult<AgentProfile> {
    ctx.db
        .get_agent_profile(id, &ctx.secrets)?
        .ok_or_else(|| AppError::NotFound(format!("Agent profile '{id}' not found")))
}

/// Synchronous render of a project through the installed engine adapter with staging,
/// media validation, artifact registration and render job history.
pub fn render_project_blocking(
    db: &Database,
    paths: &AppPaths,
    project_id: &str,
    quality: &str,
) -> AppResult<Value> {
    render_project_blocking_with_limit(db, paths, project_id, quality, Some(Duration::from_secs(1200)))
}

pub fn render_project_blocking_unlimited(
    db: &Database,
    paths: &AppPaths,
    project_id: &str,
    quality: &str,
) -> AppResult<Value> {
    render_project_blocking_with_limit(db, paths, project_id, quality, None)
}

fn render_project_blocking_with_limit(
    db: &Database,
    paths: &AppPaths,
    project_id: &str,
    quality: &str,
    max_duration: Option<Duration>,
) -> AppResult<Value> {
    let project = studio_project(db, project_id)?;
    let root = fs::canonicalize(&project.root_path)?;
    let adapters = engine_registry(paths);
    let adapter = adapters
        .get(&project.engine_id)
        .ok_or_else(|| AppError::Validation(format!("Unknown engine '{}'", project.engine_id)))?;
    let out_dir = root.join("out");
    fs::create_dir_all(&out_dir)?;
    let job_id = new_id("srender");
    let started_at = now_iso();
    let output = out_dir.join(format!(
        "{quality}_{}_{job_id}.mp4",
        chrono::Utc::now().format("%Y%m%d_%H%M%S")
    ));
    let staging = out_dir.join(format!(".studio-render-{job_id}"));
    fs::create_dir_all(&staging)?;
    let staged = staging.join("video.mp4");
    let (bin, args) = adapter.build_render_command(&root, quality, &staged)?;
    register_render_start(db, project_id, &project.engine_id, quality, &job_id, &root)?;
    let mut job = RenderJobRecord {
        id: job_id.clone(),
        project_id: project_id.to_string(),
        engine_id: project.engine_id.clone(),
        quality: quality.to_string(),
        entry_file: adapter.inspect_composition(&root).ok().and_then(|c| c.entry_file),
        output_path: None,
        status: "running".into(),
        error: None,
        started_at: started_at.clone(),
        finished_at: None,
    };
    db.upsert_render_job(&job)?;
    let log_path = staging.join("render.log");
    let log_file = fs::File::create(&log_path)?;
    let log_err = log_file.try_clone()?;
    let mut cmd = std::process::Command::new(&bin);
    cmd.args(&args)
        .current_dir(&root)
        .env("PWD", &root)
        .env("PATH", crate::paths::build_enriched_path())
        .stdin(Stdio::null())
        .stdout(Stdio::from(log_file))
        .stderr(Stdio::from(log_err));
    crate::platform::configure_process_group_std(&mut cmd);
    let mut child = cmd.spawn();
    let result: AppResult<()> = (|| {
        let child = child.as_mut().map_err(|e| AppError::Process(format!("Failed to start renderer: {e}")))?;
        let started = Instant::now();
        loop {
            match child.try_wait()? {
                Some(status) => {
                    if status.success() {
                        break;
                    }
                    let log = fs::read_to_string(&log_path).unwrap_or_default();
                    let tail: String = log.chars().rev().take(800).collect::<String>().chars().rev().collect();
                    return Err(AppError::Process(format!("Engine render failed: {}", tail.trim())));
                }
                None => {
                    if max_duration.is_some_and(|limit| started.elapsed() > limit) {
                        let pid = child.id();
                        kill_process_group(pid);
                        let _ = child.kill();
                        return Err(AppError::Process("Draft render timed out".into()));
                    }
                    std::thread::sleep(Duration::from_millis(120));
                }
            }
        }
        let media = crate::engines::media_probe::probe_media(&staged)?;
        if media.video_codec.is_none() || !media.duration_secs.is_finite() || media.duration_secs <= 0.0 {
            return Err(AppError::Validation("Renderer produced no playable video stream".into()));
        }
        fs::rename(&staged, &output)?;
        Ok(())
    })();
    let _ = fs::remove_dir_all(&staging);
    match result {
        Ok(()) => {
            job.status = "completed".into();
            job.output_path = Some(output.to_string_lossy().into_owned());
            job.finished_at = Some(now_iso());
            db.upsert_render_job(&job)?;
            update_render_artifact_status(db, &job)?;
            Ok(json!({ "job": job, "artifactId": job_id }))
        }
        Err(e) => {
            job.status = "failed".into();
            job.error = Some(e.to_string());
            job.finished_at = Some(now_iso());
            let _ = db.upsert_render_job(&job);
            let _ = update_render_artifact_status(db, &job);
            Err(e)
        }
    }
}

pub fn invoke_studio_tool(ctx: &StudioToolContext, name: &str, args: &Value) -> AppResult<Value> {
    if name == "studio.get_capabilities" {
        let project_id = args.get("project_id").and_then(|v| v.as_str());
        return Ok(serde_json::to_value(studio_capabilities(ctx, project_id))?);
    }
    let project_id = pid(args)?;
    let project = studio_project(&ctx.db, &project_id)?;
    match name {
        "studio.get_project" => {
            let working = describe_working_source(&ctx.db, &project_id)?;
            Ok(json!({ "project": project, "source": working }))
        }
        "studio.get_engine_capabilities" => {
            let adapters = engine_registry(&ctx.paths);
            let status = adapters.get(&project.engine_id).map(|a| a.detect());
            Ok(json!({ "projectId": project_id, "engineId": project.engine_id, "status": status, "capabilities": studio_capabilities(ctx, Some(&project_id)) }))
        }
        "studio.get_source_revision" => {
            if let Some(rid) = args.get("revision_id").and_then(|v| v.as_str()) {
                Ok(serde_json::to_value(get_source_revision(&ctx.db, rid)?)?)
            } else {
                Ok(json!({ "projectId": project_id, "revisions": ctx.db.studio_list_source_revisions(&project_id)?, "working": describe_working_source(&ctx.db, &project_id)? }))
            }
        }
        "studio.create_source_checkpoint" => {
            let label = args.get("label").and_then(|v| v.as_str()).unwrap_or("Manual source checkpoint");
            let force = args.get("force_new").and_then(|v| v.as_bool()).unwrap_or(false);
            let rev = create_source_checkpoint(&ctx.db, &super::studio_root(&ctx.paths), &project_id, label, force)?;
            Ok(serde_json::to_value(rev)?)
        }
        "studio.get_render_artifact" => {
            if let Some(aid) = args.get("artifact_id").and_then(|v| v.as_str()) {
                let artifact = get_artifact(&ctx.db, aid)?;
                if artifact.project_id != project_id {
                    return Err(AppError::PermissionDenied("Artifact belongs to a different project".into()));
                }
                Ok(serde_json::to_value(artifact)?)
            } else {
                Ok(json!({ "projectId": project_id, "artifacts": ctx.db.studio_list_artifacts(&project_id)? }))
            }
        }
        "studio.capture_frame" => {
            let aid = args.get("artifact_id").and_then(|v| v.as_str());
            let time_us = args.get("time_us").and_then(|v| v.as_i64()).ok_or_else(|| AppError::Validation("time_us is required".into()))?;
            let obs = capture_frame(&ctx.db, &ctx.paths, &project, aid, time_us, &budget(args), None)?;
            Ok(serde_json::to_value(obs)?)
        }
        "studio.capture_frame_sequence" => {
            let aid = args.get("artifact_id").and_then(|v| v.as_str());
            let times = args.get("times_us").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|v| v.as_i64()).collect());
            let obs = capture_frame_sequence(&ctx.db, &ctx.paths, &project, aid, times, &budget(args), None)?;
            Ok(serde_json::to_value(obs)?)
        }
        "studio.capture_segment" => {
            let aid = args.get("artifact_id").and_then(|v| v.as_str());
            let start = args.get("start_us").and_then(|v| v.as_i64()).ok_or_else(|| AppError::Validation("start_us is required".into()))?;
            let end = args.get("end_us").and_then(|v| v.as_i64()).ok_or_else(|| AppError::Validation("end_us is required".into()))?;
            let obs = capture_segment(&ctx.db, &ctx.paths, &project, aid, start, end, &budget(args), None)?;
            Ok(serde_json::to_value(obs)?)
        }
        "studio.generate_contact_sheet" => {
            let aid = args.get("artifact_id").and_then(|v| v.as_str());
            let times = args.get("times_us").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|v| v.as_i64()).collect());
            let (sheet, frames) = capture_contact_sheet(&ctx.db, &ctx.paths, &project, aid, times, &budget(args), None)?;
            Ok(json!({ "sheet": sheet, "frames": frames }))
        }
        "studio.inspect_render" => {
            let aid = args.get("artifact_id").and_then(|v| v.as_str());
            let mode = args.get("mode").and_then(|v| v.as_str()).unwrap_or("review_only");
            let report = inspect_render(&ctx.db, &ctx.paths, &project, aid, mode, &budget(args), None)?;
            Ok(serde_json::to_value(report)?)
        }
        "studio.inspect_scene_timing" => {
            inspect_scene_timing(&ctx.db, &project, args.get("artifact_id").and_then(|v| v.as_str()))
        }
        "studio.analyze_audio" => analyze_audio(&ctx.db, &ctx.paths, &project, args.get("artifact_id").and_then(|v| v.as_str())),
        "studio.analyze_motion" => analyze_motion(&ctx.db, &ctx.paths, &project, args.get("artifact_id").and_then(|v| v.as_str()), &budget(args), None),
        "studio.detect_black_frames" => detect_black_frames_report(&ctx.db, &ctx.paths, &project, args.get("artifact_id").and_then(|v| v.as_str()), &budget(args), None),
        "studio.inspect_safe_areas" => inspect_safe_areas(&ctx.db, &ctx.paths, &project, args.get("artifact_id").and_then(|v| v.as_str()), &budget(args), None),
        "studio.compare_renders" => {
            let from = args.get("from_artifact_id").and_then(|v| v.as_str()).ok_or_else(|| AppError::Validation("from_artifact_id is required".into()))?;
            let to = args.get("to_artifact_id").and_then(|v| v.as_str()).ok_or_else(|| AppError::Validation("to_artifact_id is required".into()))?;
            let cmp = compare_artifact_renders(&ctx.db, &ctx.paths, &project, from, to, args.get("time_us").and_then(|v| v.as_i64()), &budget(args))?;
            Ok(serde_json::to_value(cmp)?)
        }
        "studio.get_review_findings" => {
            let report = match args.get("report_id").and_then(|v| v.as_str()) {
                Some(id) => get_report(&ctx.db, id)?,
                None => latest_report(&ctx.db, &project_id)?.ok_or_else(|| AppError::NotFound("No studio review report exists yet".into()))?,
            };
            if report.project_id != project_id {
                return Err(AppError::PermissionDenied("Report belongs to a different project".into()));
            }
            Ok(json!({
                "reportId": report.report_id,
                "engineId": report.engine_id,
                "sourceRevisionId": report.source_revision_id,
                "renderArtifactId": report.render_artifact_id,
                "visualReviewStatus": report.visual_review_status,
                "findings": report.findings,
                "measurements": report.measurements,
                "limitations": report.limitations,
            }))
        }
        "studio.list_reports" => Ok(serde_json::to_value(list_reports(&ctx.db, &project_id)?)?),
        "studio.run_agent_review" => {
            let profile_id = args.get("agent_profile_id").and_then(|v| v.as_str()).ok_or_else(|| AppError::Validation("agent_profile_id is required".into()))?;
            let p = profile(ctx, profile_id)?;
            let cancel = begin_studio_review(&project_id);
            let report = block_on(run_studio_agent_review(
                Arc::clone(&ctx.db), Arc::clone(&ctx.paths), Arc::clone(&ctx.secrets), p,
                args.get("model_id").and_then(|v| v.as_str()).map(str::to_string),
                project_id.clone(),
                args.get("artifact_id").and_then(|v| v.as_str()).map(str::to_string),
                budget(args),
                args.get("mode").and_then(|v| v.as_str()).unwrap_or("review_only").to_string(),
                args.get("prompt").and_then(|v| v.as_str()).map(str::to_string),
                args.get("focus_timestamp_us").and_then(|v| v.as_i64()),
                args.get("allow_text_only").and_then(|v| v.as_bool()).unwrap_or(false),
                cancel,
            ))?;
            Ok(serde_json::to_value(report)?)
        }
        "studio.create_refinement_plan" => {
            let plan = create_studio_refinement_plan(
                &ctx.db, &ctx.paths, &project,
                args.get("report_id").and_then(|v| v.as_str()),
                args.get("finding_ids").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()),
                args.get("instructions").and_then(|v| v.as_str()),
            )?;
            Ok(serde_json::to_value(plan)?)
        }
        "studio.validate_composition" => {
            let adapters = engine_registry(&ctx.paths);
            let adapter = adapters.get(&project.engine_id).ok_or_else(|| AppError::Validation(format!("Engine adapter '{}' not available", project.engine_id)))?;
            let report = adapter.validate_project(Path::new(&project.root_path))?;
            Ok(serde_json::to_value(report)?)
        }
        "studio.request_draft_render" => {
            let quality = args.get("quality").and_then(|v| v.as_str()).unwrap_or("draft");
            render_project_blocking(&ctx.db, &ctx.paths, &project_id, quality)
        }
        "studio.get_render_status" => {
            if let Some(aid) = args.get("artifact_id").and_then(|v| v.as_str()) {
                Ok(serde_json::to_value(get_artifact(&ctx.db, aid)?)?)
            } else {
                Ok(json!({ "projectId": project_id, "artifacts": ctx.db.studio_list_artifacts(&project_id)? }))
            }
        }
        "studio.get_source_diff" => {
            if let Some(rid) = args.get("refinement_id").and_then(|v| v.as_str()) {
                Ok(serde_json::to_value(revision_source_diff(&ctx.db, &project_id, rid)?)?)
            } else {
                let from = args.get("from_revision_id").and_then(|v| v.as_str()).ok_or_else(|| AppError::Validation("from_revision_id or refinement_id is required".into()))?;
                let to = args.get("to_revision_id").and_then(|v| v.as_str()).ok_or_else(|| AppError::Validation("to_revision_id is required".into()))?;
                Ok(serde_json::to_value(source_diff(&ctx.db, &project_id, from, to)?)?)
            }
        }
        "studio.run_refinement" => {
            let coding_profile_id = args.get("coding_profile_id").and_then(|v| v.as_str()).ok_or_else(|| AppError::Validation("coding_profile_id is required".into()))?;
            let _ = profile(ctx, coding_profile_id)?;
            let cancel = begin_studio_review(&project_id);
            let record = block_on(run_studio_refinement(
                Arc::clone(&ctx.db), Arc::clone(&ctx.paths), Arc::clone(&ctx.secrets), Arc::clone(&ctx.renders),
                project_id, args.get("plan_id").and_then(|v| v.as_str()).map(str::to_string),
                args.get("instructions").and_then(|v| v.as_str()).map(str::to_string),
                coding_profile_id.to_string(),
                args.get("coding_model_id").and_then(|v| v.as_str()).map(str::to_string),
                args.get("reviewer_profile_id").and_then(|v| v.as_str()).map(str::to_string),
                args.get("reviewer_model_id").and_then(|v| v.as_str()).map(str::to_string),
                args.get("mode").and_then(|v| v.as_str()).unwrap_or("auto_fix_technical").to_string(),
                args.get("auto_render").and_then(|v| v.as_bool()).unwrap_or(true),
                budget(args), cancel,
            ))?;
            Ok(serde_json::to_value(record)?)
        }
        "studio.run_auto_refinement" => {
            let coding_profile_id = args.get("coding_profile_id").and_then(|v| v.as_str()).ok_or_else(|| AppError::Validation("coding_profile_id is required".into()))?;
            let _ = profile(ctx, coding_profile_id)?;
            let cancel = begin_studio_review(&project_id);
            let outcome = block_on(run_studio_refinement_controller(
                Arc::clone(&ctx.db), Arc::clone(&ctx.paths), Arc::clone(&ctx.secrets), Arc::clone(&ctx.renders),
                project_id,
                args.get("mode").and_then(|v| v.as_str()).unwrap_or("autonomous_refinement").to_string(),
                args.get("instructions").and_then(|v| v.as_str()).map(str::to_string),
                coding_profile_id.to_string(),
                args.get("coding_model_id").and_then(|v| v.as_str()).map(str::to_string),
                args.get("reviewer_profile_id").and_then(|v| v.as_str()).map(str::to_string),
                args.get("reviewer_model_id").and_then(|v| v.as_str()).map(str::to_string),
                budget(args), cancel,
            ))?;
            Ok(serde_json::to_value(outcome)?)
        }
        "studio.revert_refinement" => {
            let rid = args.get("refinement_id").and_then(|v| v.as_str()).ok_or_else(|| AppError::Validation("refinement_id is required".into()))?;
            Ok(serde_json::to_value(revert_studio_refinement(&ctx.db, &ctx.paths, &project_id, rid)?)?)
        }
        "studio.restore_source_revision" => {
            let target = args.get("target_revision_id").and_then(|v| v.as_str()).ok_or_else(|| AppError::Validation("target_revision_id is required".into()))?;
            let label = args.get("label").and_then(|v| v.as_str()).unwrap_or("Restore source revision");
            let rev = restore_source_revision(&ctx.db, &super::studio_root(&ctx.paths), &project_id, target, label)?;
            Ok(serde_json::to_value(rev)?)
        }
        "studio.accept_revision" => {
            let rid = args.get("refinement_id").and_then(|v| v.as_str()).ok_or_else(|| AppError::Validation("refinement_id is required".into()))?;
            Ok(serde_json::to_value(accept_studio_revision(&ctx.db, &project_id, rid)?)?)
        }
        "studio.get_refinements" => {
            if let Some(rid) = args.get("refinement_id").and_then(|v| v.as_str()) {
                Ok(serde_json::to_value(get_refinement(&ctx.db, &project_id, rid)?)?)
            } else {
                Ok(serde_json::to_value(list_refinements(&ctx.db, &project_id)?)?)
            }
        }
        "studio.cancel_review" => {
            let cancelled = cancel_studio_review(&project_id);
            Ok(json!({ "projectId": project_id, "cancelled": cancelled }))
        }
        "studio.attach_voiceover" => {
            let proj = studio_project(&ctx.db, &project_id)?;
            let src = Path::new(args.get("audio_path").and_then(|v| v.as_str()).unwrap_or(""));
            if !src.is_file() {
                return Err(AppError::NotFound(format!("Audio file not found: {}", src.display())));
            }
            let report = crate::tts::audio_validate::validate_audio_file(src);
            if !report.ok {
                return Err(AppError::Validation(format!("Voiceover failed audio validation: {}", report.issues.join("; "))));
            }
            let vo_dir = Path::new(&proj.root_path).join("assets/voiceover");
            fs::create_dir_all(&vo_dir)?;
            let fname = args
                .get("filename")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty() && !s.contains(['/', '\\']))
                .map(String::from)
                .or_else(|| src.file_name().and_then(|n| n.to_str()).map(String::from))
                .unwrap_or_else(|| "narration.wav".into());
            let dest = vo_dir.join(&fname);
            if fs::canonicalize(src).ok() != fs::canonicalize(&dest).ok() {
                fs::copy(src, &dest)?;
            }
            Ok(json!({
                "relativePath": format!("assets/voiceover/{fname}"),
                "absolutePath": dest.to_string_lossy(),
                "durationSecs": report.duration_secs,
                "quality": report,
            }))
        }
        "studio.burn_subtitles_post" => {
            let proj = studio_project(&ctx.db, &project_id)?;
            let video = Path::new(args.get("video_path").and_then(|v| v.as_str()).unwrap_or(""));
            let sub = Path::new(args.get("subtitle_path").and_then(|v| v.as_str()).unwrap_or(""));
            if !video.is_file() {
                return Err(AppError::NotFound(format!("Video file not found: {}", video.display())));
            }
            if !sub.is_file() {
                return Err(AppError::NotFound(format!("Subtitle file not found: {}", sub.display())));
            }
            let ffmpeg = resolve_executable("ffmpeg")
                .ok_or_else(|| AppError::Unavailable("ffmpeg required for libass subtitle burn-in".into()))?;
            let out_dir = Path::new(&proj.root_path).join("out");
            fs::create_dir_all(&out_dir)?;
            let out_path = args
                .get("output_path")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| out_dir.join(format!("subtitled_{}.mp4", chrono::Utc::now().format("%Y%m%d_%H%M%S"))));
            if fs::canonicalize(video).ok() == fs::canonicalize(&out_path).ok() {
                return Err(AppError::Validation("Refusing to overwrite original video file.".into()));
            }
            let escaped = crate::video_editor::security::escape_ffmpeg_filter_path(sub);
            let out = std::process::Command::new(ffmpeg)
                .args(["-v", "error", "-y", "-i"])
                .arg(video)
                .args(["-vf", &format!("ass=filename='{escaped}'"), "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p", "-c:a", "copy", "-movflags", "+faststart"])
                .arg(&out_path)
                .stdin(Stdio::null())
                .output()?;
            if !out.status.success() {
                return Err(AppError::Process(format!("Subtitle burn-in failed: {}", String::from_utf8_lossy(&out.stderr).trim())));
            }
            let intentional_silent = args.get("intentional_silent").and_then(|v| v.as_bool()).unwrap_or(false);
            let validation = crate::tts::audio_validate::validate_narrated_video(&out_path, intentional_silent)?;
            Ok(json!({ "outputPath": out_path.to_string_lossy(), "validation": validation }))
        }
        "studio.get_capabilities" => Ok(serde_json::to_value(studio_capabilities(ctx, Some(&project_id)))?),
        other => Err(AppError::NotFound(format!("Unknown studio review tool: {other}"))),
    }
}

#[allow(dead_code)]
pub fn studio_agent_modalities(ctx: &StudioToolContext, profile_id: &str, model_id: &str) -> AppResult<Value> {
    let p = profile(ctx, profile_id)?;
    let cap = detect_model_capabilities(&p, model_id, load_capability_overrides(&ctx.paths.data_dir).as_ref());
    Ok(serde_json::to_value(cap)?)
}

#[allow(dead_code)]
pub fn artifact_for_project(ctx: &StudioToolContext, project: &crate::db::models::Project, aid: &str) -> AppResult<StudioRenderArtifact> {
    let a = super::studio_artifact(&ctx.db, &project.id, aid)?;
    Ok(a)
}

#[allow(dead_code)]
pub fn plan_for_project(ctx: &StudioToolContext, project_id: &str, plan_id: &str) -> AppResult<super::StudioRefinementPlan> {
    load_plan(&ctx.paths, project_id, plan_id)
}

#[allow(dead_code)]
pub fn metadata_for_artifact(db: &Database, project: &crate::db::models::Project, artifact_id: &str) -> AppResult<Value> {
    let artifact = super::studio_artifact(db, &project.id, artifact_id)?;
    metadata_observation(db, project, &artifact)
}

#[allow(dead_code)]
pub fn outcome_type_check(_: StudioRefinementOutcome, _: StudioRefinementRecord, _: StudioRenderArtifact) {}

/// Token-efficient automatic review tool context for Video Studio (HyperFrames / RAEA)
/// coding agents. Returns an empty string for ordinary chat so unrelated prompts stay lean.
pub fn studio_review_prompt_context(prompt: &str, mode: crate::agents::adapters::TaskMode, engine_id: &str) -> String {
    let lower = prompt.to_lowercase();
    let relevant = matches!(mode, crate::agents::adapters::TaskMode::Review | crate::agents::adapters::TaskMode::Edit)
        || ["review", "refine", "improve", "visual", "quality", "frame", "safe area", "typography", "audio", "caption", "đánh giá", "tinh chỉnh", "kiểm tra", "chất lượng", "khung hình", "phụ đề"]
            .iter()
            .any(|w| lower.contains(w));
    if !relevant {
        return String::new();
    }
    let mut md = String::new();
    md.push_str(&format!(
        "\n## FrameBridge Studio Review Tools (engine: {engine_id})\n\
        The application exposes real preview observation and source-refinement tools through the local CLI bridge (no NLE timeline commands apply to this code-to-video project):\n\
        `framebridge-rust-studio --studio-tools` lists JSON schemas; `framebridge-rust-studio --studio-exec <tool> '<json args>'` invokes them.\n"
    ));
    for tool in studio_tool_definitions() {
        let name = tool["name"].as_str().unwrap_or("");
        let desc = tool["description"].as_str().unwrap_or("");
        let perm = tool["permission"].as_str().unwrap_or("read");
        md.push_str(&format!("- `{name}` [{perm}]: {desc}\n"));
    }
    md.push_str(
        "Rules: observations come only from registered render artifacts (never placeholders); a model without verified image transport must not claim visual inspection. Do not use NLE editor tools on HyperFrames/RAEA source. Never bypass engine validation or GSAP integrity. Keep edits editable in source, preserve narration/factual content unless the user approves changes.\n",
    );
    md
}
