//! Revision checkpoints, validated refinement plans, verification, revert/accept and
//! before/after comparison. All timeline mutations go through the existing Editor
//! Transaction API; refinements are stored as lightweight JSON metadata next to project data.
use super::inspect;
use super::observe;
use super::{
    check_cancel, make_project_id, new_id, now_iso, project_or_not_found, Finding,
    ImprovementCheck, Observation, QualityReport, RefinementPlan, RefinementRecord, ReviewBudget,
    Severity, VerificationSummary, REVIEW_REPORT_SCHEMA_VERSION,
};
use crate::error::{AppError, AppResult};
use crate::video_editor::storage::NleDatabase;
use crate::video_editor::transactions::{
    commit_transaction, preview_transaction, EditorTransaction, TransactionPreview,
    TX_SCHEMA_VERSION,
};
use crate::video_editor::types::{NleMediaAsset, NlePermissionPolicy, NleProject};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

const ALLOWED_REFINEMENT_OPS: &[&str] = &[
    "update_text",
    "update_subtitle",
    "set_transform",
    "update_mask",
    "update_effect",
    "set_color_grading",
    "update_keyframe",
    "set_speed_curve",
    "set_volume",
    "normalize_audio",
    "set_fade",
    "set_pan",
    "update_effect",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportSummary {
    pub report_id: String,
    pub project_id: String,
    pub timeline_revision: i64,
    pub created_at: String,
    pub mode: String,
    pub visual_review_status: String,
    pub status: String,
    pub total_findings: usize,
    pub critical: usize,
    pub major: usize,
    pub minor: usize,
    pub suggestion: usize,
    pub visual_review_completed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanValidationResult {
    pub plan_id: String,
    pub project_id: String,
    pub valid: bool,
    pub stale: bool,
    pub status: String,
    pub current_revision: i64,
    pub plan_base_revision: i64,
    pub preview: Option<TransactionPreview>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefinementOutcome {
    pub project_id: String,
    pub mode: String,
    pub iterations: u32,
    pub report_ids: Vec<String>,
    pub refinements: Vec<RefinementRecord>,
    pub stopped_reason: String,
    pub final_revision: i64,
    pub final_report_id: Option<String>,
    pub cancelled: bool,
}

fn review_dir(db: &NleDatabase, project_id: &str) -> AppResult<PathBuf> {
    let base = db.paths.project_dir(project_id)?.join("review");
    for sub in ["reports", "plans", "refinements"] {
        fs::create_dir_all(base.join(sub))?;
    }
    Ok(base)
}

fn report_path(db: &NleDatabase, project_id: &str, report_id: &str) -> AppResult<PathBuf> {
    if !report_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err(AppError::InvalidPath("Invalid report id".into()));
    }
    Ok(review_dir(db, project_id)?.join("reports").join(format!("{report_id}.json")))
}

pub fn save_report(db: &NleDatabase, project: &NleProject, report: &QualityReport) -> AppResult<()> {
    if report.project_id != project.id {
        return Err(AppError::PermissionDenied(
            "Report project does not match the active project".into(),
        ));
    }
    super::save_json_artifact(
        &report_path(db, &project.id, &report.report_id)?,
        &serde_json::to_value(report)?,
    )
}

pub fn load_report(db: &NleDatabase, project: &NleProject, report_id: &str) -> AppResult<QualityReport> {
    let path = report_path(db, &project.id, report_id)?;
    let raw = fs::read_to_string(&path)
        .map_err(|_| AppError::NotFound(format!("Review report '{report_id}' not found")))?;
    let report: QualityReport = serde_json::from_str(&raw)?;
    if report.project_id != project.id {
        return Err(AppError::PermissionDenied(
            "Report belongs to a different project".into(),
        ));
    }
    Ok(report)
}

fn sorted_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("json"))
        .map(|e| {
            let mtime = e
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            (mtime, e.path())
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    files.into_iter().map(|(_, p)| p).collect()
}

pub fn latest_report(db: &NleDatabase, project: &NleProject) -> AppResult<Option<QualityReport>> {
    let dir = review_dir(db, &project.id)?.join("reports");
    for path in sorted_files(&dir) {
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(report) = serde_json::from_str::<QualityReport>(&raw) {
                if report.project_id == project.id {
                    return Ok(Some(report));
                }
            }
        }
    }
    Ok(None)
}

pub fn list_reports(db: &NleDatabase, project: &NleProject) -> AppResult<Vec<ReportSummary>> {
    let dir = review_dir(db, &project.id)?.join("reports");
    let mut out = Vec::new();
    for path in sorted_files(&dir) {
        let Ok(raw) = fs::read_to_string(&path) else { continue };
        let Ok(report) = serde_json::from_str::<QualityReport>(&raw) else { continue };
        if report.project_id != project.id {
            continue;
        }
        let count = |sev: Severity| report.findings.iter().filter(|f| f.severity == sev).count();
        out.push(ReportSummary {
            report_id: report.report_id,
            project_id: report.project_id,
            timeline_revision: report.timeline_revision,
            created_at: report.created_at,
            mode: report.mode,
            visual_review_status: report.visual_review_status.clone(),
            status: report.status,
            total_findings: report.findings.len(),
            critical: count(Severity::Critical),
            major: count(Severity::Major),
            minor: count(Severity::Minor),
            suggestion: count(Severity::Suggestion),
            visual_review_completed: report.visual_review_status == "multimodal_completed",
        });
    }
    Ok(out)
}

/// Assembles a validated report from reviewer-supplied findings (used by multimodal agents).
pub fn create_external_report(
    db: &NleDatabase,
    project: &NleProject,
    args: &Value,
) -> AppResult<QualityReport> {
    let raw_findings = args
        .get("findings")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let base_report = match args.get("report_id").and_then(|v| v.as_str()) {
        Some(rid) => Some(load_report(db, project, rid)?),
        None => latest_report(db, project)?,
    };
    let current_revision = project.revision;
    let mut report = match base_report {
        Some(r) if r.timeline_revision == current_revision => r,
        _ => QualityReport {
            report_id: new_id("report"),
            schema_version: REVIEW_REPORT_SCHEMA_VERSION.into(),
            project_id: project.id.clone(),
            timeline_revision: current_revision,
            created_at: now_iso(),
            mode: "review_only".into(),
            visual_review_status: "multimodal_completed".into(),
            reviewer_profile_id: None,
            reviewer_model_id: None,
            observations: Vec::new(),
            findings: Vec::new(),
            measurements: json!({}),
            limitations: vec![
                "Report assembled from reviewer-supplied structured findings; objective measurements were not re-run.".into(),
            ],
            heuristic_ratings: None,
            budget: ReviewBudget::default(),
            resource_usage: Default::default(),
            status: "complete".into(),
        },
    };
    let mut added = 0usize;
    for raw in raw_findings {
        let Some(category) = raw.get("category").and_then(|v| v.as_str()) else { continue };
        let Some(description) = raw.get("description").and_then(|v| v.as_str()) else { continue };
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
            Some("objective") if !evidence.is_empty() => "objective",
            Some("subjective") => "subjective",
            _ => "heuristic",
        };
        let proposed_operations: Vec<Value> = raw
            .get("proposedOperations")
            .or_else(|| raw.get("proposed_operations"))
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let finding = Finding {
            id: raw.get("id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| new_id("find")),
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
            keyframe_id: raw.get("keyframeId").and_then(|v| v.as_str()).map(str::to_string),
            effect_id: raw.get("effectId").and_then(|v| v.as_str()).map(str::to_string),
            observation_ids: raw
                .get("observationIds")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                .unwrap_or_default(),
            description: description.to_string(),
            evidence,
            suggested_correction: raw.get("suggestedCorrection").and_then(|v| v.as_str()).map(str::to_string),
            proposed_operations,
            expected_impact: raw.get("expectedImpact").and_then(|v| v.as_str()).map(str::to_string),
            required_capabilities: raw
                .get("requiredCapabilities")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                .unwrap_or_default(),
            status: "open".into(),
            source: "reviewer_visual".into(),
        };
        if !report.findings.iter().any(|f| f.id == finding.id) {
            report.findings.push(finding);
            added += 1;
        }
    }
    if let Some(status) = args.get("visual_review_status").and_then(|v| v.as_str()) {
        report.visual_review_status = status.to_string();
    }
    if let Some(mode) = args.get("mode").and_then(|v| v.as_str()) {
        report.mode = mode.to_string();
    }
    if let Some(model) = args.get("reviewer_model_id").and_then(|v| v.as_str()) {
        report.reviewer_model_id = Some(model.to_string());
    }
    if let Some(profile) = args.get("reviewer_profile_id").and_then(|v| v.as_str()) {
        report.reviewer_profile_id = Some(profile.to_string());
    }
    if added > 0 && report.visual_review_status == "technical_only" {
        report.visual_review_status = "multimodal_completed".into();
    }
    report.resource_usage.agent_requests = report.resource_usage.agent_requests.saturating_add(1);
    report.status = "complete".into();
    report.created_at = now_iso();
    save_report(db, project, &report)?;
    Ok(report)
}

fn plan_path(db: &NleDatabase, project_id: &str, plan_id: &str) -> AppResult<PathBuf> {
    if !plan_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err(AppError::InvalidPath("Invalid plan id".into()));
    }
    Ok(review_dir(db, project_id)?.join("plans").join(format!("{plan_id}.json")))
}

fn save_plan(db: &NleDatabase, plan: &RefinementPlan) -> AppResult<()> {
    super::save_json_artifact(
        &plan_path(db, &plan.project_id, &plan.plan_id)?,
        &serde_json::to_value(plan)?,
    )
}

fn load_plan(db: &NleDatabase, project: &NleProject, plan_id: &str) -> AppResult<RefinementPlan> {
    let path = plan_path(db, &project.id, plan_id)?;
    let raw = fs::read_to_string(&path)
        .map_err(|_| AppError::NotFound(format!("Refinement plan '{plan_id}' not found")))?;
    let plan: RefinementPlan = serde_json::from_str(&raw)?;
    if plan.project_id != project.id {
        return Err(AppError::PermissionDenied("Plan belongs to a different project".into()));
    }
    Ok(plan)
}

fn refinement_path(db: &NleDatabase, project_id: &str, id: &str) -> AppResult<PathBuf> {
    if !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err(AppError::InvalidPath("Invalid refinement id".into()));
    }
    Ok(review_dir(db, project_id)?.join("refinements").join(format!("{id}.json")))
}

fn save_refinement(db: &NleDatabase, record: &RefinementRecord) -> AppResult<()> {
    super::save_json_artifact(
        &refinement_path(db, &record.project_id, &record.id)?,
        &serde_json::to_value(record)?,
    )
}

fn load_refinement(db: &NleDatabase, project: &NleProject, id: &str) -> AppResult<RefinementRecord> {
    let path = refinement_path(db, &project.id, id)?;
    let raw = fs::read_to_string(&path)
        .map_err(|_| AppError::NotFound(format!("Refinement '{id}' not found")))?;
    let record: RefinementRecord = serde_json::from_str(&raw)?;
    if record.project_id != project.id {
        return Err(AppError::PermissionDenied("Refinement belongs to a different project".into()));
    }
    Ok(record)
}

pub fn list_refinements(db: &NleDatabase, project: &NleProject) -> AppResult<Vec<RefinementRecord>> {
    let dir = review_dir(db, &project.id)?.join("refinements");
    let mut out = Vec::new();
    for path in sorted_files(&dir) {
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(rec) = serde_json::from_str::<RefinementRecord>(&raw) {
                if rec.project_id == project.id {
                    out.push(rec);
                }
            }
        }
    }
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(out)
}

fn ops_signature(ops: &[Value]) -> String {
    let canonical = serde_json::to_string(ops).unwrap_or_default();
    observe::sha256_hex(canonical.as_bytes())
}

fn op_type(op: &Value) -> &str {
    op.get("type").and_then(|v| v.as_str()).unwrap_or("")
}

fn op_clip(op: &Value) -> &str {
    op.get("clip_id").and_then(|v| v.as_str()).unwrap_or("")
}

/// Returns (identity, parameter) pairs for conflict detection between operations.
fn op_identity_keys(op: &Value) -> Vec<(String, String)> {
    let ty = op_type(op);
    let clip = op_clip(op);
    let mut keys = Vec::new();
    if let Some(obj) = op.as_object() {
        for (k, v) in obj {
            let identity_value = match k.as_str() {
                "type" | "clip_id" | "clipId" | "output_ref" | "outputRef" => false,
                // identifying fields rather than values
                "mask_id" | "effect_instance_id" | "keyframe_id" | "cue_id" | "property" => true,
                _ => false,
            };
            let id = if identity_value {
                format!("{ty}:{clip}:{k}={}", v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()))
            } else {
                format!("{ty}:{clip}:{k}")
            };
            keys.push((id, v.to_string()));
        }
    }
    if keys.is_empty() {
        keys.push((format!("{ty}:{clip}"), String::new()));
    }
    // Only the field-level keys are conflict candidates; identifying fields are scoped into the id.
    keys.retain(|(id, _)| {
        let suffix = id.rsplit(':').next().unwrap_or("");
        !suffix.contains('=')
    });
    keys
}

fn metric_at(report: &QualityReport, path: &[&str]) -> Option<f64> {
    let mut cur = &report.measurements;
    for p in path {
        cur = cur.get(*p)?;
    }
    cur.as_f64()
}

fn check_decrease(name: &str, before: &QualityReport, after: &QualityReport, path: &[&str]) -> Option<ImprovementCheck> {
    let b = metric_at(before, path)?;
    let a = metric_at(after, path)?;
    Some(ImprovementCheck {
        name: name.into(),
        before: json!(b),
        after: json!(a),
        improved: a < b - 1e-9,
        note: format!("{} measured before/after (lower is better)", path.join(".")),
    })
}


fn build_improvement_checks(targeted_keys: &[String], before: &QualityReport, after: &QualityReport) -> Vec<ImprovementCheck> {
    let mut checks: Vec<ImprovementCheck> = Vec::new();
    let mut seen: std::collections::BTreeSet<String> = Default::default();
    for key in targeted_keys {
        let base = key.split(':').next().unwrap_or(key);
        let mut push = |c: Option<ImprovementCheck>| {
            if let Some(c) = c {
                if seen.insert(c.name.clone()) {
                    checks.push(c);
                }
            }
        };
        match base {
            "text_safe_area" => push(check_decrease("text_safe_area_violations", before, after, &["timeline", "textSafeAreaViolations"])),
            "mask_feather" => push(check_decrease("mask_harsh_edges", before, after, &["timeline", "maskHarshEdges"])),
            "mask_bounds" => push(check_decrease("mask_harsh_edges", before, after, &["timeline", "maskHarshEdges"])),
            "effect_intensity" => push(check_decrease("effect_extreme_count", before, after, &["timeline", "effectExtremeCount"])),
            "color_excessive" => {
                push(check_decrease("color_extreme_count", before, after, &["timeline", "colorExtremeCount"]));
                if key.ends_with(":saturation") {
                    push(check_decrease("mean_saturation", before, after, &["visual", "meanSaturation"]));
                }
                if key.ends_with(":exposure") {
                    push(check_decrease("highlight_clip_ratio", before, after, &["visual", "highlightClipRatio"]));
                }
            }
            "motion_hold_jump" | "motion_fast_segment" => {
                push(check_decrease("keyframe_max_step_per_frame", before, after, &["motion", "keyframeMaxStepPerFrame"]));
            }
            "speed_abrupt" => push(check_decrease("speed_max_ratio", before, after, &["motion", "speedMaxRatio"])),
            "audio_clipping" => {
                push(check_decrease("audio_clipped_sample_ratio", before, after, &["audio", "clippedSampleRatio"]));
                push(check_decrease("audio_peak_linear", before, after, &["audio", "peak"]));
            }
            "audio_loudness" => {
                if let (Some(b), Some(a)) = (
                    metric_at(before, &["audio", "integratedLufs"]),
                    metric_at(after, &["audio", "integratedLufs"]),
                ) {
                    let improved = (a - (-14.0)).abs() < (b - (-14.0)).abs() - 1e-9;
                    if seen.insert("integrated_lufs_distance_to_-14".into()) {
                        checks.push(ImprovementCheck {
                            name: "integrated_lufs_distance_to_-14".into(),
                            before: json!(b),
                            after: json!(a),
                            improved,
                            note: "Distance of integrated loudness to -14 LUFS (smaller is better)".into(),
                        });
                    }
                }
            }
            "audio_envelope" => {
                push(check_decrease("max_rms_jump", before, after, &["audio", "maxRmsJump"]));
                push(check_decrease("audio_trailing_rms", before, after, &["audio", "trailingRms"]));
            }
            "subtitle_timing" | "subtitle_overlap" | "subtitle_long" | "subtitle_font_size" | "subtitle_empty" => {
                push(check_decrease("subtitle_issues", before, after, &["timeline", "subtitleIssues"]));
            }
            "rendered_saturation" => push(check_decrease("mean_saturation", before, after, &["visual", "meanSaturation"])),
            "rendered_highlight_clipping" => push(check_decrease("highlight_clip_ratio", before, after, &["visual", "highlightClipRatio"])),
            _ => {}
        }
    }
    checks
}

/// Builds a minimal validated EditorTransaction plan for objective findings with proposed ops.
pub fn create_refinement_plan(
    db: &NleDatabase,
    project: &NleProject,
    report_id: Option<&str>,
    finding_ids: Option<Vec<String>>,
    _budget: Option<&ReviewBudget>,
) -> AppResult<RefinementPlan> {
    let fresh = db
        .get_project(&project.id)?
        .ok_or_else(|| AppError::NotFound("Project not found".into()))?;
    let report = match report_id {
        Some(id) => load_report(db, &fresh, id)?,
        None => latest_report(db, &fresh)?
            .ok_or_else(|| AppError::NotFound("No quality report found; run a review first".into()))?,
    };
    if report.timeline_revision != fresh.revision {
        return Err(AppError::Conflict(format!(
            "REVISION_CONFLICT: report targets revision {} but project is at revision {}. Re-run review before planning.",
            report.timeline_revision, fresh.revision
        )));
    }
    let mut candidates: Vec<&Finding> = report
        .findings
        .iter()
        .filter(|f| f.status == "open" && !f.proposed_operations.is_empty() && f.classification == "objective")
        .filter(|f| {
            finding_ids
                .as_ref()
                .is_none_or(|ids| ids.iter().any(|id| id == &f.id || f.key.as_deref() == Some(id.as_str())))
        })
        .collect();
    candidates.sort_by_key(|f| (f.severity.rank(), f.timestamp_us.unwrap_or(0)));
    if candidates.is_empty() {
        return Err(AppError::Validation(
            "No objective findings with proposed corrective operations are available for this report".into(),
        ));
    }
    let mut ops: Vec<Value> = Vec::new();
    let mut targeted_ids = Vec::new();
    let mut targeted_keys = Vec::new();
    let mut expected: Vec<String> = Vec::new();
    let mut skipped_ops: Vec<String> = Vec::new();
    // Conflict map: identity -> serialized value already chosen
    let mut chosen: std::collections::BTreeMap<String, String> = Default::default();
    for f in candidates {
        let mut used_any = false;
        for op in &f.proposed_operations {
            let ty = op_type(op);
            if !ALLOWED_REFINEMENT_OPS.contains(&ty) {
                skipped_ops.push(format!("{} (op '{}' is not an authorized refinement operation)", f.id, ty));
                continue;
            }
            let keys = op_identity_keys(op);
            let mut conflict = false;
            for (id, value) in &keys {
                if let Some(prev) = chosen.get(id) {
                    if prev != value {
                        conflict = true;
                        break;
                    }
                }
            }
            if conflict {
                skipped_ops.push(format!("{} (conflicting parameter for the same target)", f.id));
                continue;
            }
            let serialized = serde_json::to_string(op)?;
            if !ops.iter().any(|existing| serde_json::to_string(existing).ok().as_deref() == Some(serialized.as_str())) {
                for (id, value) in keys {
                    chosen.entry(id).or_insert(value);
                }
                ops.push(op.clone());
            }
            used_any = true;
        }
        if used_any {
            targeted_ids.push(f.id.clone());
            targeted_keys.push(f.key.clone().unwrap_or_else(|| format!("id:{}", f.id)));
            if let Some(impact) = &f.expected_impact {
                expected.push(impact.clone());
            }
        }
    }
    if ops.is_empty() || targeted_ids.is_empty() {
        return Err(AppError::Validation(format!(
            "No authorized refinement operations could be built from the selected findings. {}",
            skipped_ops.join("; ")
        )));
    }
    let signature = ops_signature(&ops);
    for rec in list_refinements(db, &fresh)? {
        if rec.operations_signature == signature
            && matches!(rec.status.as_str(), "verified" | "partial" | "no_improvement" | "accepted" | "reverted" | "applied")
        {
            return Err(AppError::Conflict(format!(
                "OSCILLATION_GUARD: an identical refinement transaction was already applied (refinement {}). Stopping to prevent correction loops.",
                rec.id
            )));
        }
    }
    let tx = EditorTransaction {
        schema_version: TX_SCHEMA_VERSION.into(),
        project_id: fresh.id.clone(),
        base_revision: fresh.revision,
        description: format!(
            "AI review refinement: resolve {} finding(s)",
            targeted_ids.len()
        ),
        idempotency_key: Some(uuid::Uuid::new_v4().to_string()),
        operations: ops,
    };
    let preview = preview_transaction(db, &tx, NlePermissionPolicy::AllowRoutine)?;
    let plan = RefinementPlan {
        plan_id: new_id("plan"),
        project_id: fresh.id.clone(),
        base_revision: fresh.revision,
        report_id: report.report_id.clone(),
        description: tx.description.clone(),
        targeted_finding_ids: targeted_ids,
        targeted_finding_keys: targeted_keys,
        transaction: tx,
        status: if preview.valid { "validated".into() } else { "invalid".into() },
        validation: preview,
        expected_impact: expected.join("; "),
        created_at: now_iso(),
    };
    save_plan(db, &plan)?;
    Ok(plan)
}

pub fn validate_plan(db: &NleDatabase, project: &NleProject, plan_id: &str) -> AppResult<PlanValidationResult> {
    let fresh = db
        .get_project(&project.id)?
        .ok_or_else(|| AppError::NotFound("Project not found".into()))?;
    let plan = load_plan(db, &fresh, plan_id)?;
    if plan.base_revision != fresh.revision {
        return Ok(PlanValidationResult {
            plan_id: plan.plan_id,
            project_id: fresh.id,
            valid: false,
            stale: true,
            status: "stale".into(),
            current_revision: fresh.revision,
            plan_base_revision: plan.base_revision,
            preview: None,
            errors: vec![format!(
                "REVISION_CONFLICT: plan base_revision {} does not match current project revision {}",
                plan.base_revision, fresh.revision
            )],
        });
    }
    for op in &plan.transaction.operations {
        if !ALLOWED_REFINEMENT_OPS.contains(&op_type(op)) {
            return Ok(PlanValidationResult {
                plan_id: plan.plan_id,
                project_id: fresh.id,
                valid: false,
                stale: false,
                status: "invalid".into(),
                current_revision: fresh.revision,
                plan_base_revision: plan.base_revision,
                preview: None,
                errors: vec![format!("Operation type '{}' is not authorized for automated refinement", op_type(op))],
            });
        }
    }
    let preview = preview_transaction(db, &plan.transaction, NlePermissionPolicy::AllowRoutine)?;
    Ok(PlanValidationResult {
        plan_id: plan.plan_id,
        project_id: fresh.id,
        valid: preview.valid,
        stale: false,
        status: if preview.valid { "validated".into() } else { "invalid".into() },
        current_revision: fresh.revision,
        plan_base_revision: plan.base_revision,
        errors: preview.errors.clone(),
        preview: Some(preview),
    })
}

fn mode_allows_apply(mode: &str, confirmed: bool) -> AppResult<()> {
    match mode {
        "review_only" | "suggest_fixes" => Err(AppError::PermissionDenied(format!(
            "Mode '{mode}' does not permit timeline edits; switch to auto_fix_technical, manual_approval or autonomous_refinement"
        ))),
        "manual_approval" => {
            if confirmed {
                Ok(())
            } else {
                Err(AppError::PermissionDenied(
                    "Manual approval mode requires explicit confirmation before applying".into(),
                ))
            }
        }
        "auto_fix_technical" | "autonomous_refinement" => Ok(()),
        other => Err(AppError::Validation(format!("Unknown review mode '{other}'"))),
    }
}

pub fn apply_plan(
    db: &NleDatabase,
    project: &NleProject,
    plan_id: &str,
    mode: &str,
    confirmed: bool,
    automatic: bool,
) -> AppResult<RefinementRecord> {
    mode_allows_apply(mode, confirmed)?;
    let fresh = db
        .get_project(&project.id)?
        .ok_or_else(|| AppError::NotFound("Project not found".into()))?;
    let mut plan = load_plan(db, &fresh, plan_id)?;
    if plan.base_revision != fresh.revision {
        plan.status = "stale".into();
        let _ = save_plan(db, &plan);
        return Err(AppError::Conflict(format!(
            "REVISION_CONFLICT: plan base_revision {} does not match current project revision {}",
            plan.base_revision, fresh.revision
        )));
    }
    if plan.status == "applied" {
        return Err(AppError::Validation("Refinement plan was already applied".into()));
    }
    for op in &plan.transaction.operations {
        if !ALLOWED_REFINEMENT_OPS.contains(&op_type(op)) {
            return Err(AppError::PermissionDenied(format!(
                "Operation '{}' is not authorized for refinement", op_type(op)
            )));
        }
    }
    let signature = ops_signature(&plan.transaction.operations);
    for rec in list_refinements(db, &fresh)? {
        if rec.operations_signature == signature && rec.status != "reverted" {
            return Err(AppError::Conflict(
                "OSCILLATION_GUARD: identical refinement already exists".into(),
            ));
        }
    }
    let validation = preview_transaction(db, &plan.transaction, NlePermissionPolicy::AllowRoutine)?;
    if !validation.valid {
        plan.status = "invalid".into();
        plan.validation = validation.clone();
        let _ = save_plan(db, &plan);
        return Err(AppError::Validation(format!(
            "Refinement plan failed validation: {}",
            validation.errors.join("; ")
        )));
    }
    let checkpoint = db.create_checkpoint(
        &fresh.id,
        &format!("Before review refinement {}", plan.plan_id.chars().take(16).collect::<String>()),
        "review_pre_refine",
    )?;
    let record_id = new_id("refine");
    let now = now_iso();
    let mut record = RefinementRecord {
        id: record_id.clone(),
        project_id: fresh.id.clone(),
        base_revision: fresh.revision,
        result_revision: None,
        base_checkpoint_id: Some(checkpoint.id.clone()),
        plan_id: plan.plan_id.clone(),
        report_id: plan.report_id.clone(),
        targeted_finding_ids: plan.targeted_finding_ids.clone(),
        applied_operations: plan.transaction.operations.clone(),
        before_report_id: Some(plan.report_id.clone()),
        after_report_id: None,
        before_frame_observation_id: None,
        after_frame_observation_id: None,
        before_frame_observation: None,
        after_frame_observation: None,
        verification: None,
        status: "failed".into(),
        error: None,
        created_at: now.clone(),
        updated_at: now,
        accepted_at: None,
        reverted_at: None,
        reverted_revision: None,
        automatic,
        operations_signature: signature,
    };
    match commit_transaction(db, &plan.transaction, NlePermissionPolicy::AllowRoutine, false) {
        Ok(result) => {
            record.result_revision = Some(result.project.revision);
            record.status = "applied".into();
            plan.status = "applied".into();
            let _ = save_plan(db, &plan);
            save_refinement(db, &record)?;
            Ok(record)
        }
        Err(e) => {
            record.error = Some(e.to_string());
            let _ = save_refinement(db, &record);
            Err(e)
        }
    }
}

fn finding_keys(report: &QualityReport) -> std::collections::BTreeSet<String> {
    report
        .findings
        .iter()
        .filter(|f| f.status == "open")
        .filter_map(|f| f.key.clone().or_else(|| Some(format!("id:{}", f.id))))
        .collect()
}

pub fn verify_refinement(
    db: &NleDatabase,
    project: &NleProject,
    refinement_id: &str,
    budget: &ReviewBudget,
    cancel: Option<&AtomicBool>,
) -> AppResult<RefinementRecord> {
    check_cancel(cancel)?;
    let fresh = db
        .get_project(&project.id)?
        .ok_or_else(|| AppError::NotFound("Project not found".into()))?;
    let mut record = load_refinement(db, &fresh, refinement_id)?;
    if record.status == "reverted" {
        return Err(AppError::Validation("Refinement has already been reverted".into()));
    }
    let Some(result_revision) = record.result_revision else {
        return Err(AppError::Validation("Refinement was never applied".into()));
    };
    if result_revision != fresh.revision {
        return Err(AppError::Conflict(format!(
            "REVISION_CONFLICT: refinement produced revision {result_revision} but project is at revision {}. Cannot verify stale state.",
            fresh.revision
        )));
    }
    let before_report = load_report(db, &fresh, record.before_report_id.as_deref().unwrap_or(&record.report_id))?;
    let after = inspect::run_technical_review(db, &fresh.id, budget, cancel, Some("verify_refinement"))?;
    let after_keys = finding_keys(&after);
    let before_keys = finding_keys(&before_report);
    let targeted_keys: Vec<String> = before_report
        .findings
        .iter()
        .filter(|f| record.targeted_finding_ids.iter().any(|id| id == &f.id))
        .map(|f| f.key.clone().unwrap_or_else(|| format!("id:{}", f.id)))
        .collect();
    let resolved_keys: Vec<String> = targeted_keys.iter().filter(|k| !after_keys.contains(*k)).cloned().collect();
    let remaining_keys: Vec<String> = targeted_keys.iter().filter(|k| after_keys.contains(*k)).cloned().collect();
    let new_finding_ids: Vec<String> = after
        .findings
        .iter()
        .filter(|f| f.status == "open")
        .filter(|f| matches!(f.severity, Severity::Critical | Severity::Major))
        .filter(|f| {
            let k = f.key.clone().unwrap_or_else(|| format!("id:{}", f.id));
            !before_keys.contains(&k)
        })
        .map(|f| f.id.clone())
        .collect();
    let mut checks = build_improvement_checks(&targeted_keys, &before_report, &after);
    let improvement_detected = !resolved_keys.is_empty() || checks.iter().any(|c| c.improved);
    let objective_verified = !targeted_keys.is_empty()
        && resolved_keys.len() == targeted_keys.len()
        && new_finding_ids.is_empty();

    // Before/after frame evidence at a representative targeted timestamp
    let rep_time = before_report
        .findings
        .iter()
        .filter(|f| record.targeted_finding_ids.iter().any(|id| id == &f.id))
        .filter_map(|f| f.timestamp_us)
        .find(|t| *t >= 0)
        .unwrap_or_else(|| {
            let before_preview = observe::find_cached_preview_for_revision(db, &fresh.id, record.base_revision);
            before_preview.map(|p| p.duration_us / 2).unwrap_or(0)
        });
    let assets = db.list_assets(&fresh.id).unwrap_or_default();
    let before_obs = observe::find_cached_preview_for_revision(db, &fresh.id, record.base_revision)
        .and_then(|p| observe::frame_from_preview(&fresh.id, record.base_revision, &p, rep_time).ok())
        .or_else(|| {
            before_report
                .observations
                .iter()
                .filter(|o| o.media_kind == "frame")
                .min_by_key(|o| (o.timestamp_us - rep_time).abs())
                .cloned()
        });
    let after_obs = observe::ensure_preview(db, &fresh, &assets, budget, cancel)
        .ok()
        .and_then(|p| observe::frame_from_preview(&fresh.id, fresh.revision, &p, rep_time).ok());
    if let (Some(b), Some(a)) = (&before_obs, &after_obs) {
        if let Ok(cmp) = inspect::compare_frames(b, a, None, None) {
            checks.push(ImprovementCheck {
                name: "rendered_pixels_changed".into(),
                before: json!(0.0),
                after: json!(cmp.mean_absolute_pixel_diff),
                improved: cmp.mean_absolute_pixel_diff > 0.5,
                note: format!(
                    "Mean absolute pixel difference {:.2}/255 at {:.2}s (changed pixels ratio {:.3}); confirms the rendered result changed, not aesthetic quality",
                    cmp.mean_absolute_pixel_diff,
                    rep_time as f64 / 1_000_000.0,
                    cmp.changed_pixel_ratio
                ),
            });
        }
    }
    let notes = vec![
        "Verification compares objective findings and measurements before/after the real timeline revision; it does not prove subjective beauty.".into(),
        format!("Targeted keys resolved {}/{}; new critical/major findings {}.", resolved_keys.len(), targeted_keys.len(), new_finding_ids.len()),
    ];
    let verification = VerificationSummary {
        targeted_finding_ids: record.targeted_finding_ids.clone(),
        targeted_finding_keys: targeted_keys,
        resolved_keys,
        remaining_keys,
        new_finding_ids,
        improvement_checks: checks,
        objective_verified,
        improvement_detected,
        notes,
    };
    record.verification = Some(verification.clone());
    record.after_report_id = Some(after.report_id.clone());
    record.before_frame_observation_id = before_obs.as_ref().map(|o| o.id.clone());
    record.after_frame_observation_id = after_obs.as_ref().map(|o| o.id.clone());
    record.before_frame_observation = before_obs.clone();
    record.after_frame_observation = after_obs.clone();
    record.status = if verification.objective_verified {
        "verified".into()
    } else if verification.improvement_detected {
        "partial".into()
    } else {
        "no_improvement".into()
    };
    record.updated_at = now_iso();
    save_refinement(db, &record)?;
    Ok(record)
}

pub fn revert_refinement(db: &NleDatabase, project: &NleProject, refinement_id: &str) -> AppResult<RefinementRecord> {
    let fresh = db
        .get_project(&project.id)?
        .ok_or_else(|| AppError::NotFound("Project not found".into()))?;
    let mut record = load_refinement(db, &fresh, refinement_id)?;
    if record.status == "reverted" {
        return Err(AppError::Validation("Refinement is already reverted".into()));
    }
    let Some(cp) = record.base_checkpoint_id.clone() else {
        return Err(AppError::Validation("Refinement has no base checkpoint".into()));
    };
    if let Some(result_rev) = record.result_revision {
        if result_rev != fresh.revision {
            return Err(AppError::Conflict(format!(
                "REVISION_CONFLICT: project is at revision {} but refinement produced revision {result_rev}. Newer edits exist; refusing to overwrite them.",
                fresh.revision
            )));
        }
    }
    let restored = db.restore_checkpoint(&fresh.id, &cp)?;
    record.status = "reverted".into();
    record.reverted_at = Some(now_iso());
    record.updated_at = now_iso();
    record.reverted_revision = Some(restored.revision);
    save_refinement(db, &record)?;
    Ok(record)
}

pub fn accept_revision(db: &NleDatabase, project: &NleProject, refinement_id: &str) -> AppResult<RefinementRecord> {
    let fresh = db
        .get_project(&project.id)?
        .ok_or_else(|| AppError::NotFound("Project not found".into()))?;
    let mut record = load_refinement(db, &fresh, refinement_id)?;
    if record.status == "accepted" {
        return Ok(record);
    }
    if record.status == "reverted" {
        return Err(AppError::Validation("Cannot accept a reverted refinement".into()));
    }
    if matches!(record.status.as_str(), "no_improvement" | "failed" | "applied") {
        return Err(AppError::Validation(format!(
            "Cannot accept refinement in status '{}'; verify measurable improvement first",
            record.status
        )));
    }
    if let Some(result_rev) = record.result_revision {
        if result_rev != fresh.revision {
            return Err(AppError::Conflict(format!(
                "REVISION_CONFLICT: project revision changed to {} (refinement revision {result_rev})",
                fresh.revision
            )));
        }
    }
    record.status = "accepted".into();
    record.accepted_at = Some(now_iso());
    record.updated_at = now_iso();
    save_refinement(db, &record)?;
    Ok(record)
}

/// Runs one review -> plan -> apply -> verify pass and optionally accepts verified objective fixes.
pub fn run_refinement_controller(
    db: &NleDatabase,
    project_id: &str,
    mode: &str,
    confirmed: bool,
    budget: &ReviewBudget,
    cancel: Option<&AtomicBool>,
) -> AppResult<RefinementOutcome> {
    let started = Instant::now();
    if !matches!(
        mode,
        "review_only" | "suggest_fixes" | "auto_fix_technical" | "autonomous_refinement" | "manual_approval"
    ) {
        return Err(AppError::Validation(format!("Unknown review mode '{mode}'")));
    }
    let mut report_ids = Vec::new();
    let mut refinements = Vec::new();
    let mut iterations = 0u32;
    let mut stopped_reason = "completed".to_string();
    let mut cancelled = false;
    let mut final_report_id: Option<String> = None;
    let max_passes = if mode == "review_only" || mode == "suggest_fixes" {
        1
    } else {
        budget.max_iterations.clamp(1, 6)
    };
    for pass in 0..max_passes {
        if check_cancel(cancel).is_err() {
            cancelled = true;
            stopped_reason = "cancelled".into();
            break;
        }
        if started.elapsed().as_millis() as u64 > budget.max_runtime_ms {
            stopped_reason = "budget_runtime_exhausted".into();
            break;
        }
        iterations += 1;
        let report = inspect::run_technical_review(db, project_id, budget, cancel, Some(mode))?;
        report_ids.push(report.report_id.clone());
        final_report_id = Some(report.report_id.clone());
        if mode == "review_only" {
            stopped_reason = "review_only_complete".into();
            break;
        }
        let fresh = project_or_not_found(db, project_id)?;
        let plan = match create_refinement_plan(db, &fresh, Some(&report.report_id), None, Some(budget)) {
            Ok(p) => p,
            Err(AppError::Conflict(msg)) if msg.starts_with("OSCILLATION_GUARD") => {
                stopped_reason = "oscillation_guard".into();
                break;
            }
            Err(AppError::Validation(_)) => {
                stopped_reason = if pass == 0 { "no_actionable_findings" } else { "targeted_findings_resolved_or_no_plan" }.into();
                break;
            }
            Err(e) => return Err(e),
        };
        if !plan.validation.valid {
            stopped_reason = format!("plan_invalid: {}", plan.validation.errors.join("; "));
            break;
        }
        if mode == "suggest_fixes" || mode == "manual_approval" {
            stopped_reason = if mode == "suggest_fixes" {
                format!("plan_ready:{}", plan.plan_id)
            } else {
                format!("awaiting_manual_approval:{}", plan.plan_id)
            };
            break;
        }
        let record = apply_plan(db, &fresh, &plan.plan_id, mode, confirmed, true)?;
        let verified = verify_refinement(db, project_id_ref(db, &fresh), &record.id, budget, cancel)?;
        refinements.push(verified.clone());
        match verified.status.as_str() {
            "verified" => {
                // Objective targeted defects resolved with no new critical/major findings.
                let accepted = accept_revision(db, &fresh, &verified.id)?;
                if let Some(last) = refinements.last_mut() {
                    *last = accepted;
                }
                if pass + 1 >= max_passes {
                    stopped_reason = "iteration_limit_reached".into();
                }
            }
            "partial" => {
                stopped_reason = "partial_improvement_requires_user_review".into();
                break;
            }
            "no_improvement" => {
                let _ = revert_refinement(db, &fresh, &verified.id);
                if let Ok(recs) = list_refinements(db, &fresh) {
                    if let Some(latest) = recs.iter().find(|r| r.id == verified.id) {
                        if let Some(slot) = refinements.iter_mut().find(|r| r.id == verified.id) {
                            *slot = latest.clone();
                        }
                    }
                }
                stopped_reason = "no_measurable_improvement_reverted".into();
                break;
            }
            other => {
                stopped_reason = format!("verification_status_{other}");
                break;
            }
        }
    }
    let fresh = project_or_not_found(db, project_id)?;
    Ok(RefinementOutcome {
        project_id: fresh.id,
        mode: mode.to_string(),
        iterations,
        report_ids,
        refinements,
        stopped_reason,
        final_revision: fresh.revision,
        final_report_id,
        cancelled,
    })
}

fn project_id_ref<'a>(_db: &'a NleDatabase, project: &'a NleProject) -> &'a NleProject {
    project
}

fn observation_by_id(report: &QualityReport, id: &str) -> Option<Observation> {
    report.observations.iter().find(|o| o.id == id).cloned()
}

/// Compares two timeline revisions using cached real previews or a stored refinement record.
pub fn compare_revisions(
    db: &NleDatabase,
    project: &NleProject,
    _assets: &[NleMediaAsset],
    args: &Value,
    budget: &ReviewBudget,
) -> AppResult<Value> {
    let fresh = project_or_not_found(db, &project.id)?;
    if let Some(ref_id) = args.get("refinement_id").and_then(|v| v.as_str()) {
        let record = load_refinement(db, &fresh, ref_id)?;
        let before_report = record
            .before_report_id
            .as_deref()
            .map(|rid| load_report(db, &fresh, rid))
            .transpose()?;
        let after_report = record
            .after_report_id
            .as_deref()
            .map(|rid| load_report(db, &fresh, rid))
            .transpose()?;
        let before_obs = record
            .before_frame_observation
            .clone()
            .or_else(|| match (&before_report, &record.before_frame_observation_id) {
                (Some(r), Some(oid)) => observation_by_id(r, oid),
                _ => None,
            });
        let after_obs = record
            .after_frame_observation
            .clone()
            .or_else(|| match (&after_report, &record.after_frame_observation_id) {
                (Some(r), Some(oid)) => observation_by_id(r, oid),
                _ => None,
            });
        let frame_comparison = match (&before_obs, &after_obs) {
            (Some(b), Some(a)) => Some(inspect::compare_frames(b, a, None, None)?),
            _ => None,
        };
        return Ok(json!({
            "projectId": fresh.id,
            "refinementId": record.id,
            "beforeRevision": record.base_revision,
            "afterRevision": record.result_revision,
            "currentRevision": fresh.revision,
            "stale": record.result_revision != Some(fresh.revision),
            "beforeObservation": before_obs,
            "afterObservation": after_obs,
            "frameComparison": frame_comparison,
            "verification": record.verification,
            "status": record.status,
        }));
    }
    let before_rev = args
        .get("before_revision")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| AppError::Validation("before_revision or refinement_id is required".into()))?;
    let after_rev = args.get("after_revision").and_then(|v| v.as_i64()).unwrap_or(fresh.revision);
    let before_preview = observe::find_cached_preview_for_revision(db, &fresh.id, before_rev)
        .ok_or_else(|| AppError::NotFound(format!("No cached preview exists for revision {before_rev}")))?;
    let after_preview = if after_rev == fresh.revision {
        observe::ensure_preview(db, &fresh, &db.list_assets(&fresh.id)?, budget, None)?
    } else {
        observe::find_cached_preview_for_revision(db, &fresh.id, after_rev)
            .ok_or_else(|| AppError::NotFound(format!("No cached preview exists for revision {after_rev}")))?
    };
    let default_t = (before_preview.duration_us / 2).min(after_preview.duration_us / 2);
    let t = args.get("time_us").and_then(|v| v.as_i64()).unwrap_or(default_t);
    let before_obs = observe::frame_from_preview(&fresh.id, before_rev, &before_preview, t)?;
    let after_obs = observe::frame_from_preview(&fresh.id, after_rev, &after_preview, t)?;
    let comparison = inspect::compare_frames(&before_obs, &after_obs, None, None)?;
    let before_report = list_reports(db, &fresh)?
        .into_iter()
        .find(|s| s.timeline_revision == before_rev);
    let after_report = list_reports(db, &fresh)?
        .into_iter()
        .find(|s| s.timeline_revision == after_rev);
    Ok(json!({
        "projectId": fresh.id,
        "beforeRevision": before_rev,
        "afterRevision": after_rev,
        "currentRevision": fresh.revision,
        "stale": after_rev != fresh.revision,
        "beforeObservation": before_obs,
        "afterObservation": after_obs,
        "frameComparison": comparison,
        "beforeReport": before_report,
        "afterReport": after_report,
    }))
}

/// Helper used by Tauri commands to expose quick finding filters.
pub fn report_for_project(db: &NleDatabase, project_id: &str, report_id: Option<&str>) -> AppResult<QualityReport> {
    let project = project_or_not_found(db, project_id)?;
    match report_id {
        Some(id) => load_report(db, &project, id),
        None => latest_report(db, &project)?
            .ok_or_else(|| AppError::NotFound("No quality report exists for this project yet".into())),
    }
}

pub fn report_project_id(args: &Value) -> AppResult<String> {
    make_project_id(args)
}


#[cfg(test)]
pub fn load_plan_for_test(db: &NleDatabase, project: &NleProject, plan_id: &str) -> AppResult<RefinementPlan> {
    load_plan(db, project, plan_id)
}
