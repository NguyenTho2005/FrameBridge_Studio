//! Reviewer agent review, engine-aware refinement plans, autonomous source refinement,
//! validation, draft rendering, verification and revert for HyperFrames / RAEA.
use super::analysis::{inspect_render, latest_report, save_report};
use super::observe::{capture_contact_sheet, capture_frame, compare_renders};
use super::sources::{
    compute_source_digest, create_source_checkpoint, get_source_revision, latest_source_revision,
    restore_source_revision, source_diff, SourceDiffResult,
};
use super::{
    engine_registry, new_id, now_iso, require_artifact, studio_artifact, studio_check_cancel,
    studio_project, StudioFinding, StudioImprovementCheck, StudioObservation, StudioQualityReport,
    StudioRefinementPlan, StudioRefinementRecord, StudioReviewBudget, StudioSeverity,
    StudioVerificationSummary,
};
use crate::agents::adapters::TaskMode;
use crate::db::models::AgentProfile;
use crate::db::Database;
use crate::engines::RenderManager;
use crate::error::{AppError, AppResult};
use crate::modality::{detect_model_capabilities, load_capability_overrides};
use crate::paths::{AppPaths, SecretStore};
use crate::skills::{build_skill_prompt_context, discover_skills_with_disabled};
use crate::video_editor::review::agent_review::{extract_review_json, invoke_agent_once};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioRefinementOutcome {
    pub project_id: String,
    pub engine_id: String,
    pub mode: String,
    pub iterations: u32,
    pub refinements: Vec<StudioRefinementRecord>,
    pub stopped_reason: String,
    pub final_source_revision_id: Option<String>,
    pub final_report_id: Option<String>,
    pub cancelled: bool,
}

fn plans_dir(paths: &AppPaths, project_id: &str) -> AppResult<PathBuf> {
    crate::paths::validate_clean_subpath(project_id)?;
    let dir = super::studio_root(paths)
        .join("projects")
        .join(project_id)
        .join("plans");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn save_plan(paths: &AppPaths, plan: &StudioRefinementPlan) -> AppResult<()> {
    if !plan.plan_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err(AppError::InvalidPath("Invalid plan id".into()));
    }
    let path = plans_dir(paths, &plan.project_id)?.join(format!("{}.json", plan.plan_id));
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(plan)?)?;
    fs::rename(&tmp, &path)?;
    Ok(())
}

pub fn load_plan(paths: &AppPaths, project_id: &str, plan_id: &str) -> AppResult<StudioRefinementPlan> {
    if !plan_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err(AppError::InvalidPath("Invalid plan id".into()));
    }
    let path = plans_dir(paths, project_id)?.join(format!("{plan_id}.json"));
    let raw = fs::read_to_string(&path)
        .map_err(|_| AppError::NotFound(format!("Studio refinement plan '{plan_id}' not found")))?;
    let plan: StudioRefinementPlan = serde_json::from_str(&raw)?;
    if plan.project_id != project_id {
        return Err(AppError::PermissionDenied("Plan belongs to a different project".into()));
    }
    Ok(plan)
}

fn save_record(db: &Database, record: &StudioRefinementRecord) -> AppResult<()> {
    db.studio_save_refinement(
        &record.id,
        &record.project_id,
        &record.engine_id,
        &record.status,
        &serde_json::to_string(record)?,
        &record.created_at,
        &record.updated_at,
    )
}

pub fn get_refinement(db: &Database, project_id: &str, id: &str) -> AppResult<StudioRefinementRecord> {
    let raw = db
        .studio_get_refinement(id)?
        .ok_or_else(|| AppError::NotFound(format!("Studio refinement '{id}' not found")))?;
    let record: StudioRefinementRecord = serde_json::from_value(raw)?;
    if record.project_id != project_id {
        return Err(AppError::PermissionDenied(
            "Refinement belongs to a different project".into(),
        ));
    }
    Ok(record)
}

pub fn list_refinements(db: &Database, project_id: &str) -> AppResult<Vec<StudioRefinementRecord>> {
    let mut out = Vec::new();
    for raw in db.studio_list_refinements(project_id)? {
        if let Ok(rec) = serde_json::from_value::<StudioRefinementRecord>(raw) {
            if rec.project_id == project_id {
                out.push(rec);
            }
        }
    }
    Ok(out)
}

fn empty_record(
    project: &crate::db::models::Project,
    plan: &StudioRefinementPlan,
    id: &str,
) -> StudioRefinementRecord {
    let now = now_iso();
    StudioRefinementRecord {
        id: id.to_string(),
        project_id: project.id.clone(),
        engine_id: project.engine_id.clone(),
        plan_id: plan.plan_id.clone(),
        base_revision_id: plan.base_revision_id.clone(),
        result_revision_id: None,
        base_artifact_id: None,
        result_artifact_id: None,
        before_report_id: Some(plan.report_id.clone()),
        after_report_id: None,
        coding_profile_id: None,
        coding_model_id: None,
        reviewer_profile_id: None,
        reviewer_model_id: None,
        changed_files: Vec::new(),
        source_diff: String::new(),
        validation_before: None,
        validation_after: None,
        verification: None,
        status: "planned".into(),
        error: None,
        agent_summary: None,
        created_at: now.clone(),
        updated_at: now,
        reverted_at: None,
        accepted_at: None,
        automatic: true,
    }
}

// ---------------------------------------------------------------------------
// Reviewer agent review (HyperFrames / RAEA)
// ---------------------------------------------------------------------------

fn reviewer_findings_from_value(
    value: &Value,
    project: &crate::db::models::Project,
    artifact: &super::StudioRenderArtifact,
    visual: bool,
) -> Vec<StudioFinding> {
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
            .unwrap_or("editorial");
        let severity = match raw
            .get("severity")
            .and_then(|v| v.as_str())
            .unwrap_or("MINOR")
            .to_ascii_uppercase()
            .as_str()
        {
            "CRITICAL" => StudioSeverity::Critical,
            "MAJOR" => StudioSeverity::Major,
            "SUGGESTION" => StudioSeverity::Suggestion,
            _ => StudioSeverity::Minor,
        };
        let evidence: Vec<String> = raw
            .get("evidence")
            .map(|e| match e {
                Value::Array(a) => a.iter().map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())).take(8).collect(),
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
        let source_files: Vec<String> = raw
            .get("sourceFiles")
            .or_else(|| raw.get("source_files"))
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str())
                    .map(|s| s.chars().take(200).collect())
                    .collect()
            })
            .unwrap_or_default();
        let mut f = StudioFinding {
            id: new_id("sfind"),
            key: raw.get("key").and_then(|v| v.as_str()).map(str::to_string),
            project_id: project.id.clone(),
            engine_id: artifact.engine_id.clone(),
            source_revision: artifact
                .source_revision_id
                .clone()
                .unwrap_or_else(|| artifact.source_digest.chars().take(12).collect()),
            render_artifact_id: artifact.id.clone(),
            category: category.to_string(),
            severity,
            confidence: None,
            classification: classification.into(),
            timestamp_us: raw.get("timestampUs").or_else(|| raw.get("timestamp_us")).and_then(|v| v.as_i64()),
            range_start_us: raw.get("rangeStartUs").and_then(|v| v.as_i64()),
            range_end_us: raw.get("rangeEndUs").and_then(|v| v.as_i64()),
            observation_refs: raw
                .get("observationIds")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                .unwrap_or_default(),
            description: description.chars().take(1200).collect(),
            evidence: evidence.into_iter().map(|e| e.chars().take(500).collect()).collect(),
            affected_scene: raw.get("affectedScene").and_then(|v| v.as_str()).map(|s| s.chars().take(160).collect()),
            source_files,
            suggested_correction: raw
                .get("suggestedCorrection")
                .and_then(|v| v.as_str())
                .map(|s| s.chars().take(1000).collect()),
            expected_impact: raw
                .get("expectedImpact")
                .and_then(|v| v.as_str())
                .map(|s| s.chars().take(500).collect()),
            required_capabilities: if visual { vec!["vision_model".into()] } else { vec!["text_review".into()] },
            status: "open".into(),
            source: if visual { "reviewer_visual".into() } else { "reviewer_text".into() },
        };
        if f.classification == "objective" && f.suggested_correction.is_none() && f.evidence.is_empty() {
            f.classification = "heuristic".into();
        }
        out.push(f);
    }
    out
}

fn build_studio_review_prompt(
    project: &crate::db::models::Project,
    artifact: &super::StudioRenderArtifact,
    baseline: &StudioQualityReport,
    images: &[(StudioObservation, String)],
    visual: bool,
    capability_note: &str,
    user_prompt: Option<&str>,
) -> String {
    let obs_table: Vec<String> = images
        .iter()
        .enumerate()
        .map(|(i, (o, p))| {
            format!(
                "#{} observation_id={} type={} timestamp={:.3}s ({}us) revision={} artifact={}",
                i + 1,
                o.id,
                o.observation_type,
                o.timestamp_us as f64 / 1_000_000.0,
                o.timestamp_us,
                o.source_revision,
                p
            )
        })
        .collect();
    let technical: Vec<Value> = baseline
        .findings
        .iter()
        .filter(|f| f.status == "open")
        .take(25)
        .map(|f| {
            json!({
                "id": f.id, "key": f.key, "category": f.category,
                "severity": format!("{:?}", f.severity).to_uppercase(),
                "classification": f.classification, "timestampUs": f.timestamp_us,
                "description": f.description, "evidence": f.evidence,
                "suggestedCorrection": f.suggested_correction, "sourceFiles": f.source_files,
            })
        })
        .collect();
    let source_files: Vec<String> = compute_source_digest(Path::new(&project.root_path))
        .map(|(_, files)| files.into_iter().map(|f| f.path).take(200).collect())
        .unwrap_or_default();
    let mode_note = if visual {
        format!(
            "You are the visual reviewer for FrameBridge Studio Video Studio ({} engine). {} actual rendered image file(s) from render artifact {} (source revision {}) are attached. Inspect them directly; do not invent visual details. Do not modify any files; return structured review JSON only.",
            artifact.engine_id, images.len(), artifact.id, artifact.source_revision_id.as_deref().unwrap_or("").chars().take(12).collect::<String>()
        )
    } else {
        format!(
            "You are a text-only technical reviewer for FrameBridge Studio ({} engine). NO images are attached or visible to you. Reason only from the measurements, scene timing, OCR evidence and technical findings below. Never claim you visually inspected frames. Capability: {capability_note}.",
            artifact.engine_id
        )
    };
    let images_section = if images.is_empty() {
        "No images attached.".to_string()
    } else {
        obs_table.join("\n")
    };
    format!(
        "{mode_note}\n\nProject: {} ({})\nEngine: {}\nSource revision: {}\n\n## Rendered observations\n{images_section}\n\n## Local technical findings\n{}\n\n## Measurements summary\n{}\n\n## Known source files (relative to project root)\n{}\n\n## User request\n{}\n\nReturn ONE fenced ```json block with exactly:\n{{\n  \"visual_description\": \"<what you actually observed, or 'no images received' for text-only>\",\n  \"findings\": [\n    {{\n      \"category\": \"composition|typography|color|graphics|masking|motion|timeline|audio|subtitles|content|editorial\",\n      \"severity\": \"CRITICAL|MAJOR|MINOR|SUGGESTION\",\n      \"classification\": \"objective|subjective\",\n      \"timestampUs\": 0,\n      \"description\": \"specific issue tied to the rendered observation\",\n      \"evidence\": [\"concrete evidence\"],\n      \"affectedScene\": null,\n      \"sourceFiles\": [\"index.html\"],\n      \"suggestedCorrection\": \"minimal source correction\",\n      \"expectedImpact\": \"expected improvement\"\n    }}\n  ]\n}}\nRules: objective only with concrete evidence; aesthetic preferences must be SUGGESTION + subjective; reference only real files from the known source files list; keep at most 12 findings; do not rewrite narration or change factual content; never produce an aesthetic score.",
        project.name,
        project.id,
        artifact.engine_id,
        artifact.source_revision_id.as_deref().unwrap_or("?"),
        serde_json::to_string_pretty(&technical).unwrap_or_default(),
        serde_json::to_string_pretty(&json!({
            "engineId": baseline.engine_id,
            "renderArtifactId": baseline.render_artifact_id,
            "visual": baseline.measurements.get("visual"),
            "audio": baseline.measurements.get("audio"),
            "motion": baseline.measurements.get("motion"),
            "sceneTiming": baseline.measurements.get("sceneTiming"),
            "ocr": baseline.measurements.get("ocr"),
            "validation": baseline.measurements.get("validation"),
        }))
        .unwrap_or_default(),
        serde_json::to_string(&source_files).unwrap_or_default(),
        user_prompt.unwrap_or("Review the rendered video for objective visual/technical defects and editorial issues tied to the user's original brief."),
    )
}

/// Runs a configured multimodal reviewer on real rendered frames from a registered artifact.
#[allow(clippy::too_many_arguments)]
pub async fn run_studio_agent_review(
    db: Arc<Database>,
    paths: Arc<AppPaths>,
    secrets: Arc<SecretStore>,
    profile: AgentProfile,
    model_id: Option<String>,
    project_id: String,
    artifact_id: Option<String>,
    budget: StudioReviewBudget,
    mode: String,
    user_prompt: Option<String>,
    focus_timestamp_us: Option<i64>,
    allow_text_only: bool,
    cancel: Arc<AtomicBool>,
) -> AppResult<StudioQualityReport> {
    run_studio_agent_review_with_attachments(
        db, paths, secrets, profile, model_id, project_id, artifact_id, budget, mode, user_prompt, focus_timestamp_us, allow_text_only, cancel, None,
    ).await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_studio_agent_review_with_attachments(
    db: Arc<Database>,
    paths: Arc<AppPaths>,
    secrets: Arc<SecretStore>,
    profile: AgentProfile,
    model_id: Option<String>,
    project_id: String,
    artifact_id: Option<String>,
    budget: StudioReviewBudget,
    mode: String,
    user_prompt: Option<String>,
    focus_timestamp_us: Option<i64>,
    allow_text_only: bool,
    cancel: Arc<AtomicBool>,
    selected: Option<crate::attachments::AttachmentDelivery>,
) -> AppResult<StudioQualityReport> {
    let started = Instant::now();
    studio_check_cancel(Some(cancel.as_ref()))?;
    let project = studio_project(&db, &project_id)?;
    let artifact = require_artifact(&db, &project_id, artifact_id.as_deref())?;
    let overrides = load_capability_overrides(&paths.data_dir);
    let model_str = model_id.clone().unwrap_or_default();
    let cap = detect_model_capabilities(&profile, &model_str, overrides.as_ref());
    let adapter_delivery = crate::modality::adapter_image_delivery(&profile);
    let visual = cap.image_input && cap.image_delivery == "image_attachments" && adapter_delivery.1;
    if !visual && !allow_text_only {
        return Err(AppError::Unavailable(format!(
            "VISUAL_REVIEW_UNAVAILABLE: adapter '{}' / model '{}' cannot deliver image attachments for studio visual review ({}{}). Use technical review, configure model-capabilities.json with an adapter that has verified image transport, or enable text-only analysis.",
            profile.adapter_kind,
            if model_str.is_empty() { "<default>" } else { &model_str },
            cap.delivery_note,
            if cap.model_image_support == "unknown" { "; model vision support is unknown" } else { "" }
        )));
    }
    // Ensure a baseline technical report for this artifact/source revision
    let baseline = match latest_report(&db, &project_id)? {
        Some(r) if r.render_artifact_id == artifact.id && r.source_revision_id == artifact.source_revision_id.clone().unwrap_or_default() => r,
        _ => inspect_render(&db, &paths, &project, Some(&artifact.id), &mode, &budget, Some(cancel.as_ref()))?,
    };
    let (_sheet, frames) = capture_contact_sheet(&db, &paths, &project, Some(&artifact.id), None, &budget, Some(cancel.as_ref()))?;
    let mut images: Vec<(StudioObservation, String)> = Vec::new();
    if visual {
        images.push((_sheet.clone(), _sheet.artifact_path.clone()));
        for f in frames.iter().take(5) {
            images.push((f.clone(), f.artifact_path.clone()));
        }
        if let Some(t) = focus_timestamp_us {
            let f = capture_frame(&db, &paths, &project, Some(&artifact.id), t, &budget, Some(cancel.as_ref()))?;
            if !images.iter().any(|(o, _)| o.artifact_path == f.artifact_path) {
                let p = f.artifact_path.clone();
                images.push((f, p));
            }
        }
    }
    let attachments: Vec<String> = images.iter().map(|(_, p)| p.clone()).collect();
    let capability_note = format!(
        "adapter={} delivery={} model_image_support={} effective_image_input={} source={} live_verified={}",
        cap.adapter_kind, cap.image_delivery, cap.model_image_support, cap.image_input, cap.source, cap.live_verified
    );
    let prompt = build_studio_review_prompt(&project, &artifact, &baseline, &images, visual, &capability_note, user_prompt.as_deref());
    let mut prompt = prompt;
    let mut input_attachments = attachments.clone();
    if let Some(selected) = selected {
        prompt.push_str(&selected.context);
        input_attachments.extend(selected.native_paths);
    }
    let raw = invoke_agent_once(
        TaskMode::Review,
        profile.clone(),
        &secrets,
        PathBuf::from(&project.root_path),
        prompt.clone(),
        model_id.clone(),
        input_attachments,
        Arc::clone(&cancel),
    )
    .await;
    studio_check_cancel(Some(cancel.as_ref()))?;
    let mut report = baseline.clone();
    report.report_id = new_id("sreport");
    report.created_at = now_iso();
    report.mode = mode;
    report.reviewer_profile_id = Some(profile.id.clone());
    report.reviewer_model_id = model_id.clone();
    for (o, _) in &images {
        if !report.observations.iter().any(|x| x.id == o.id) {
            report.observations.push(o.clone());
        }
    }
    report.resource_usage.elapsed_ms = report.resource_usage.elapsed_ms.saturating_add(started.elapsed().as_millis() as u64);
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
    match raw {
        Ok(text) => match extract_review_json(&text) {
            Ok(parsed) => {
                let desc = parsed
                    .get("visual_description")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let findings = reviewer_findings_from_value(&parsed, &project, &artifact, visual);
                let added = findings.len();
                report.findings.extend(findings);
                report.visual_review_status = if visual { "multimodal_completed".into() } else { "technical_text_only".into() };
                report.status = "complete".into();
                if let Some(m) = report.measurements.as_object_mut() {
                    m.insert("visualReview".into(), delivery_evidence);
                    m.insert(
                        "reviewerOutput".into(),
                        json!({
                            "visualDescription": desc.chars().take(4000).collect::<String>(),
                            "findingsReturned": added,
                            "rawResponsePreview": text.chars().take(8000).collect::<String>(),
                        }),
                    );
                }
                report.limitations.push(format!(
                    "Reviewer profile '{}' adapter '{}' model '{}'; capability detection is {} (not live-verified); {} image attachment(s) delivered via {}.",
                    profile.name, profile.adapter_kind,
                    model_id.as_deref().unwrap_or("<default>"),
                    if cap.source == "configured" { "configured override" } else { "heuristic" },
                    if visual { attachments.len() } else { 0 },
                    cap.image_delivery
                ));
                if !visual {
                    report.limitations.push("Text-only analysis: the model did not receive images; reviewer findings are heuristic/subjective, not visual evidence.".into());
                }
            }
            Err(e) => {
                report.visual_review_status = "multimodal_failed".into();
                report.status = "partial".into();
                report.limitations.push(format!(
                    "Reviewer response was not valid structured findings JSON: {e}. Raw preview: {}",
                    text.chars().take(600).collect::<String>()
                ));
                if let Some(m) = report.measurements.as_object_mut() {
                    m.insert("visualReview".into(), delivery_evidence);
                    m.insert("reviewerOutput".into(), json!({ "parseError": e, "rawResponsePreview": text.chars().take(4000).collect::<String>() }));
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
    report.resource_usage.agent_calls = report.resource_usage.agent_calls.saturating_add(1);
    save_report(&db, &report)?;
    Ok(report)
}

// ---------------------------------------------------------------------------
// Refinement plans
// ---------------------------------------------------------------------------

pub fn create_studio_refinement_plan(
    db: &Database,
    paths: &AppPaths,
    project: &crate::db::models::Project,
    report_id: Option<&str>,
    finding_ids: Option<Vec<String>>,
    instructions_override: Option<&str>,
) -> AppResult<StudioRefinementPlan> {
    let report = match report_id {
        Some(id) => super::analysis::get_report(db, id)?,
        None => latest_report(db, &project.id)?
            .ok_or_else(|| AppError::NotFound("No studio review report exists yet; run Review Draft first".into()))?,
    };
    if report.project_id != project.id {
        return Err(AppError::PermissionDenied("Report belongs to a different project".into()));
    }
    let root = fs::canonicalize(&project.root_path)?;
    let (current_digest, _) = compute_source_digest(&root)?;
    let current_rev = create_source_checkpoint(db, &super::studio_root(paths), &project.id, "Before studio refinement", false)?;
    if report.source_digest != current_digest {
        return Err(AppError::Conflict(format!(
            "SOURCE_CONFLICT: project source changed since review report {} (report digest {}, current digest {}). Re-run review before planning refinement.",
            report.report_id,
            &report.source_digest[..12.min(report.source_digest.len())],
            &current_digest[..12]
        )));
    }
    let mut candidates: Vec<&StudioFinding> = report
        .findings
        .iter()
        .filter(|f| f.status == "open" && f.classification == "objective" && f.severity != StudioSeverity::Suggestion)
        .filter(|f| f.suggested_correction.is_some() || !f.evidence.is_empty())
        .filter(|f| {
            finding_ids
                .as_ref()
                .is_none_or(|ids| ids.iter().any(|id| id == &f.id || f.key.as_deref() == Some(id.as_str())))
        })
        .collect();
    candidates.sort_by_key(|f| (f.severity.rank(), f.timestamp_us.unwrap_or(0)));
    if candidates.is_empty() {
        return Err(AppError::Validation(
            "No objective actionable findings with corrective guidance are available in this report".into(),
        ));
    }
    let plan_id = new_id("splan");
    let mut instructions = String::new();
    if let Some(extra) = instructions_override.filter(|s| !s.trim().is_empty()) {
        instructions.push_str("Additional user instruction:\n");
        instructions.push_str(extra.trim());
        instructions.push_str("\n\n");
    }
    instructions.push_str("Apply minimal targeted corrections for these review findings to the EXISTING composition source:\n");
    let mut keys = Vec::new();
    let mut ids = Vec::new();
    let mut impacts = Vec::new();
    for (i, f) in candidates.iter().enumerate() {
        ids.push(f.id.clone());
        keys.push(f.key.clone().unwrap_or_else(|| format!("id:{}", f.id)));
        let _ = i;
        instructions.push_str(&format!(
            "- [{}] {} ({}, {}): {}\n  Evidence: {}\n  Suggested correction: {}\n",
            format!("{:?}", f.severity).to_uppercase(),
            f.key.as_deref().unwrap_or(&f.id),
            f.category,
            f.classification,
            f.description,
            f.evidence.join(" | "),
            f.suggested_correction.as_deref().unwrap_or("Use the evidence above to fix the root cause in source")
        ));
        if !f.source_files.is_empty() {
            instructions.push_str(&format!("  Likely source files: {}\n", f.source_files.join(", ")));
        }
        if let Some(impact) = &f.expected_impact {
            impacts.push(impact.clone());
        }
    }
    instructions.push_str(
        "\nRules:\n- Modify only existing project files needed for these targeted corrections; preserve unrelated scenes, narration text, style direction and user edits.\n- Keep every animation/layer editable in source; do not flatten the composition into a video.\n- Do not bypass validation, lint, or integrity checks.\n",
    );
    let plan = StudioRefinementPlan {
        plan_id: plan_id.clone(),
        project_id: project.id.clone(),
        engine_id: project.engine_id.clone(),
        base_revision_id: current_rev.id.clone(),
        report_id: report.report_id.clone(),
        target_finding_ids: ids,
        target_finding_keys: keys,
        corrective_instructions: instructions,
        expected_impact: impacts.join("; "),
        status: "proposed".into(),
        created_at: now_iso(),
    };
    save_plan(paths, &plan)?;
    Ok(plan)
}

fn build_coding_prompt(
    db: &Database,
    project: &crate::db::models::Project,
    report: &StudioQualityReport,
    plan: &StudioRefinementPlan,
    access_instructions: &str,
) -> String {
    let selected_skills: String = if project.selected_skills.is_empty() {
        String::new()
    } else {
        let disabled = crate::commands::skills::read_disabled_skills(db);
        let skills = discover_skills_with_disabled(&db.list_skill_sources().unwrap_or_default(), &disabled);
        let ctx = build_skill_prompt_context(&project.selected_skills, &skills, &project.engine_id);
        ctx.chars().take(6000).collect()
    };
    let findings_json = report
        .findings
        .iter()
        .filter(|f| plan.target_finding_ids.iter().any(|id| id == &f.id))
        .map(|f| {
            json!({
                "id": f.id, "key": f.key, "category": f.category,
                "severity": format!("{:?}", f.severity).to_uppercase(),
                "timestampUs": f.timestamp_us, "description": f.description,
                "evidence": f.evidence, "suggestedCorrection": f.suggested_correction,
                "sourceFiles": f.source_files,
            })
        })
        .collect::<Vec<_>>();
    let mut engine_rules = String::new();
    if project.engine_id == "hyperframes" {
        if let Ok(script) = crate::engines::hyperframes::prepare_gsap(Path::new(&project.root_path)) {
            engine_rules.push_str(&format!(
                "\nHyperFrames mandatory rules: use this exact pinned local script tag in index.html: {script}. Preserve its integrity attribute and local asset; never replace it with a CDN URL, another GSAP version or a different hash. Use GSAP for motion only (no CSS @keyframes/animations/transitions/timers), never repeat:-1, avoid conflicting relative tweens, do not put CSS transforms on GSAP-animated elements. Keep window.__timelines registration and finite data-duration. Do not disable validation.\n"
            ));
        }
    } else if project.engine_id == "raea" {
        engine_rules.push_str(
            "\nRAEA mandatory rules: follow the installed RAEA skill instructions and existing RAEA project structure (compositions/*.tsx, brief.ts, package/config files). Use actual installed RAEA composition APIs; do not copy HyperFrames HTML/GSAP structures into a RAEA project. Preserve composition dimensions/fps/duration unless a finding requires otherwise. Do not replace the RAEA renderer.\n",
        );
    }
    format!(
        "You are refining an existing FrameBridge Video Studio project. Engine: {}.\nProject directory: {}\nSource revision: {}\nTask: edit the existing composition source files in place to fix the review findings. Do not create an unrelated replacement project; preserve unaffected scenes, narration, style and user edits. Keep all edits inside the project directory. Do not commit, push, or delete user files. After edits, finish with a short summary of changed files.\n{}{}{}\nFindings to fix:\n{}\n\n{}\n{}",
        project.engine_id,
        project.root_path,
        plan.base_revision_id,
        engine_rules,
        if access_instructions.is_empty() { String::new() } else { format!("\n{access_instructions}\n") },
        if selected_skills.is_empty() { String::new() } else { format!("\nRelevant installed skill context:\n{selected_skills}\n") },
        plan.corrective_instructions,
        serde_json::to_string_pretty(&findings_json).unwrap_or_default(),
        "\nApply the minimal source edits now using the available file editing tools.",
    )
}

// ---------------------------------------------------------------------------
// Refinement execution / verification / revert / accept
// ---------------------------------------------------------------------------

async fn wait_for_render(
    db: &Database,
    renders: &Arc<RenderManager>,
    job_id: &str,
    cancel: &Arc<AtomicBool>,
    timeout: Duration,
) -> AppResult<()> {
    let started = Instant::now();
    loop {
        if cancel.load(Ordering::SeqCst) {
            let _ = renders.cancel(job_id).await;
            return Err(AppError::Process("Refinement render cancelled by user".into()));
        }
        if started.elapsed() > timeout {
            let _ = renders.cancel(job_id).await;
            return Err(AppError::Process("Refinement draft render timed out".into()));
        }
        if let Some(job) = db
            .get_render_job_record(job_id)?
            .and_then(|v| serde_json::from_value::<crate::db::models::RenderJobRecord>(v).ok())
        {
            match job.status.as_str() {
                "completed" => return Ok(()),
                "failed" | "cancelled" | "interrupted" => {
                    return Err(AppError::Process(format!(
                        "Draft render {} did not complete: {}",
                        job.status,
                        job.error.unwrap_or_default()
                    )))
                }
                _ => {}
            }
        }
        tokio::time::sleep(Duration::from_millis(350)).await;
    }
}

fn check_decrease(name: &str, before: &StudioQualityReport, after: &StudioQualityReport, path: &[&str]) -> Option<StudioImprovementCheck> {
    let mut cur = &before.measurements;
    for p in path {
        cur = cur.get(*p)?;
    }
    let b = cur.as_f64()?;
    let mut cur = &after.measurements;
    for p in path {
        cur = cur.get(*p)?;
    }
    let a = cur.as_f64()?;
    Some(StudioImprovementCheck {
        name: name.into(),
        before: json!(b),
        after: json!(a),
        improved: a < b - 1e-9,
        note: format!("{} measured before/after (lower is better)", path.join(".")),
    })
}

fn push_check(
    seen: &mut std::collections::BTreeSet<String>,
    checks: &mut Vec<StudioImprovementCheck>,
    c: Option<StudioImprovementCheck>,
) {
    if let Some(c) = c {
        if seen.insert(c.name.clone()) {
            checks.push(c);
        }
    }
}

fn build_studio_checks(targeted_keys: &[String], before: &StudioQualityReport, after: &StudioQualityReport) -> Vec<StudioImprovementCheck> {
    let mut checks = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for key in targeted_keys {
        let base = key.split(':').next().unwrap_or(key);
        match base {
            "rendered_black_frame" => push_check(&mut seen, &mut checks, check_decrease("black_frame_ratio", before, after, &["visual", "blackFrameRatio"])),
            "rendered_saturation" => push_check(&mut seen, &mut checks, check_decrease("mean_saturation", before, after, &["visual", "meanSaturation"])),
            "rendered_highlight_clipping" => push_check(&mut seen, &mut checks, check_decrease("highlight_clip_ratio", before, after, &["visual", "highlightClipRatio"])),
            "rendered_shadow_clipping" => push_check(&mut seen, &mut checks, check_decrease("shadow_clip_ratio", before, after, &["visual", "shadowClipRatio"])),
            "ocr_text_edge_clipped" => {
                let before_words = before.measurements.pointer("/ocr/edgeTouchingWords").and_then(|v| v.as_u64());
                let after_words = after.measurements.pointer("/ocr/edgeTouchingWords").and_then(|v| v.as_u64());
                if let (Some(b), Some(a)) = (before_words, after_words) {
                    if seen.insert("ocr_edge_touching_words".into()) {
                        checks.push(StudioImprovementCheck {
                            name: "ocr_edge_touching_words".into(),
                            before: json!(b),
                            after: json!(a),
                            improved: a < b,
                            note: "OCR words touching frame edges measured before/after".into(),
                        });
                    }
                }
            }
            "motion_jump" => {
                let before_jumps = before.measurements.pointer("/motion/discontinuities").and_then(|v| v.as_array()).map(|a| a.len() as u64);
                let after_jumps = after.measurements.pointer("/motion/discontinuities").and_then(|v| v.as_array()).map(|a| a.len() as u64);
                if let (Some(b), Some(a)) = (before_jumps, after_jumps) {
                    if seen.insert("motion_discontinuity_count".into()) {
                        checks.push(StudioImprovementCheck {
                            name: "motion_discontinuity_count".into(),
                            before: json!(b),
                            after: json!(a),
                            improved: a < b,
                            note: "Rendered consecutive-frame discontinuities".into(),
                        });
                    }
                }
            }
            "audio_clipping" => {
                push_check(&mut seen, &mut checks, check_decrease("audio_clipped_sample_ratio", before, after, &["audio", "clippedSampleRatio"]));
                push_check(&mut seen, &mut checks, check_decrease("audio_peak_linear", before, after, &["audio", "peak"]));
            }
            "audio_loudness" => {
                let b = before.measurements.pointer("/audio/integratedLufs").and_then(|v| v.as_f64());
                let a = after.measurements.pointer("/audio/integratedLufs").and_then(|v| v.as_f64());
                if let (Some(b), Some(a)) = (b, a) {
                    if seen.insert("integrated_lufs_distance_to_-14".into()) {
                        checks.push(StudioImprovementCheck {
                            name: "integrated_lufs_distance_to_-14".into(),
                            before: json!(b),
                            after: json!(a),
                            improved: (a + 14.0).abs() < (b + 14.0).abs() - 1e-9,
                            note: "Distance to -14 LUFS (smaller is better)".into(),
                        });
                    }
                }
            }
            "composition_validation_failed" => {
                let b = before.measurements.pointer("/validation/valid").and_then(|v| v.as_bool()).unwrap_or(false);
                let a = after.measurements.pointer("/validation/valid").and_then(|v| v.as_bool()).unwrap_or(false);
                if seen.insert("engine_validation_valid".into()) {
                    checks.push(StudioImprovementCheck {
                        name: "engine_validation_valid".into(),
                        before: json!(b),
                        after: json!(a),
                        improved: !b && a,
                        note: "Engine validation status before/after".into(),
                    });
                }
            }
            _ => {}
        }
    }
    checks
}

/// Runs one source refinement pass: agent edit -> source snapshot/diff -> validation ->
/// draft render -> after review -> verification. Returns the recorded result even when
/// the agent/validation fails (status/error describe the exact outcome honestly).
#[allow(clippy::too_many_arguments)]
pub async fn run_studio_refinement(
    db: Arc<Database>,
    paths: Arc<AppPaths>,
    secrets: Arc<SecretStore>,
    renders: Arc<RenderManager>,
    project_id: String,
    plan_id: Option<String>,
    instructions_override: Option<String>,
    coding_profile_id: String,
    coding_model_id: Option<String>,
    reviewer_profile_id: Option<String>,
    reviewer_model_id: Option<String>,
    mode: String,
    auto_render: bool,
    budget: StudioReviewBudget,
    cancel: Arc<AtomicBool>,
) -> AppResult<StudioRefinementRecord> {
    let started = Instant::now();
    studio_check_cancel(Some(cancel.as_ref()))?;
    let project = studio_project(&db, &project_id)?;
    if !matches!(mode.as_str(), "suggest_fixes" | "auto_fix_technical" | "autonomous_refinement" | "manual_approval") {
        return Err(AppError::PermissionDenied(format!(
            "Mode '{mode}' does not permit source refinement"
        )));
    }
    if mode == "suggest_fixes" {
        return Err(AppError::PermissionDenied(
            "suggest_fixes mode only creates plans; use apply/refine mode to edit source".into(),
        ));
    }
    let plan = match plan_id.clone() {
        Some(id) => load_plan(&paths, &project_id, &id)?,
        None => {
            let report = match latest_report(&db, &project_id)? {
                Some(r) if r.source_digest == {
                    let root = fs::canonicalize(&project.root_path)?;
                    compute_source_digest(&root)?.0
                } && r.render_artifact_id == require_artifact(&db, &project_id, None)?.id => r,
                _ => inspect_render(&db, &paths, &project, None, &mode, &budget, Some(cancel.as_ref()))?,
            };
            create_studio_refinement_plan(
                &db,
                &paths,
                &project,
                Some(&report.report_id),
                None,
                instructions_override.as_deref(),
            )?
        }
    };
    let base_rev = get_source_revision(&db, &plan.base_revision_id)?;
    let root = fs::canonicalize(&project.root_path)?;
    let (digest_now, _) = compute_source_digest(&root)?;
    if digest_now != base_rev.source_digest {
        return Err(AppError::Conflict(format!(
            "SOURCE_CONFLICT: project source was modified after plan {} was created (manual edit conflict). Create a new plan from a fresh review.",
            plan.plan_id
        )));
    }
    // Oscillation guard: identical plan instructions already failed/no-improvement
    for rec in list_refinements(&db, &project_id)? {
        if rec.plan_id == plan.plan_id && matches!(rec.status.as_str(), "no_improvement" | "validation_failed" | "failed" | "verified" | "accepted" | "partial") {
            return Err(AppError::Conflict(
                "OSCILLATION_GUARD: this refinement plan was already executed. Create a new review/plan instead of looping.".into(),
            ));
        }
    }
    let coding_profile = db
        .get_agent_profile(&coding_profile_id, &secrets)?
        .ok_or_else(|| AppError::NotFound(format!("Coding agent profile '{coding_profile_id}' not found")))?;
    let coding_cap = detect_model_capabilities(
        &coding_profile,
        coding_model_id.as_deref().unwrap_or(""),
        load_capability_overrides(&paths.data_dir).as_ref(),
    );
    let report = super::analysis::get_report(&db, &plan.report_id)?;
    let reviewer_profile: Option<AgentProfile> = match reviewer_profile_id.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(id) => db.get_agent_profile(id, &secrets)?,
        None => None,
    };
    let record_id = new_id("srefine");
    let base_artifact_id = require_artifact(&db, &project_id, None)
        .ok()
        .map(|a| a.id);
    let mut record = empty_record(&project, &plan, &record_id);
    record.base_artifact_id = base_artifact_id.clone();
    record.coding_profile_id = Some(coding_profile.id.clone());
    record.coding_model_id = coding_model_id.clone();
    record.reviewer_profile_id = reviewer_profile.as_ref().map(|p| p.id.clone());
    record.reviewer_model_id = reviewer_model_id.clone();
    record.validation_before = report.measurements.get("validation").cloned();
    save_record(&db, &record)?;

    // Reviewer-visible observations attached to the coding agent only when transport/model support exists.
    let mut attachments = Vec::new();
    let mut access_note = String::new();
    if coding_cap.image_input && coding_cap.image_delivery == "image_attachments" {
        if let Some(aid) = base_artifact_id.as_deref() {
            if let Ok((sheet, frames)) = capture_contact_sheet(&db, &paths, &project, Some(aid), None, &budget, Some(cancel.as_ref())) {
                attachments.push(sheet.artifact_path.clone());
                access_note.push_str(&format!(
                    "Actual rendered review frames from the before revision are attached ({} image(s); contact sheet timestamp {:.2}s). Use them to verify visual issues. ",
                    attachments.len() + frames.len().min(3),
                    sheet.timestamp_us as f64 / 1_000_000.0
                ));
                for f in frames.iter().take(3) {
                    attachments.push(f.artifact_path.clone());
                }
            }
        }
    }
    let prompt = build_coding_prompt(&db, &project, &report, &plan, &access_note);
    let agent_result = invoke_agent_once(
        TaskMode::Edit,
        coding_profile.clone(),
        &secrets,
        root.clone(),
        prompt,
        coding_model_id.clone(),
        attachments,
        Arc::clone(&cancel),
    )
    .await;
    if cancel.load(Ordering::SeqCst) {
        record.status = "cancelled".into();
        record.error = Some("Refinement cancelled by user".into());
        record.updated_at = now_iso();
        save_record(&db, &record)?;
        return Ok(record);
    }
    let agent_text = match agent_result {
        Ok(t) => t,
        Err(e) => {
            record.status = "failed".into();
            record.error = Some(format!("Coding agent failed: {e}"));
            record.updated_at = now_iso();
            save_record(&db, &record)?;
            return Ok(record);
        }
    };
    record.agent_summary = Some(agent_text.chars().take(2000).collect());
    let (digest_after, _) = compute_source_digest(&root)?;
    if digest_after == base_rev.source_digest {
        record.status = "failed".into();
        record.error = Some("Agent finished without modifying any tracked composition source file".into());
        record.updated_at = now_iso();
        save_record(&db, &record)?;
        return Ok(record);
    }
    let result_rev = create_source_checkpoint(
        &db,
        &super::studio_root(&paths),
        &project_id,
        &format!("AI refinement {record_id}"),
        true,
    )?;
    let diff = source_diff(&db, &project_id, &base_rev.id, &result_rev.id)?;
    if diff.changed_files.is_empty() {
        record.status = "failed".into();
        record.error = Some("Detected source digest change but computed source diff is empty".into());
        record.updated_at = now_iso();
        save_record(&db, &record)?;
        return Ok(record);
    }
    record.result_revision_id = Some(result_rev.id.clone());
    record.changed_files = diff.changed_files.iter().map(|c| format!("{} ({})", c.path, c.change)).collect();
    record.source_diff = diff.diff.clone();
    record.status = "agent_ran".into();
    record.updated_at = now_iso();
    save_record(&db, &record)?;

    // Validate the edited composition with the existing engine adapter (never bypassed).
    let adapters = engine_registry(&paths);
    let adapter = adapters
        .get(&project.engine_id)
        .ok_or_else(|| AppError::Validation(format!("Engine adapter '{}' not available", project.engine_id)))?;
    let validation = tokio::task::spawn_blocking({
        let adapter = Arc::clone(&adapter);
        let root = root.clone();
        move || adapter.validate_project(&root)
    })
    .await
    .map_err(|e| AppError::Internal(format!("Validation worker failed: {e}")))?;
    match validation {
        Ok(v) => {
            record.validation_after = Some(serde_json::to_value(&v)?);
            if !v.valid {
                record.status = "validation_failed".into();
                record.error = Some(format!("Engine validation failed: {}", v.errors.join("; ")));
                record.updated_at = now_iso();
                save_record(&db, &record)?;
                return Ok(record);
            }
        }
        Err(e) => {
            record.status = "validation_failed".into();
            record.error = Some(format!("Engine validation error: {e}"));
            record.updated_at = now_iso();
            save_record(&db, &record)?;
            return Ok(record);
        }
    }
    if !auto_render {
        record.status = "validated".into();
        record.updated_at = now_iso();
        save_record(&db, &record)?;
        return Ok(record);
    }
    studio_check_cancel(Some(cancel.as_ref()))?;

    // Request a real draft render through the existing engine render pipeline.
    let render_db = Arc::clone(&db);
    let project_clone = project.clone();
    let adapter_for_render = Arc::clone(&adapter);
    let job = renders
        .start_render(
            adapter_for_render,
            Arc::clone(&render_db),
            project_clone.id.clone(),
            root.clone(),
            "draft".into(),
            |_ev| {},
        )
        .await?;
    let wait_timeout = Duration::from_secs((budget.max_runtime_ms / 1000).clamp(60, 1800));
    if let Err(e) = wait_for_render(&db, &renders, &job.id, &cancel, wait_timeout).await {
        record.status = if cancel.load(Ordering::SeqCst) { "cancelled".into() } else { "failed".into() };
        record.error = Some(format!("Draft render failed: {e}"));
        record.updated_at = now_iso();
        save_record(&db, &record)?;
        return Ok(record);
    }
    record.result_artifact_id = Some(job.id.clone());
    record.status = "rendered".into();
    record.updated_at = now_iso();
    save_record(&db, &record)?;

    // After review: technical always; configured multimodal reviewer when available/budgeted.
    let after_artifact = studio_artifact(&db, &project_id, &job.id)?;
    let mut after_report = inspect_render(
        &db,
        &paths,
        &project,
        Some(&after_artifact.id),
        "refinement_verify",
        &budget,
        Some(cancel.as_ref()),
    )?;
    if let Some(rp) = reviewer_profile.clone() {
        let model = reviewer_model_id.clone();
        let cap = detect_model_capabilities(&rp, model.as_deref().unwrap_or(""), load_capability_overrides(&paths.data_dir).as_ref());
        if cap.image_input && cap.image_delivery == "image_attachments" {
            match run_studio_agent_review(
                Arc::clone(&db),
                Arc::clone(&paths),
                Arc::clone(&secrets),
                rp,
                model,
                project_id.clone(),
                Some(after_artifact.id.clone()),
                budget.clone(),
                "verify_refinement".into(),
                Some("Review the revised rendered result and report whether the targeted defects were fixed; keep findings specific and evidence-based.".into()),
                None,
                false,
                Arc::clone(&cancel),
            )
            .await
            {
                Ok(reviewed) => {
                    after_report = reviewed;
                    record.reviewer_profile_id = after_report.reviewer_profile_id.clone();
                    record.reviewer_model_id = after_report.reviewer_model_id.clone();
                }
                Err(e) => {
                    after_report.limitations.push(format!("After-refinement multimodal reviewer failed; technical verification used: {e}"));
                }
            }
        } else {
            after_report.limitations.push("Configured reviewer cannot receive image attachments; technical verification used without visual review claim.".into());
        }
    }
    record.after_report_id = Some(after_report.report_id.clone());

    // Verify targeted findings against the actual after report
    let before_keys: std::collections::BTreeSet<String> = report
        .findings
        .iter()
        .filter(|f| f.status == "open")
        .filter_map(|f| f.key.clone().or_else(|| Some(format!("id:{}", f.id))))
        .collect();
    let after_keys: std::collections::BTreeSet<String> = after_report
        .findings
        .iter()
        .filter(|f| f.status == "open")
        .filter_map(|f| f.key.clone().or_else(|| Some(format!("id:{}", f.id))))
        .collect();
    let targeted_keys: Vec<String> = report
        .findings
        .iter()
        .filter(|f| plan.target_finding_ids.iter().any(|id| id == &f.id))
        .map(|f| f.key.clone().unwrap_or_else(|| format!("id:{}", f.id)))
        .collect();
    let resolved_keys: Vec<String> = targeted_keys.iter().filter(|k| !after_keys.contains(*k)).cloned().collect();
    let remaining_keys: Vec<String> = targeted_keys.iter().filter(|k| after_keys.contains(*k)).cloned().collect();
    let new_finding_ids: Vec<String> = after_report
        .findings
        .iter()
        .filter(|f| f.status == "open")
        .filter(|f| matches!(f.severity, StudioSeverity::Critical | StudioSeverity::Major))
        .filter(|f| {
            let k = f.key.clone().unwrap_or_else(|| format!("id:{}", f.id));
            !before_keys.contains(&k)
        })
        .map(|f| f.id.clone())
        .collect();
    let mut checks = build_studio_checks(&targeted_keys, &report, &after_report);
    if let Some(before_artifact_id) = base_artifact_id.as_deref() {
        let rep_time = report
            .findings
            .iter()
            .filter(|f| plan.target_finding_ids.iter().any(|id| id == &f.id))
            .filter_map(|f| f.timestamp_us)
            .find(|t| *t >= 0)
            .unwrap_or(0);
        if let Ok(cmp) = compare_renders(&db, &paths, &project, before_artifact_id, &after_artifact.id, Some(rep_time), &budget, Some(cancel.as_ref())) {
            checks.push(StudioImprovementCheck {
                name: "rendered_pixels_changed".into(),
                before: json!(0.0),
                after: json!(cmp.mean_absolute_pixel_diff),
                improved: cmp.mean_absolute_pixel_diff > 0.5,
                note: format!(
                    "Mean absolute pixel difference {:.2}/255 at {:.2}s (changed pixels {:.3}); confirms rendered output changed, not aesthetic quality",
                    cmp.mean_absolute_pixel_diff,
                    cmp.timestamp_us as f64 / 1_000_000.0,
                    cmp.changed_pixel_ratio
                ),
            });
        }
    }
    let improvement_detected = !resolved_keys.is_empty() || checks.iter().any(|c| c.improved);
    let objective_verified = !targeted_keys.is_empty()
        && resolved_keys.len() == targeted_keys.len()
        && new_finding_ids.is_empty();
    record.verification = Some(StudioVerificationSummary {
        targeted_finding_ids: plan.target_finding_ids.clone(),
        targeted_finding_keys: targeted_keys,
        resolved_keys,
        remaining_keys,
        new_finding_ids,
        improvement_checks: checks,
        objective_verified,
        improvement_detected,
        notes: vec![
            "Verification compares objective findings and rendered measurements before/after the actual revised source and render; it does not prove subjective beauty.".into(),
            format!(
                "Changed source files: {}. Validation: {}.",
                record.changed_files.join(", "),
                if record.validation_after.as_ref().and_then(|v| v.get("valid")).and_then(|v| v.as_bool()).unwrap_or(false) { "valid" } else { "invalid" }
            ),
        ],
    });
    record.status = if objective_verified {
        "verified".into()
    } else if improvement_detected {
        "partial".into()
    } else {
        "no_improvement".into()
    };
    let _ = started;
    record.updated_at = now_iso();
    save_record(&db, &record)?;
    Ok(record)
}

pub fn revert_studio_refinement(
    db: &Database,
    paths: &AppPaths,
    project_id: &str,
    record_id: &str,
) -> AppResult<StudioRefinementRecord> {
    let mut record = get_refinement(db, project_id, record_id)?;
    if record.status == "reverted" {
        return Err(AppError::Validation("Refinement is already reverted".into()));
    }
    let Some(result_rev_id) = record.result_revision_id.clone() else {
        return Err(AppError::Validation("Refinement has no result source revision to revert".into()));
    };
    let project = studio_project(db, project_id)?;
    let root = fs::canonicalize(&project.root_path)?;
    let (current_digest, _) = compute_source_digest(&root)?;
    let latest = latest_source_revision(db, project_id)?
        .ok_or_else(|| AppError::NotFound("No source revision history".into()))?;
    if current_digest != latest.source_digest {
        return Err(AppError::Conflict(format!(
            "SOURCE_CONFLICT: project files were modified manually after the refinement (current digest {}, latest recorded {}). Refusing to overwrite newer changes.",
            &current_digest[..12],
            &latest.source_digest[..12]
        )));
    }
    let _ = result_rev_id;
    let restored = restore_source_revision(
        db,
        &super::studio_root(paths),
        project_id,
        &record.base_revision_id,
        &format!("Revert refinement {record_id}"),
    )?;
    record.status = "reverted".into();
    record.reverted_at = Some(now_iso());
    record.updated_at = now_iso();
    save_record(db, &record)?;
    let _ = restored;
    Ok(record)
}

pub fn accept_studio_revision(
    db: &Database,
    project_id: &str,
    record_id: &str,
) -> AppResult<StudioRefinementRecord> {
    let mut record = get_refinement(db, project_id, record_id)?;
    if record.status == "accepted" {
        return Ok(record);
    }
    if record.status == "reverted" || record.status == "failed" || record.status == "no_improvement" || record.status == "validation_failed" {
        return Err(AppError::Validation(format!(
            "Cannot accept refinement in status '{}'; verify improvement first",
            record.status
        )));
    }
    if record.status == "planned" || record.status == "agent_ran" || record.status == "rendered" {
        return Err(AppError::Validation(
            "Verify the refinement result before accepting".into(),
        ));
    }
    record.status = "accepted".into();
    record.accepted_at = Some(now_iso());
    record.updated_at = now_iso();
    save_record(db, &record)?;
    Ok(record)
}

pub fn revision_source_diff(
    db: &Database,
    project_id: &str,
    record_id: &str,
) -> AppResult<SourceDiffResult> {
    let record = get_refinement(db, project_id, record_id)?;
    let result_rev = record
        .result_revision_id
        .as_deref()
        .ok_or_else(|| AppError::NotFound("Refinement has no result revision yet".into()))?;
    source_diff(db, project_id, &record.base_revision_id, result_rev)
}

/// Bounded autonomous review -> plan -> refine -> verify loop.
#[allow(clippy::too_many_arguments)]
pub async fn run_studio_refinement_controller(
    db: Arc<Database>,
    paths: Arc<AppPaths>,
    secrets: Arc<SecretStore>,
    renders: Arc<RenderManager>,
    project_id: String,
    mode: String,
    instructions_override: Option<String>,
    coding_profile_id: String,
    coding_model_id: Option<String>,
    reviewer_profile_id: Option<String>,
    reviewer_model_id: Option<String>,
    budget: StudioReviewBudget,
    cancel: Arc<AtomicBool>,
) -> AppResult<StudioRefinementOutcome> {
    let started = Instant::now();
    let project = studio_project(&db, &project_id)?;
    let engine_id = project.engine_id.clone();
    let mut refinements = Vec::new();
    let mut iterations = 0u32;
    let mut stopped_reason = "completed".to_string();
    let mut cancelled = false;
    let mut final_report_id: Option<String> = None;
    let mut agent_calls = 0u32;
    let max_passes = if mode == "suggest_fixes" { 1 } else { budget.max_refinement_iterations.clamp(1, 5) };
    for pass in 0..max_passes {
        if cancel.load(Ordering::SeqCst) {
            cancelled = true;
            stopped_reason = "cancelled".into();
            break;
        }
        if started.elapsed().as_millis() as u64 > budget.max_runtime_ms {
            stopped_reason = "budget_runtime_exhausted".into();
            break;
        }
        if started.elapsed().as_millis() as u64 > budget.max_runtime_ms {
            stopped_reason = "budget_runtime_exhausted".into();
            break;
        }
        if agent_calls >= budget.max_agent_calls {
            stopped_reason = "budget_agent_calls_exhausted".into();
            break;
        }
        iterations += 1;
        // Ensure fresh technical review of current source/render
        let fresh_project = studio_project(&db, &project_id)?;
        let root = fs::canonicalize(&fresh_project.root_path)?;
        let (digest_now, _) = compute_source_digest(&root)?;
        let report = match latest_report(&db, &project_id)? {
            Some(r) if r.source_digest == digest_now => r,
            _ => {
                let artifact = require_artifact(&db, &project_id, None)?;
                inspect_render(&db, &paths, &fresh_project, Some(&artifact.id), &mode, &budget, Some(cancel.as_ref()))?
            }
        };
        final_report_id = Some(report.report_id.clone());
        if mode == "review_only" {
            stopped_reason = "review_only_complete".into();
            break;
        }
        let plan = match create_studio_refinement_plan(
            &db,
            &paths,
            &fresh_project,
            Some(&report.report_id),
            None,
            instructions_override.as_deref(),
        ) {
            Ok(p) => p,
            Err(AppError::Validation(_)) => {
                stopped_reason = "no_actionable_findings".into();
                break;
            }
            Err(AppError::Conflict(msg)) if msg.starts_with("SOURCE_CONFLICT") => {
                stopped_reason = format!("source_conflict: {msg}");
                break;
            }
            Err(e) => return Err(e),
        };
        if mode == "suggest_fixes" {
            stopped_reason = format!("plan_ready:{}", plan.plan_id);
            break;
        }
        agent_calls += 1;
        let record = run_studio_refinement(
            Arc::clone(&db),
            Arc::clone(&paths),
            Arc::clone(&secrets),
            Arc::clone(&renders),
            project_id.clone(),
            Some(plan.plan_id.clone()),
            None,
            coding_profile_id.clone(),
            coding_model_id.clone(),
            reviewer_profile_id.clone(),
            reviewer_model_id.clone(),
            mode.clone(),
            true,
            budget.clone(),
            Arc::clone(&cancel),
        )
        .await?;
        let mut record = record;
        if record.after_report_id.is_some() && record.reviewer_profile_id.is_some() {
            agent_calls += 1;
        }
        if record.status == "verified" {
            let accepted = accept_studio_revision(&db, &project_id, &record.id).unwrap_or_else(|_| record.clone());
            record = accepted;
            refinements.push(record);
            // Continue if more actionable findings remain and budget allows
            if pass + 1 >= max_passes {
                stopped_reason = "iteration_limit_reached".into();
            } else if let Some(last_report) = latest_report(&db, &project_id)? {
                final_report_id = Some(last_report.report_id.clone());
                let more = last_report
                    .findings
                    .iter()
                    .any(|f| f.status == "open" && f.classification == "objective" && f.severity != StudioSeverity::Suggestion && (f.suggested_correction.is_some() || !f.evidence.is_empty()));
                if !more {
                    stopped_reason = "targeted_findings_resolved".into();
                    break;
                }
            }
        } else if record.status == "partial" {
            stopped_reason = "partial_improvement_requires_user_review".into();
            refinements.push(record);
            break;
        } else {
            // Failed, validation failed, no measurable improvement: automatically restore base source.
            if record.result_revision_id.is_some() {
                match revert_studio_refinement(&db, &paths, &project_id, &record.id) {
                    Ok(reverted) => record = reverted,
                    Err(e) => {
                        record.error = Some(format!(
                            "{}; automatic revert failed: {e}",
                            record.error.clone().unwrap_or_default()
                        ));
                    }
                }
            }
            stopped_reason = match record.status.as_str() {
                "cancelled" => "cancelled".into(),
                "validation_failed" => "validation_failed_reverted".into(),
                "no_improvement" => "no_measurable_improvement_reverted".into(),
                "reverted" => "no_measurable_improvement_reverted".into(),
                _ => "refinement_failed_reverted".into(),
            };
            if record.status == "cancelled" {
                cancelled = true;
            }
            refinements.push(record);
            break;
        }
    }
    let latest_rev = latest_source_revision(&db, &project_id)?.map(|r| r.id);
    Ok(StudioRefinementOutcome {
        project_id,
        engine_id,
        mode,
        iterations,
        refinements,
        stopped_reason,
        final_source_revision_id: latest_rev,
        final_report_id,
        cancelled,
    })
}
