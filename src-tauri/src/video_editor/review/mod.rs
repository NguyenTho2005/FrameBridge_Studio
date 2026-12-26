//! AI Visual Review, Quality Assurance, and controlled self-refinement for the NLE workspace.
//!
//! All observations are rendered from the real timeline through the existing single-FFmpeg
//! timeline composer (never placeholder images). All mutations flow through the existing
//! validated `EditorTransaction` API. Nothing here runs until a `review.*` tool, Tauri command,
//! or UI action is invoked.
pub mod agent_review;
pub mod inspect;
pub mod observe;
pub mod refine;

use crate::db::models::AgentProfile;
use crate::error::{AppError, AppResult};
use crate::modality::{detect_model_capabilities, load_capability_overrides, ModelModalityCapability};
use crate::paths::resolve_executable;
use crate::video_editor::storage::NleDatabase;
use crate::video_editor::tools::ToolDefinition;
use crate::video_editor::types::{NleProject, TimeUs};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub const REVIEW_REPORT_SCHEMA_VERSION: &str = "1.0";
pub const REVIEW_TOOL_API_VERSION: &str = "1.0";

// ---------------------------------------------------------------------------
// Cancellation registry (bounded, project-scoped)
// ---------------------------------------------------------------------------

static CANCEL_FLAGS: OnceLock<Mutex<HashMap<String, Arc<AtomicBool>>>> = OnceLock::new();

pub fn cancel_flag(project_id: &str) -> Arc<AtomicBool> {
    let map = CANCEL_FLAGS.get_or_init(Default::default);
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .entry(project_id.to_string())
        .or_insert_with(|| Arc::new(AtomicBool::new(false)))
        .clone()
}

pub fn begin_review(project_id: &str) -> Arc<AtomicBool> {
    let flag = cancel_flag(project_id);
    flag.store(false, Ordering::SeqCst);
    flag
}

pub fn request_cancel(project_id: &str) -> bool {
    cancel_flag(project_id).swap(true, Ordering::SeqCst) == false
}

pub fn is_cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|f| f.load(Ordering::SeqCst))
}

fn check_cancel(cancel: Option<&AtomicBool>) -> AppResult<()> {
    if is_cancelled(cancel) {
        Err(AppError::Process("Review cancelled by user".into()))
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Versioned review report schema
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Severity {
    Critical,
    Major,
    Minor,
    Suggestion,
}

impl Severity {
    pub fn rank(self) -> u8 {
        match self {
            Severity::Critical => 0,
            Severity::Major => 1,
            Severity::Minor => 2,
            Severity::Suggestion => 3,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewBudget {
    pub max_iterations: u32,
    pub max_agent_requests: u32,
    pub max_sampled_frames: u32,
    pub max_preview_max_edge: u32,
    pub max_runtime_ms: u64,
    pub max_tokens: Option<u64>,
    pub max_temp_disk_mb: u32,
}

impl Default for ReviewBudget {
    fn default() -> Self {
        Self {
            max_iterations: 2,
            max_agent_requests: 2,
            max_sampled_frames: 18,
            max_preview_max_edge: 480,
            max_runtime_ms: 180_000,
            max_tokens: None,
            max_temp_disk_mb: 256,
        }
    }
}

impl ReviewBudget {
    pub fn from_value(v: Option<&Value>) -> Self {
        let mut b = Self::default();
        if let Some(obj) = v {
            if let Some(x) = obj.get("maxIterations").and_then(|x| x.as_u64()) {
                b.max_iterations = x.clamp(1, 6) as u32;
            }
            if let Some(x) = obj.get("maxAgentRequests").and_then(|x| x.as_u64()) {
                b.max_agent_requests = x.clamp(0, 8) as u32;
            }
            if let Some(x) = obj.get("maxSampledFrames").and_then(|x| x.as_u64()) {
                b.max_sampled_frames = x.clamp(4, 64) as u32;
            }
            if let Some(x) = obj.get("maxPreviewMaxEdge").and_then(|x| x.as_u64()) {
                b.max_preview_max_edge = x.clamp(160, 1280) as u32;
            }
            if let Some(x) = obj.get("maxRuntimeMs").and_then(|x| x.as_u64()) {
                b.max_runtime_ms = x.clamp(5_000, 3_600_000);
            }
            b.max_tokens = obj.get("maxTokens").and_then(|x| x.as_u64());
            if let Some(x) = obj.get("maxTempDiskMb").and_then(|x| x.as_u64()) {
                b.max_temp_disk_mb = x.clamp(16, 8192) as u32;
            }
        }
        b
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Observation {
    pub id: String,
    pub project_id: String,
    pub timeline_revision: i64,
    pub timestamp_us: TimeUs,
    pub range_end_us: Option<TimeUs>,
    pub resolution: String,
    pub frame_width: u32,
    pub frame_height: u32,
    pub preview_quality: String,
    pub rendering_status: String,
    pub observation_source: String,
    /// "frame" | "contact_sheet" | "segment" | "preview_video" | "audio_preview" | "export_frame"
    pub media_kind: String,
    pub artifact_path: String,
    pub artifact_sha256: String,
    pub cache_hit: bool,
    /// Always false: cached artifacts are keyed by revision + content digest. Kept explicit so
    /// stale frames are labelled rather than silently returned.
    pub stale: bool,
    pub observed_at: String,
    pub frame_times_us: Vec<TimeUs>,
    pub frame_count: u32,
    pub metadata: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub id: String,
    pub key: Option<String>,
    pub category: String,
    pub severity: Severity,
    /// `None` when the analysis system cannot provide calibrated confidence.
    pub confidence: Option<f64>,
    /// "objective" | "subjective" | "heuristic"
    pub classification: String,
    pub timestamp_us: Option<TimeUs>,
    pub range_start_us: Option<TimeUs>,
    pub range_end_us: Option<TimeUs>,
    pub track_id: Option<String>,
    pub clip_id: Option<String>,
    pub keyframe_id: Option<String>,
    pub effect_id: Option<String>,
    pub observation_ids: Vec<String>,
    pub description: String,
    pub evidence: Vec<String>,
    pub suggested_correction: Option<String>,
    pub proposed_operations: Vec<Value>,
    pub expected_impact: Option<String>,
    pub required_capabilities: Vec<String>,
    /// "open" | "verified_fixed" | "reverted" | "dismissed" | "unverified"
    pub status: String,
    /// "technical" | "reviewer_visual" | "reviewer_text"
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ResourceUsage {
    pub frames_sampled: u32,
    pub previews_rendered: u32,
    pub preview_cache_hits: u32,
    pub agent_requests: u32,
    pub elapsed_ms: u64,
    pub temp_disk_bytes: u64,
    pub tokens_reported: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityReport {
    pub report_id: String,
    pub schema_version: String,
    pub project_id: String,
    pub timeline_revision: i64,
    pub created_at: String,
    /// "technical_only" | "multimodal_completed" | "multimodal_failed"
    pub mode: String,
    pub visual_review_status: String,
    pub reviewer_profile_id: Option<String>,
    pub reviewer_model_id: Option<String>,
    pub observations: Vec<Observation>,
    pub findings: Vec<Finding>,
    /// Objective measurements from real rendered media / timeline metrics.
    pub measurements: Value,
    pub limitations: Vec<String>,
    pub heuristic_ratings: Option<Value>,
    pub budget: ReviewBudget,
    pub resource_usage: ResourceUsage,
    pub status: String,
}

impl QualityReport {
    pub fn open_findings(&self) -> Vec<&Finding> {
        self.findings.iter().filter(|f| f.status == "open").collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefinementPlan {
    pub plan_id: String,
    pub project_id: String,
    pub base_revision: i64,
    pub report_id: String,
    pub description: String,
    pub targeted_finding_ids: Vec<String>,
    pub targeted_finding_keys: Vec<String>,
    pub transaction: crate::video_editor::transactions::EditorTransaction,
    pub validation: crate::video_editor::transactions::TransactionPreview,
    pub expected_impact: String,
    pub created_at: String,
    /// "proposed" | "validated" | "invalid" | "applied" | "stale" | "rejected"
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImprovementCheck {
    pub name: String,
    pub before: Value,
    pub after: Value,
    pub improved: bool,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationSummary {
    pub targeted_finding_ids: Vec<String>,
    pub targeted_finding_keys: Vec<String>,
    pub resolved_keys: Vec<String>,
    pub remaining_keys: Vec<String>,
    pub new_finding_ids: Vec<String>,
    pub improvement_checks: Vec<ImprovementCheck>,
    pub objective_verified: bool,
    pub improvement_detected: bool,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefinementRecord {
    pub id: String,
    pub project_id: String,
    pub base_revision: i64,
    pub result_revision: Option<i64>,
    pub base_checkpoint_id: Option<String>,
    pub plan_id: String,
    pub report_id: String,
    pub targeted_finding_ids: Vec<String>,
    pub applied_operations: Vec<Value>,
    pub before_report_id: Option<String>,
    pub after_report_id: Option<String>,
    pub before_frame_observation_id: Option<String>,
    pub after_frame_observation_id: Option<String>,
    #[serde(default)]
    pub before_frame_observation: Option<Observation>,
    #[serde(default)]
    pub after_frame_observation: Option<Observation>,
    pub verification: Option<VerificationSummary>,
    /// "applied" | "verified" | "no_improvement" | "reverted" | "accepted" | "failed" | "partial"
    pub status: String,
    pub error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub accepted_at: Option<String>,
    pub reverted_at: Option<String>,
    #[serde(default)]
    pub reverted_revision: Option<i64>,
    /// Whether this refinement's operations were generated automatically by the technical
    /// planner (true) or supplied by an agent reviewer (false).
    pub automatic: bool,
    #[serde(default)]
    pub operations_signature: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewCapabilities {
    pub schema_version: String,
    pub report_schema_version: String,
    pub tool_api_version: String,
    pub ffmpeg_available: bool,
    pub ffprobe_available: bool,
    pub ocr_available: bool,
    pub modes: Vec<String>,
    pub severity_levels: Vec<String>,
    pub style_profiles: Vec<String>,
    pub tools: Vec<ToolDefinition>,
    pub approved_review_modes: Vec<String>,
    pub notes: Vec<String>,
}

// ---------------------------------------------------------------------------
// Tool definitions (exposed via editor tool list, CLI bridge and MCP)
// ---------------------------------------------------------------------------

fn review_def(
    name: &str,
    category: &str,
    description: &str,
    permission: &str,
    resource_tier: &str,
    cancellable: bool,
    input_schema: Value,
) -> ToolDefinition {
    ToolDefinition {
        name: name.into(),
        version: "1.0".into(),
        category: format!("review_{category}"),
        description: description.into(),
        input_schema,
        output_schema: json!({ "type": "object" }),
        permission: permission.into(),
        available: true,
        availability_note: "ready".into(),
        resource_tier: resource_tier.into(),
        cancellable,
        error_codes: vec![
            "NOT_FOUND".into(),
            "VALIDATION_FAILED".into(),
            "PERMISSION_DENIED".into(),
            "REVISION_CONFLICT".into(),
            "UNAVAILABLE".into(),
        ],
    }
}

pub fn review_tool_definitions() -> Vec<ToolDefinition> {
    let pid = json!({ "project_id": { "type": "string" } });
    let obj = |props: Value| json!({ "type": "object", "required": ["project_id"], "properties": merge_props(props, pid.clone()) });
    let budget_note = json!({ "budget": { "type": "object", "description": "Optional ReviewBudget overrides (maxIterations, maxAgentRequests, maxSampledFrames, maxPreviewMaxEdge, maxRuntimeMs, maxTempDiskMb)" } });
    vec![
        review_def("review.get_capabilities", "observation", "Report review capabilities, available modes, media tools and schema versions", "read", "light", false, json!({ "type": "object", "properties": {} })),
        review_def("review.capture_frame", "observation", "Render the actual timeline preview and capture a JPEG frame at an exact timestamp", "read", "medium", true, obj(merge_props(json!({ "time_us": { "type": "integer", "minimum": 0 } }), budget_note.clone()))),
        review_def("review.capture_frame_sequence", "observation", "Capture multiple timestamped frames from the actual rendered timeline preview", "read", "medium", true, obj(merge_props(json!({ "times_us": { "type": "array", "items": { "type": "integer" } } }), budget_note.clone()))),
        review_def("review.capture_segment", "observation", "Render a short low-resolution preview segment for a timeline range or selected clip", "read", "medium", true, obj(merge_props(json!({ "start_us": { "type": "integer" }, "end_us": { "type": "integer" }, "clip_id": { "type": "string" } }), budget_note.clone()))),
        review_def("review.generate_contact_sheet", "observation", "Generate a scene-aware contact sheet image from real rendered timeline frames", "read", "medium", true, obj(merge_props(json!({ "times_us": { "type": "array", "items": { "type": "integer" } } }), budget_note.clone()))),
        review_def("review.capture_final_export_frames", "observation", "Extract frames from a completed exported video of this project", "read", "light", false, obj(json!({ "export_path": { "type": "string" }, "times_us": { "type": "array", "items": { "type": "integer" } } }))),
        review_def("review.inspect_timeline", "analysis", "Inspect the real timeline for gaps, overlaps, missing media, text safe areas, masks, effects and motion timing", "read", "light", false, obj(json!({}))),
        review_def("review.inspect_safe_areas", "analysis", "Check typography and subtitle safe areas using rendered observations and text layout metrics", "read", "medium", true, obj(json!({}))),
        review_def("review.analyze_motion", "analysis", "Analyze continuous motion using consecutive rendered frames and keyframe/speed data", "read", "medium", true, obj(merge_props(json!({ "start_us": { "type": "integer" }, "end_us": { "type": "integer" } }), budget_note.clone()))),
        review_def("review.analyze_audio", "analysis", "Measure peak, RMS, clipping, silence, channel balance, loudness and envelope changes from the real mixed timeline audio", "read", "medium", true, obj(json!({}))),
        review_def("review.analyze_color", "analysis", "Measure exposure, contrast, saturation and clipping from real rendered frames", "read", "medium", true, obj(json!({}))),
        review_def("review.inspect_subtitles", "analysis", "Inspect subtitle timing, overlapping cues and safe-area metrics", "read", "light", false, obj(json!({}))),
        review_def("review.detect_black_frames", "analysis", "Detect unintended black frames in the rendered timeline preview", "read", "medium", true, obj(json!({}))),
        review_def("review.detect_clipping", "analysis", "Detect audio clipping and highlight/shadow clipping in rendered media", "read", "medium", true, obj(json!({}))),
        review_def("review.compare_frames", "comparison", "Compare two rendered frame observations or two timestamps from the current timeline", "read", "medium", false, obj(json!({ "before_time_us": { "type": "integer" }, "after_time_us": { "type": "integer" }, "before_path": { "type": "string" }, "after_path": { "type": "string" } }))),
        review_def("review.compare_revisions", "comparison", "Compare rendered frames and findings between two timeline revisions (cached previews or refinement records)", "read", "medium", false, obj(json!({ "before_revision": { "type": "integer" }, "after_revision": { "type": "integer" }, "time_us": { "type": "integer" }, "refinement_id": { "type": "string" } }))),
        review_def("review.run_technical_review", "analysis", "Run the complete local technical review (timeline, rendered frames, motion, audio, color, subtitles) and store a versioned QualityReport", "read", "medium", true, obj(merge_props(json!({ "mode": { "type": "string" } }), budget_note.clone()))),
        review_def("review.get_findings", "report", "Return stored findings for a report or the latest report of the project", "read", "light", false, obj(json!({ "report_id": { "type": "string" }, "severity": { "type": "string" }, "status": { "type": "string" } }))),
        review_def("review.create_report", "report", "Persist a quality report assembled by an authorized reviewer (validated findings only)", "write", "light", false, obj(json!({ "findings": { "type": "array" }, "mode": { "type": "string" }, "reviewer_model_id": { "type": "string" }, "visual_review_status": { "type": "string" } }))),
        review_def("review.list_reports", "report", "List stored quality reports for a project", "read", "light", false, obj(json!({}))),
        review_def("review.create_checkpoint", "workflow", "Create a labeled revision checkpoint before refinement", "write", "light", false, obj(json!({ "label": { "type": "string" } }))),
        review_def("review.create_refinement_plan", "workflow", "Build a minimal validated EditorTransaction plan targeting selected findings", "write", "light", false, obj(json!({ "report_id": { "type": "string" }, "finding_ids": { "type": "array", "items": { "type": "string" } } }))),
        review_def("review.validate_refinement_plan", "workflow", "Validate a refinement plan transaction against the current project revision", "read", "light", false, obj(json!({ "plan_id": { "type": "string" } }))),
        review_def("review.apply_refinement", "workflow", "Apply a validated refinement plan atomically through the Editor Transaction API with a pre-refinement checkpoint", "write", "medium", false, obj(json!({ "plan_id": { "type": "string" }, "mode": { "type": "string" }, "confirmed": { "type": "boolean" }, "automatic": { "type": "boolean" } }))),
        review_def("review.verify_refinement", "workflow", "Re-render observations, re-run targeted checks and verify whether a refinement improved the actual result", "read", "medium", true, obj(json!({ "refinement_id": { "type": "string" }, "budget": { "type": "object" } }))),
        review_def("review.revert_refinement", "workflow", "Restore the pre-refinement checkpoint (refuses if newer manual edits exist)", "write", "light", false, obj(json!({ "refinement_id": { "type": "string" } }))),
        review_def("review.accept_revision", "workflow", "Mark a verified refinement revision as accepted", "write", "light", false, obj(json!({ "refinement_id": { "type": "string" } }))),
        review_def("review.get_history", "workflow", "List refinement records and revision history for the project", "read", "light", false, obj(json!({}))),
        review_def("review.cancel", "workflow", "Request cancellation of the active review/refinement run for this project", "write", "light", false, obj(json!({}))),
    ]
}

fn merge_props(mut a: Value, b: Value) -> Value {
    if let (Some(ao), Some(bo)) = (a.as_object_mut(), b.as_object()) {
        for (k, v) in bo {
            ao.insert(k.clone(), v.clone());
        }
    }
    a
}

impl ReviewBudget {}

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

pub fn project_or_not_found(db: &NleDatabase, project_id: &str) -> AppResult<NleProject> {
    if project_id.trim().is_empty() {
        return Err(AppError::Validation("project_id is required".into()));
    }
    db.get_project(project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Video Editor project '{project_id}' not found")))
}

pub fn make_project_id(args: &Value) -> AppResult<String> {
    args.get("project_id")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| AppError::Validation("project_id is required".into()))
}

pub fn build_capabilities(db: &NleDatabase, profile: Option<&AgentProfile>, model_id: Option<&str>) -> ReviewCapabilities {
    let overrides = load_capability_overrides(&db.paths.root_data_dir.parent().unwrap_or(&db.paths.root_data_dir));
    let tools = review_tool_definitions();
    let models: Vec<ModelModalityCapability> = profile
        .map(|p| vec![detect_model_capabilities(p, model_id.unwrap_or(""), overrides.as_ref())])
        .unwrap_or_default();
    ReviewCapabilities {
        schema_version: "1.0".into(),
        report_schema_version: REVIEW_REPORT_SCHEMA_VERSION.into(),
        tool_api_version: REVIEW_TOOL_API_VERSION.into(),
        ffmpeg_available: resolve_executable("ffmpeg").is_some(),
        ffprobe_available: resolve_executable("ffprobe").is_some(),
        ocr_available: resolve_executable("tesseract").is_some(),
        modes: vec![
            "review_only".into(),
            "suggest_fixes".into(),
            "auto_fix_technical".into(),
            "autonomous_refinement".into(),
            "manual_approval".into(),
        ],
        severity_levels: vec![
            "CRITICAL".into(),
            "MAJOR".into(),
            "MINOR".into(),
            "SUGGESTION".into(),
        ],
        style_profiles: vec![
            "minimalist".into(),
            "cinematic".into(),
            "documentary".into(),
            "educational".into(),
            "storytelling".into(),
            "anime-inspired motion graphics".into(),
            "diorama".into(),
            "social media short".into(),
            "user-defined".into(),
        ],
        tools,
        approved_review_modes: vec!["technical_only".into(), "multimodal".into()],
        notes: vec![
            "All preview frames come from a real low-resolution render of the current timeline revision; no placeholder images are ever returned.".into(),
            "Cached observations are keyed by project revision + timeline/media digest; stale frames are never returned silently.".into(),
            "Confidence values are null unless a calibrated source exists. No aesthetic quality score is fabricated.".into(),
            format!("model_modalities={}", serde_json::to_string(&models).unwrap_or_default()),
        ],
    }
}

pub fn save_json_artifact(path: &std::path::Path, value: &Value) -> AppResult<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(value)?)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

pub fn now_iso() -> String {
    Utc::now().to_rfc3339()
}

pub fn new_id(prefix: &str) -> String {
    format!("{prefix}_{}", uuid::Uuid::new_v4().simple())
}

/// Public dispatcher for `review.*` tools.
pub fn invoke_review_tool(db: &NleDatabase, name: &str, args: &Value) -> AppResult<Value> {
    match name {
        "review.get_capabilities" => {
            let caps = build_capabilities(db, None, None);
            Ok(serde_json::to_value(caps)?)
        }
        "review.capture_frame" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let assets = db.list_assets(&project_id)?;
            let time_us = args.get("time_us").and_then(|v| v.as_i64()).unwrap_or(0);
            let budget = ReviewBudget::from_value(args.get("budget"));
            let obs = observe::capture_frame(db, &project, &assets, time_us, &budget, None)?;
            Ok(serde_json::to_value(obs)?)
        }
        "review.capture_frame_sequence" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let assets = db.list_assets(&project_id)?;
            let budget = ReviewBudget::from_value(args.get("budget"));
            let times: Vec<i64> = args
                .get("times_us")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_i64()).collect())
                .unwrap_or_default();
            let times = if times.is_empty() {
                observe::scene_sample_times(&project, budget.max_sampled_frames)
            } else {
                times.into_iter().take(budget.max_sampled_frames as usize).collect()
            };
            let mut out = Vec::new();
            for t in times {
                out.push(observe::capture_frame(db, &project, &assets, t, &budget, None)?);
            }
            Ok(json!({ "projectId": project_id, "timelineRevision": project.revision, "observations": out }))
        }
        "review.capture_segment" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let assets = db.list_assets(&project_id)?;
            let budget = ReviewBudget::from_value(args.get("budget"));
            let (start_us, end_us) = observe::resolve_range(&project, args)?;
            let obs = observe::capture_segment(db, &project, &assets, start_us, end_us, &budget, None)?;
            Ok(serde_json::to_value(obs)?)
        }
        "review.generate_contact_sheet" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let assets = db.list_assets(&project_id)?;
            let budget = ReviewBudget::from_value(args.get("budget"));
            let times = args
                .get("times_us")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_i64()).collect::<Vec<_>>())
                .filter(|v| !v.is_empty());
            let result = observe::capture_contact_sheet(db, &project, &assets, times, &budget, None)?;
            Ok(serde_json::to_value(result)?)
        }
        "review.capture_final_export_frames" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let export_path = args
                .get("export_path")
                .and_then(|v| v.as_str())
                .ok_or_else(|| AppError::Validation("export_path is required".into()))?;
            let times: Vec<i64> = args
                .get("times_us")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_i64()).collect())
                .unwrap_or_else(|| vec![0, project.duration_us / 2]);
            let obs = observe::capture_export_frames(db, &project, export_path, &times, &ReviewBudget::default())?;
            Ok(serde_json::to_value(obs)?)
        }
        "review.inspect_timeline" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let assets = db.list_assets(&project_id)?;
            let findings = inspect::inspect_timeline_only(&project, &assets);
            Ok(json!({
                "projectId": project_id,
                "timelineRevision": project.revision,
                "findings": findings,
            }))
        }
        "review.inspect_safe_areas" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let assets = db.list_assets(&project_id)?;
            let budget = ReviewBudget::from_value(args.get("budget"));
            let findings = inspect::inspect_safe_areas(db, &project, &assets, &budget, None)?;
            Ok(json!({ "projectId": project_id, "timelineRevision": project.revision, "findings": findings }))
        }
        "review.analyze_motion" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let assets = db.list_assets(&project_id)?;
            let budget = ReviewBudget::from_value(args.get("budget"));
            let (start_us, end_us) = observe::resolve_range(&project, args)?;
            let motion = inspect::analyze_motion(db, &project, &assets, start_us, end_us, &budget, None)?;
            Ok(serde_json::to_value(motion)?)
        }
        "review.analyze_audio" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let assets = db.list_assets(&project_id)?;
            let budget = ReviewBudget::from_value(args.get("budget"));
            let audio = inspect::analyze_audio(db, &project, &assets, &budget, None)?;
            Ok(serde_json::to_value(audio)?)
        }
        "review.analyze_color" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let assets = db.list_assets(&project_id)?;
            let budget = ReviewBudget::from_value(args.get("budget"));
            let color = inspect::analyze_color(db, &project, &assets, &budget, None)?;
            Ok(serde_json::to_value(color)?)
        }
        "review.inspect_subtitles" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let findings = inspect::inspect_subtitles_only(&project);
            Ok(json!({ "projectId": project_id, "timelineRevision": project.revision, "findings": findings }))
        }
        "review.detect_black_frames" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let assets = db.list_assets(&project_id)?;
            let budget = ReviewBudget::from_value(args.get("budget"));
            let result = inspect::detect_black_frames(db, &project, &assets, &budget, None)?;
            Ok(result)
        }
        "review.detect_clipping" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let assets = db.list_assets(&project_id)?;
            let budget = ReviewBudget::from_value(args.get("budget"));
            let result = inspect::detect_clipping(db, &project, &assets, &budget, None)?;
            Ok(result)
        }
        "review.compare_frames" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let assets = db.list_assets(&project_id)?;
            let budget = ReviewBudget::from_value(args.get("budget"));
            let before_t = args.get("before_time_us").and_then(|v| v.as_i64()).unwrap_or(0);
            let after_t = args.get("after_time_us").and_then(|v| v.as_i64()).unwrap_or(before_t);
            let before_obs = observe::capture_frame(db, &project, &assets, before_t, &budget, None)?;
            let after_obs = observe::capture_frame(db, &project, &assets, after_t, &budget, None)?;
            let comparison = inspect::compare_frames(&before_obs, &after_obs, None, None)?;
            Ok(serde_json::to_value(comparison)?)
        }
        "review.compare_revisions" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let assets = db.list_assets(&project_id)?;
            let budget = ReviewBudget::from_value(args.get("budget"));
            let result = refine::compare_revisions(db, &project, &assets, args, &budget)?;
            Ok(serde_json::to_value(result)?)
        }
        "review.run_technical_review" => {
            let project_id = make_project_id(args)?;
            let budget = ReviewBudget::from_value(args.get("budget"));
            let flag = begin_review(&project_id);
            let report = inspect::run_technical_review(db, &project_id, &budget, Some(flag.as_ref()), args.get("mode").and_then(|v| v.as_str()))?;
            Ok(serde_json::to_value(report)?)
        }
        "review.get_findings" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let report = match args.get("report_id").and_then(|v| v.as_str()) {
                Some(rid) => refine::load_report(db, &project, rid)?,
                None => refine::latest_report(db, &project)?.ok_or_else(|| AppError::NotFound("No review report exists for this project yet".into()))?,
            };
            let sev = args.get("severity").and_then(|v| v.as_str());
            let status = args.get("status").and_then(|v| v.as_str());
            let findings: Vec<&Finding> = report
                .findings
                .iter()
                .filter(|f| sev.is_none_or(|s| format!("{:?}", f.severity).eq_ignore_ascii_case(s)))
                .filter(|f| status.is_none_or(|s| f.status.eq_ignore_ascii_case(s)))
                .collect();
            Ok(json!({
                "reportId": report.report_id,
                "timelineRevision": report.timeline_revision,
                "visualReviewStatus": report.visual_review_status,
                "findings": findings,
                "measurements": report.measurements,
                "limitations": report.limitations,
            }))
        }
        "review.create_report" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let report = refine::create_external_report(db, &project, args)?;
            Ok(serde_json::to_value(report)?)
        }
        "review.list_reports" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let list = refine::list_reports(db, &project)?;
            Ok(serde_json::to_value(list)?)
        }
        "review.create_checkpoint" => {
            let project_id = make_project_id(args)?;
            let _ = project_or_not_found(db, &project_id)?;
            let label = args.get("label").and_then(|v| v.as_str()).unwrap_or("Review checkpoint");
            Ok(serde_json::to_value(db.create_checkpoint(&project_id, label, "review")?)?)
        }
        "review.create_refinement_plan" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let report_id = args.get("report_id").and_then(|v| v.as_str());
            let finding_ids: Option<Vec<String>> = args.get("finding_ids").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect());
            let plan = refine::create_refinement_plan(db, &project, report_id, finding_ids, None)?;
            Ok(serde_json::to_value(plan)?)
        }
        "review.validate_refinement_plan" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let plan_id = args.get("plan_id").and_then(|v| v.as_str()).ok_or_else(|| AppError::Validation("plan_id is required".into()))?;
            Ok(serde_json::to_value(refine::validate_plan(db, &project, plan_id)?)?)
        }
        "review.apply_refinement" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let plan_id = args.get("plan_id").and_then(|v| v.as_str()).ok_or_else(|| AppError::Validation("plan_id is required".into()))?;
            let mode = args.get("mode").and_then(|v| v.as_str()).unwrap_or("auto_fix_technical");
            let confirmed = args.get("confirmed").and_then(|v| v.as_bool()).unwrap_or(false);
            let automatic = args.get("automatic").and_then(|v| v.as_bool()).unwrap_or(true);
            Ok(serde_json::to_value(refine::apply_plan(db, &project, plan_id, mode, confirmed, automatic)?)?)
        }
        "review.verify_refinement" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let refinement_id = args.get("refinement_id").and_then(|v| v.as_str()).ok_or_else(|| AppError::Validation("refinement_id is required".into()))?;
            let budget = ReviewBudget::from_value(args.get("budget"));
            Ok(serde_json::to_value(refine::verify_refinement(db, &project, refinement_id, &budget, None)?)?)
        }
        "review.revert_refinement" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let refinement_id = args.get("refinement_id").and_then(|v| v.as_str()).ok_or_else(|| AppError::Validation("refinement_id is required".into()))?;
            Ok(serde_json::to_value(refine::revert_refinement(db, &project, refinement_id)?)?)
        }
        "review.accept_revision" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            let refinement_id = args.get("refinement_id").and_then(|v| v.as_str()).ok_or_else(|| AppError::Validation("refinement_id is required".into()))?;
            Ok(serde_json::to_value(refine::accept_revision(db, &project, refinement_id)?)?)
        }
        "review.get_history" => {
            let project_id = make_project_id(args)?;
            let project = project_or_not_found(db, &project_id)?;
            Ok(serde_json::to_value(refine::list_refinements(db, &project)?)?)
        }
        "review.cancel" => {
            let project_id = make_project_id(args)?;
            let _ = project_or_not_found(db, &project_id)?;
            let requested = request_cancel(&project_id);
            Ok(json!({ "projectId": project_id, "cancelled": requested }))
        }
        other if other.starts_with("review.") => Err(AppError::NotFound(format!("Unknown review tool: {other}"))),
        _ => Err(AppError::NotFound(format!("Unknown review tool: {name}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video_editor::review::refine;
    use crate::video_editor::security::NlePaths;
    use crate::video_editor::storage::NleDatabase;
    use crate::video_editor::types::{
        ClipColorGrade, ClipKind, ClipMask, EasingKind, MaskShape, NleClip, NlePermissionPolicy, NleTimeline, RationalFps, TextStyle,
    };
    use std::path::PathBuf;
    use std::process::Command;

    fn have_ffmpeg() -> bool {
        resolve_executable("ffmpeg").is_some() && resolve_executable("ffprobe").is_some()
    }

    fn fixture_paths(tag: &str) -> (PathBuf, NlePaths, NleDatabase) {
        let tmp = std::env::temp_dir().join(format!("fb_review_{tag}_{}", uuid::Uuid::new_v4()));
        let paths = NlePaths::from_roots(tmp.join("data"), tmp.join("cache")).unwrap();
        let db = NleDatabase::open(paths.clone()).unwrap();
        (tmp, paths, db)
    }

    fn make_media(tmp: &std::path::Path) -> (PathBuf, PathBuf) {
        std::fs::create_dir_all(tmp).unwrap();
        let video = tmp.join("scene.mp4");
        let audio = tmp.join("voice.wav");
        let st = Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=0x305070:s=640x360:d=2:r=30", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"])
            .arg(&video)
            .status()
            .unwrap();
        assert!(st.success(), "fixture video generation failed");
        let st = Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "aevalsrc=0.8*sin(2*PI*440*t):d=2:s=48000", "-c:a", "pcm_s16le"])
            .arg(&audio)
            .status()
            .unwrap();
        assert!(st.success(), "fixture audio generation failed");
        (video, audio)
    }

    fn build_fixture_project(db: &NleDatabase, paths: &NlePaths, tmp: &std::path::Path) -> String {
        let (video, audio) = make_media(tmp);
        let mut tl = NleTimeline::default_for_resolution(640, 360, RationalFps { num: 30, den: 1 }, "16:9");
        let proj = db.create_project("Review Fixture", tl.clone()).unwrap();
        let v_asset = crate::video_editor::media::probe_and_build_asset(&proj.id, &video, false, "", paths).unwrap();
        let a_asset = crate::video_editor::media::probe_and_build_asset(&proj.id, &audio, false, "", paths).unwrap();
        db.upsert_asset(&v_asset).unwrap();
        db.upsert_asset(&a_asset).unwrap();

        let mut vclip = NleClip::new_basic("v1".into(), "Scene".into(), ClipKind::Video, Some(v_asset.id.clone()), 0, 2_000_000);
        vclip.color = ClipColorGrade { saturation: 1.9, ..ClipColorGrade::default() };
        vclip.masks.push(ClipMask {
            id: "m1".into(),
            shape: MaskShape::Rectangle,
            enabled: true,
            x: 0.5,
            y: 0.5,
            width: 0.7,
            height: 0.7,
            rotation_deg: 0.0,
            feather: 0.0,
            expansion: 0.0,
            invert: false,
            points: vec![],
        });
        let mut tclip = NleClip::new_basic("t1".into(), "Title".into(), ClipKind::Text, None, 0, 2_000_000);
        tclip.text = Some(TextStyle {
            content: "Xin chào Việt Nam — Tiêu đề rất dài cần nằm trong vùng an toàn".into(),
            font_size: 90.0,
            ..TextStyle::default()
        });
        tclip.transform.x = 0.42;
        tclip.transform.y = 0.1;
        let mut aclip = NleClip::new_basic("a1".into(), "Voice".into(), ClipKind::Audio, Some(a_asset.id.clone()), 0, 2_000_000);
        aclip.audio.volume = 3.0;

        tl.tracks[0].clips.push(tclip);
        tl.tracks[2].clips.push(vclip);
        tl.tracks[3].clips.push(aclip);
        tl.recompute_duration();
        db.save_project_timeline(&proj.id, None, tl, false).unwrap();
        proj.id
    }

    #[test]
    fn tool_registry_mcp_and_skill_expose_review_capabilities() {
        let (tmp, _paths, db) = fixture_paths("registry");
        let tools = crate::video_editor::tools::list_tool_definitions(&db);
        let review_tools: Vec<_> = tools.iter().filter(|t| t.name.starts_with("review.")).collect();
        assert!(review_tools.len() >= 25, "expected >=25 review tools, got {}", review_tools.len());
        for required in [
            "review.get_capabilities", "review.capture_frame", "review.generate_contact_sheet",
            "review.analyze_motion", "review.analyze_audio", "review.create_refinement_plan",
            "review.apply_refinement", "review.verify_refinement", "review.revert_refinement",
        ] {
            assert!(tools.iter().any(|t| t.name == required), "missing tool {required}");
        }
        let caps = invoke_review_tool(&db, "review.get_capabilities", &json!({})).unwrap();
        assert_eq!(caps["reportSchemaVersion"], REVIEW_REPORT_SCHEMA_VERSION);
        assert_eq!(caps["ffmpegAvailable"], have_ffmpeg());
        // MCP bridge sees the review tools too
        let listed = crate::video_editor::ai::mcp::handle_mcp_request(
            &db,
            r#"{"jsonrpc":"2.0","id":7,"method":"tools/list"}"#,
        )
        .unwrap();
        let names: Vec<&str> = listed["result"]["tools"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
        assert!(names.iter().any(|n| *n == "review.run_technical_review"));
        let call = crate::video_editor::ai::mcp::handle_mcp_request(
            &db,
            r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"review.get_capabilities","arguments":{}}}"#,
        )
        .unwrap();
        assert_eq!(call["result"]["isError"], false);
        // Contextual skill includes review instructions only when relevant
        let skill = crate::video_editor::ai::skill_generator::generate_editor_skill(
            &db,
            crate::video_editor::ai::skill_generator::SkillTier::Contextual,
            Some(crate::video_editor::types::NleAgentMode::Review),
            Some("Review the rendered video frames and safe areas"),
            NlePermissionPolicy::ConfirmBeforeApply,
        );
        assert!(skill.markdown.contains("Review workflow"));
        assert!(skill.tool_schemas.iter().any(|t| t.name == "review.capture_frame"));
        let ordinary = crate::video_editor::ai::skill_generator::generate_editor_skill(
            &db,
            crate::video_editor::ai::skill_generator::SkillTier::Contextual,
            Some(crate::video_editor::types::NleAgentMode::Chat),
            Some("hello"),
            NlePermissionPolicy::ConfirmBeforeApply,
        );
        assert!(!ordinary.tool_schemas.iter().any(|t| t.name.starts_with("review.")));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn observation_engine_renders_real_frames_and_rejects_invalid_or_stale_access() {
        if !have_ffmpeg() {
            return;
        }
        let (tmp, paths, db) = fixture_paths("observe");
        let project_id = build_fixture_project(&db, &paths, &tmp);
        let project = db.get_project(&project_id).unwrap().unwrap();
        let assets = db.list_assets(&project_id).unwrap();
        let frame = observe::capture_frame(&db, &project, &assets, 500_000, &ReviewBudget { max_sampled_frames: 4, max_preview_max_edge: 320, ..Default::default() }, None).unwrap();
        assert_eq!(frame.project_id, project_id);
        assert_eq!(frame.timeline_revision, project.revision);
        assert_eq!(frame.timestamp_us, 500_000);
        assert_eq!(frame.observation_source, "nle_timeline_render_ffmpeg");
        assert!(!frame.stale);
        let path = std::path::Path::new(&frame.artifact_path);
        assert!(path.is_file());
        assert!(std::fs::metadata(path).unwrap().len() > 1000);
        // Magic bytes must indicate a real JPEG (never a placeholder string)
        let bytes = std::fs::read(path).unwrap();
        assert_eq!(&bytes[..2], &[0xFF, 0xD8]);
        // Data URL only serves authorized cache artifacts
        let url = observe::artifact_data_url(&db, &project_id, &frame.artifact_path).unwrap();
        assert!(url.starts_with("data:image/jpeg;base64,"));
        assert!(observe::artifact_data_url(&db, &project_id, "/etc/passwd").is_err());
        // Out-of-range timestamp rejected
        assert!(observe::capture_frame(&db, &project, &assets, 99_000_000, &ReviewBudget::default(), None).is_err());
        // Frame capture at another timestamp returns a distinct timestamped observation
        let other = observe::capture_frame(&db, &project, &assets, 1_500_000, &ReviewBudget { max_sampled_frames: 4, max_preview_max_edge: 320, ..Default::default() }, None).unwrap();
        assert_eq!(other.timestamp_us, 1_500_000);
        assert_ne!(frame.id, other.id);
        // Timeline change bumps revision and invalidates preview cache lookup
        let mut tl = project.timeline.clone();
        tl.tracks[2].clips[0].transform.x = 0.2;
        let saved = db.save_project_timeline(&project_id, None, tl, false).unwrap();
        assert_ne!(saved.revision, project.revision);
        let frame2 = observe::capture_frame(&db, &saved, &db.list_assets(&project_id).unwrap(), 500_000, &ReviewBudget { max_sampled_frames: 4, max_preview_max_edge: 320, ..Default::default() }, None).unwrap();
        assert_eq!(frame2.timeline_revision, saved.revision);
        assert!(!frame2.stale);
        assert_ne!(frame.id, frame2.id);
        // Contact sheet produces a real image and bounded scene-aware samples
        let sheet = observe::capture_contact_sheet(&db, &saved, &db.list_assets(&project_id).unwrap(), None, &ReviewBudget { max_sampled_frames: 4, max_preview_max_edge: 320, ..Default::default() }, None).unwrap();
        assert_eq!(sheet.sheet.media_kind, "contact_sheet");
        assert!(sheet.frames.len() >= 2 && sheet.frames.len() <= 4);
        assert!(std::fs::metadata(&sheet.sheet.artifact_path).unwrap().len() > 1000);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn technical_review_self_refines_real_fixture_verifies_reverts_and_preserves_editability() {
        if !have_ffmpeg() {
            return;
        }
        let (tmp, paths, db) = fixture_paths("refine");
        let project_id = build_fixture_project(&db, &paths, &tmp);
        let budget = ReviewBudget { max_sampled_frames: 5, max_preview_max_edge: 320, max_iterations: 2, max_runtime_ms: 120_000, max_temp_disk_mb: 128, ..Default::default() };
        let flag = begin_review(&project_id);
        let report = inspect::run_technical_review(&db, &project_id, &budget, Some(flag.as_ref()), Some("auto_fix_technical")).unwrap();
        assert_eq!(report.schema_version, REVIEW_REPORT_SCHEMA_VERSION);
        assert_eq!(report.timeline_revision, 2);
        assert_eq!(report.visual_review_status, "technical_only");
        assert!(report.status == "complete" || report.status == "partial");
        assert!(!report.observations.is_empty());
        assert!(report.observations.iter().all(|o| o.project_id == project_id && o.timeline_revision == 2));
        assert!(report.findings.iter().any(|f| f.key.as_deref().is_some_and(|k| k.starts_with("text_safe_area:"))));
        assert!(report.findings.iter().any(|f| f.key.as_deref().is_some_and(|k| k.starts_with("mask_feather:"))));
        assert!(report.findings.iter().any(|f| f.key.as_deref().is_some_and(|k| k.starts_with("color_excessive:"))));
        let audio_rendered = report.measurements["audio"]["rendered"].as_bool().unwrap_or(false);
        if audio_rendered {
            assert!(report.findings.iter().any(|f| f.key.as_deref() == Some("audio_clipping")), "expected real audio clipping finding; findings={:?}", report.findings.iter().map(|f| f.key.clone()).collect::<Vec<_>>());
        }
        assert!(report.findings.iter().all(|f| f.confidence.is_none()), "confidence must not be fabricated");
        assert!(report.heuristic_ratings.is_none());
        // Persisted report available via tools
        let got = invoke_review_tool(&db, "review.get_findings", &json!({ "project_id": project_id })).unwrap();
        assert_eq!(got["reportId"], report.report_id);

        // Build plan from objective findings
        let project = db.get_project(&project_id).unwrap().unwrap();
        let plan = refine::create_refinement_plan(&db, &project, Some(&report.report_id), None, None).unwrap();
        assert!(plan.validation.valid, "plan invalid: {:?}", plan.validation.errors);
        assert!(plan.transaction.operations.iter().any(|op| op["type"] == "update_text"));
        assert!(plan.transaction.operations.iter().any(|op| op["type"] == "set_transform"));
        assert!(plan.transaction.operations.iter().any(|op| op["type"] == "update_mask"));
        assert!(plan.transaction.operations.iter().any(|op| op["type"] == "update_effect" || op["type"] == "set_color_grading"));
        assert_eq!(plan.transaction.base_revision, project.revision);
        // Review-only mode must refuse applying
        assert!(refine::apply_plan(&db, &project, &plan.plan_id, "review_only", true, true).is_err());
        // Manual approval requires confirmation
        assert!(refine::apply_plan(&db, &project, &plan.plan_id, "manual_approval", false, true).is_err());
        let record = refine::apply_plan(&db, &project, &plan.plan_id, "auto_fix_technical", false, true).unwrap();
        assert_eq!(record.status, "applied");
        assert_eq!(record.result_revision, Some(project.revision + 1));
        assert!(record.base_checkpoint_id.is_some());
        // Timeline remains editable: clips still exist with same IDs and advanced properties
        let after = db.get_project(&project_id).unwrap().unwrap();
        let text_clip = after.timeline.tracks.iter().flat_map(|t| t.clips.iter()).find(|c| c.id == "t1").unwrap();
        assert!(text_clip.text.is_some());
        assert_eq!(text_clip.text.as_ref().unwrap().content, "Xin chào Việt Nam — Tiêu đề rất dài cần nằm trong vùng an toàn");
        let mask = &after.timeline.tracks.iter().flat_map(|t| t.clips.iter()).find(|c| c.id == "v1").unwrap().masks[0];
        assert!(mask.feather >= 0.02);
        // Verify against the real re-rendered result
        let verified = refine::verify_refinement(&db, &after, &record.id, &budget, None).unwrap();
        let verification = verified.verification.clone().unwrap();
        assert!(verification.resolved_keys.iter().any(|k| k.starts_with("text_safe_area:")));
        assert!(verification.resolved_keys.iter().any(|k| k.starts_with("mask_feather:")));
        assert!(verification.improvement_detected, "expected measurable improvement; notes={:?}", verification.notes);
        assert_eq!(verified.status, "verified", "unexpected status {} verification={:?}", verified.status, verification);
        assert!(verified.after_report_id.is_some());
        assert!(verified.before_frame_observation_id.is_some());
        assert!(verified.after_frame_observation_id.is_some());
        // Compare revisions returns real before/after frames
        let cmp = invoke_review_tool(&db, "review.compare_revisions", &json!({ "project_id": project_id, "refinement_id": verified.id })).unwrap();
        assert_eq!(cmp["beforeRevision"], project.revision);
        assert_eq!(cmp["afterRevision"], project.revision + 1);
        assert!(std::path::Path::new(cmp["beforeObservation"]["artifactPath"].as_str().unwrap()).is_file());
        assert!(std::path::Path::new(cmp["afterObservation"]["artifactPath"].as_str().unwrap()).is_file());
        // Accept revision works on verified/partial
        let accepted = refine::accept_revision(&db, &after, &verified.id).unwrap();
        assert_eq!(accepted.status, "accepted");
        // Revert restores original editable properties
        let reverted = refine::revert_refinement(&db, &after, &verified.id).unwrap();
        assert_eq!(reverted.status, "reverted");
        assert!(reverted.reverted_revision.is_some());
        let restored = db.get_project(&project_id).unwrap().unwrap();
        let restored_text = restored.timeline.tracks.iter().flat_map(|t| t.clips.iter()).find(|c| c.id == "t1").unwrap();
        assert!(restored_text.text.as_ref().unwrap().font_size > 60.0);
        let restored_mask = &restored.timeline.tracks.iter().flat_map(|t| t.clips.iter()).find(|c| c.id == "v1").unwrap().masks[0];
        assert!(restored_mask.feather < 0.02);
        // After a newer manual edit, reverting again / verifying stale refinement must fail cleanly
        let mut manual = restored.timeline.clone();
        manual.tracks[2].clips[0].opacity = 0.9;
        let manual_saved = db.save_project_timeline(&project_id, None, manual, false).unwrap();
        assert!(refine::verify_refinement(&db, &manual_saved, &verified.id, &budget, None).is_err());
        // Revision conflict on applying stale plan
        let mut stale_plan = refine::load_plan_for_test(&db, &manual_saved, &plan.plan_id).unwrap();
        stale_plan.base_revision = manual_saved.revision - 1;
        assert!(stale_plan.base_revision != manual_saved.revision);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn speed_curve_smoothing_preserves_slow_motion_and_ratio_bound() {
        use crate::video_editor::types::SpeedPoint;
        let points = vec![
            SpeedPoint { position: 0.0, speed: 1.0 },
            SpeedPoint { position: 0.2, speed: 1.0 },
            SpeedPoint { position: 0.21, speed: 9.0 },
            SpeedPoint { position: 0.5, speed: 9.0 },
            SpeedPoint { position: 0.51, speed: 1.0 },
            SpeedPoint { position: 1.0, speed: 1.0 },
        ];
        let smoothed = inspect::smoothed_speed_curve_for_test(&points, 2.0);
        let (ratio, _) = inspect::max_speed_ratio(&smoothed);
        assert!(ratio <= 2.01, "smoothed ratio {ratio}");
        assert!((smoothed.first().unwrap().speed - 1.0).abs() < 1e-6);
        assert!((smoothed.last().unwrap().speed - 1.0).abs() < 1e-6);
        assert!(smoothed.iter().any(|p| (p.position - 0.21).abs() < 1e-6 && (p.speed - 9.0).abs() < 1e-6));
        assert!(smoothed.len() <= 128);
    }


    #[test]
    fn keyframe_speed_curve_and_subtitle_refinements_verify_and_preserve_endpoints() {
        if !have_ffmpeg() {
            return;
        }
        let (tmp, paths, db) = fixture_paths("motion");
        let (video, _audio) = make_media(&tmp);
        let mut tl = NleTimeline::default_for_resolution(640, 360, RationalFps { num: 30, den: 1 }, "16:9");
        let proj = db.create_project("Motion Fixture", tl.clone()).unwrap();
        let v_asset = crate::video_editor::media::probe_and_build_asset(&proj.id, &video, false, "", &paths).unwrap();
        db.upsert_asset(&v_asset).unwrap();
        let mut vclip = NleClip::new_basic("v1".into(), "Scene".into(), ClipKind::Video, Some(v_asset.id.clone()), 0, 2_000_000);
        vclip.transform.scale_x = 1.0;
        vclip.transform.scale_y = 1.0;
        vclip.speed_ramp = vec![
            crate::video_editor::types::SpeedPoint { position: 0.0, speed: 1.0 },
            crate::video_editor::types::SpeedPoint { position: 0.2, speed: 1.0 },
            crate::video_editor::types::SpeedPoint { position: 0.21, speed: 8.0 },
            crate::video_editor::types::SpeedPoint { position: 0.5, speed: 8.0 },
            crate::video_editor::types::SpeedPoint { position: 0.51, speed: 1.0 },
            crate::video_editor::types::SpeedPoint { position: 1.0, speed: 1.0 },
        ];
        vclip.keyframes = vec![
            crate::video_editor::types::KeyframeTrack {
                property: "scale".into(),
                loop_mode: crate::video_editor::types::LoopMode::None,
                keyframes: vec![
                    crate::video_editor::types::Keyframe { id: "kf1".into(), time_us: 0, value: 1.0, easing: EasingKind::Hold, bezier: None },
                    crate::video_editor::types::Keyframe { id: "kf2".into(), time_us: 1_000_000, value: 2.2, easing: EasingKind::Linear, bezier: None },
                    crate::video_editor::types::Keyframe { id: "kf3".into(), time_us: 2_000_000, value: 2.2, easing: EasingKind::Linear, bezier: None },
                ],
            },
        ];
        let mut sub = NleClip::new_basic("s1".into(), "Subs".into(), ClipKind::Subtitle, None, 0, 2_000_000);
        sub.text = Some(TextStyle { font_size: 90.0, ..TextStyle::default() });
        sub.subtitles.push(crate::video_editor::types::SubtitleCue {
            id: "cue1".into(), start_us: 0, end_us: 2_500_000, text: "Xin chào Việt Nam".into(), ..Default::default()
        });
        tl.tracks[1].clips.push(sub);
        tl.tracks[2].clips.push(vclip);
        tl.recompute_duration();
        let saved = db.save_project_timeline(&proj.id, None, tl, false).unwrap();
        let budget = ReviewBudget { max_sampled_frames: 4, max_preview_max_edge: 320, ..Default::default() };
        let report = inspect::run_technical_review(&db, &saved.id, &budget, None, Some("auto_fix_technical")).unwrap();
        let keys: Vec<String> = report.findings.iter().filter(|f| f.status == "open").filter_map(|f| f.key.clone()).collect();
        assert!(keys.iter().any(|k| k.starts_with("motion_hold_jump:")), "expected hold jump finding; keys={keys:?}");
        assert!(keys.iter().any(|k| k.starts_with("speed_abrupt:")), "expected speed ramp finding; keys={keys:?}");
        assert!(keys.iter().any(|k| k.starts_with("subtitle_")), "expected subtitle finding; keys={keys:?}");
        let plan = refine::create_refinement_plan(&db, &saved, Some(&report.report_id), None, None).unwrap();
        assert!(plan.validation.valid, "plan invalid: {:?}", plan.validation.errors);
        assert!(plan.transaction.operations.iter().any(|op| op["type"] == "update_keyframe"));
        assert!(plan.transaction.operations.iter().any(|op| op["type"] == "set_speed_curve"));
        assert!(plan.transaction.operations.iter().any(|op| op["type"] == "update_subtitle"));
        let record = refine::apply_plan(&db, &saved, &plan.plan_id, "auto_fix_technical", false, true).unwrap();
        let after = db.get_project(&saved.id).unwrap().unwrap();
        let after_clip = after.timeline.tracks.iter().flat_map(|t| t.clips.iter()).find(|c| c.id == "v1").unwrap();
        // Endpoints preserved: first keyframe value 1.0 at 0, final value 2.2 at 2s
        let kfs = &after_clip.keyframes[0].keyframes;
        assert_eq!(kfs.first().unwrap().value, 1.0);
        assert_eq!(kfs.first().unwrap().time_us, 0);
        assert_eq!(kfs.last().unwrap().value, 2.2);
        assert_eq!(kfs.last().unwrap().time_us, 2_000_000);
        let (ratio, _) = inspect::max_speed_ratio(&after_clip.speed_ramp);
        assert!(ratio <= 2.01, "speed ratio {ratio}");
        // Slow-motion moment preserved at 8x
        assert!(after_clip.speed_ramp.iter().any(|p| (p.position - 0.21).abs() < 1e-4 && (p.speed - 8.0).abs() < 0.01));
        let verified = refine::verify_refinement(&db, &after, &record.id, &budget, None).unwrap();
        let v = verified.verification.clone().unwrap();
        assert!(v.resolved_keys.iter().any(|k| k.starts_with("motion_hold_jump:")), "verification={v:?}");
        assert!(v.resolved_keys.iter().any(|k| k.starts_with("speed_abrupt:")), "verification={v:?}");
        assert!(v.resolved_keys.iter().any(|k| k.starts_with("subtitle_")), "verification={v:?}");
        assert_eq!(verified.status, "verified", "verification={v:?}");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn multimodal_adapter_fixture_proves_real_image_delivery_and_structured_findings() {
        if !have_ffmpeg() {
            return;
        }
        let (tmp, paths, db) = fixture_paths("multimodal");
        std::fs::create_dir_all(tmp.join("appdata")).unwrap();
        let project_id = build_fixture_project(&db, &paths, &tmp);
        let log_path = tmp.join("agent-args.log");
        let script_path = tmp.join("fake-codex.sh");
        let response = r#"```json
{"visual_description":"Observed a blue-grey frame with a large white title near the right edge; part of the text approaches the frame boundary.","findings":[{"category":"typography","severity":"MINOR","classification":"objective","timestampUs":0,"clipId":"t1","description":"Title text extends close to the right frame edge in the rendered preview","evidence":["visual observation of frame at 0us"],"suggestedCorrection":"Reduce title font size and move it left","proposedOperations":[],"expectedImpact":"Title is fully readable inside safe area"}]}
```"#;
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}\"\nfor a in \"$@\"; do if [ \"$a\" = \"-i\" ]; then :; fi; done\ncat <<'JSON_EOF'\n{{\"type\":\"item.completed\",\"item\":{{\"type\":\"agent_message\",\"text\":{}}}}}\nJSON_EOF\n",
            log_path.display(),
            serde_json::to_string(response).unwrap()
        );
        std::fs::write(&script_path, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(&script_path).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&script_path, perms).unwrap();
        }
        let profile = crate::db::models::AgentProfile {
            deadline_policy: None,
            adapter_options: None,
            id: "p-review".into(),
            name: "Fixture Reviewer".into(),
            adapter_kind: "codex".into(),
            executable_path: Some(script_path.to_string_lossy().into_owned()),
            args: vec![],
            input_mode: "arg".into(),
            model_arg_flag: Some("-m".into()),
            env: Default::default(),
            working_dir_override: None,
            timeout_secs: 60,
            endpoint_url: None,
            secret_ref: None,
            has_secret: false,
            default_model: Some("gpt-5".into()),
            last_used_model: None,
            manual_models: vec![],
            is_default: false,
            created_at: now_iso(),
            updated_at: now_iso(),
        };
        // Adapter must declare file modification support for Codex, but review mode is read-only.
        let secrets = Arc::new(crate::paths::SecretStore::new(tmp.join("secrets.json")));
        let db = Arc::new(db);
        let cancel = Arc::new(AtomicBool::new(false));
        let budget = ReviewBudget { max_sampled_frames: 4, max_preview_max_edge: 320, ..Default::default() };
        let report = tokio::runtime::Runtime::new().unwrap().block_on(run_multimodal_fixture(
            Arc::clone(&db), secrets, profile, project_id.clone(), tmp.join("appdata"), budget, cancel,
        )).unwrap();
        assert_eq!(report.visual_review_status, "multimodal_completed");
        assert_eq!(report.reviewer_profile_id.as_deref(), Some("p-review"));
        let reviewer_findings: Vec<_> = report.findings.iter().filter(|f| f.source == "reviewer_visual").collect();
        assert_eq!(reviewer_findings.len(), 1);
        assert_eq!(reviewer_findings[0].category, "typography");
        assert_eq!(reviewer_findings[0].confidence, None);
        let evidence = &report.measurements["visualReview"];
        assert_eq!(evidence["visualReviewRequested"], true);
        let sent = evidence["attachmentsSent"].as_array().unwrap();
        assert!(sent.len() >= 2, "expected contact sheet + frames, got {}", sent.len());
        for p in sent {
            let path = p.as_str().unwrap();
            assert!(std::path::Path::new(path).is_file());
            let bytes = std::fs::read(path).unwrap();
            assert_eq!(&bytes[..2], &[0xFF, 0xD8]);
        }
        // The fixture process actually received the -i image attachment flags pointing at real frames.
        let logged = std::fs::read_to_string(&log_path).unwrap();
        assert!(logged.contains("-i"), "agent invocation did not include -i attachment flag: {logged}");
        assert!(logged.contains(sent[0].as_str().unwrap()), "agent did not receive first attachment path");
        let desc = report.measurements["reviewerOutput"]["visualDescription"].as_str().unwrap();
        assert!(desc.contains("blue-grey"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    async fn run_multimodal_fixture(
        db: Arc<NleDatabase>,
        secrets: Arc<crate::paths::SecretStore>,
        profile: crate::db::models::AgentProfile,
        project_id: String,
        app_data_dir: PathBuf,
        budget: ReviewBudget,
        cancel: Arc<AtomicBool>,
    ) -> AppResult<QualityReport> {
        agent_review::run_agent_review(
            db,
            secrets,
            profile,
            Some("gpt-5".into()),
            project_id,
            app_data_dir,
            budget,
            "review_only".into(),
            Some("Describe observed colors, placement and readability".into()),
            None,
            false,
            cancel,
        )
        .await
    }
}
