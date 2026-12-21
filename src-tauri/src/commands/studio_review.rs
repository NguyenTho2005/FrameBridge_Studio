//! Tauri commands for HyperFrames / RAEA AI Visual Review and source refinement.
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::studio_review::analysis::{get_report, latest_report, list_reports};
use crate::studio_review::refine::{
    accept_studio_revision, create_studio_refinement_plan, get_refinement, list_refinements,
    revert_studio_refinement, revision_source_diff, run_studio_agent_review_with_attachments,
    run_studio_refinement, run_studio_refinement_controller,
};
use crate::studio_review::sources::{describe_working_source, source_diff};
use crate::studio_review::tools::{invoke_studio_tool, studio_capabilities, StudioToolContext};
use crate::studio_review::{
    artifact_data_url, begin_studio_review, cancel_studio_review, studio_project,
    StudioQualityReport, StudioRefinementPlan, StudioRefinementRecord, StudioReviewBudget,
    StudioSourceRevision,
};
use serde_json::{json, Value};
use std::sync::Arc;
use tauri::State;

fn tool_ctx(state: &State<'_, AppState>) -> StudioToolContext {
    StudioToolContext {
        db: Arc::clone(&state.db),
        paths: Arc::clone(&state.paths),
        secrets: Arc::clone(&state.secrets),
        renders: Arc::clone(&state.renders),
    }
}

#[tauri::command]
pub fn studio_review_capabilities(
    state: State<'_, AppState>,
    project_id: Option<String>,
    profile_id: Option<String>,
    model_id: Option<String>,
) -> AppResult<Value> {
    let ctx = tool_ctx(&state);
    let caps = studio_capabilities(&ctx, project_id.as_deref());
    let model_cap = match profile_id.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(pid) => {
            let profile = state.db.get_agent_profile(pid, &state.secrets)?;
            profile.map(|p| {
                crate::modality::detect_model_capabilities(
                    &p,
                    model_id.as_deref().unwrap_or(""),
                    crate::modality::load_capability_overrides(&state.paths.data_dir).as_ref(),
                )
            })
        }
        None => None,
    };
    Ok(json!({ "studio": caps, "model": model_cap }))
}

#[tauri::command]
pub fn studio_review_artifact_data_url(
    state: State<'_, AppState>,
    project_id: String,
    artifact_path: String,
) -> AppResult<String> {
    artifact_data_url(&state.paths, &project_id, &artifact_path)
}

#[tauri::command]
pub async fn studio_review_invoke_tool(
    state: State<'_, AppState>,
    tool_name: String,
    args: Value,
) -> AppResult<Value> {
    let ctx = tool_ctx(&state);
    tokio::task::spawn_blocking(move || invoke_studio_tool(&ctx, &tool_name, &args))
        .await
        .map_err(|e| AppError::Internal(format!("Studio review tool task failed: {e}")))?
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn studio_review_run_agent(
    state: State<'_, AppState>,
    project_id: String,
    agent_profile_id: String,
    model_id: Option<String>,
    artifact_id: Option<String>,
    mode: Option<String>,
    budget: Option<Value>,
    prompt: Option<String>,
    focus_timestamp_us: Option<i64>,
    allow_text_only: Option<bool>,
    attachments: Option<Vec<String>>,
    attachment_names: Option<std::collections::HashMap<String, String>>,
) -> AppResult<StudioQualityReport> {
    let profile = state
        .db
        .get_agent_profile(&agent_profile_id, &state.secrets)?
        .ok_or_else(|| AppError::NotFound("Agent profile not found".into()))?;
    let delivery = crate::attachments::prepare_delivery(
        &state, crate::attachments::AttachmentWorkspace::Studio, &project_id,
        attachments.unwrap_or_default(), attachment_names.unwrap_or_default(),
        Some(&profile), model_id.as_deref(),
    ).await?;
    let cancel = begin_studio_review(&project_id);
    run_studio_agent_review_with_attachments(
        Arc::clone(&state.db),
        Arc::clone(&state.paths),
        Arc::clone(&state.secrets),
        profile,
        model_id,
        project_id,
        artifact_id,
        StudioReviewBudget::from_value(budget.as_ref()),
        mode.unwrap_or_else(|| "review_only".into()),
        prompt,
        focus_timestamp_us,
        allow_text_only.unwrap_or(false),
        cancel,
        Some(delivery),
    )
    .await
}

#[tauri::command]
pub fn studio_review_get_report(
    state: State<'_, AppState>,
    project_id: String,
    report_id: Option<String>,
) -> AppResult<StudioQualityReport> {
    let project = studio_project(&state.db, &project_id)?;
    match report_id {
        Some(id) => get_report(&state.db, &id),
        None => latest_report(&state.db, &project.id)?
            .ok_or_else(|| AppError::NotFound("No studio review report exists for this project yet".into())),
    }
}

#[tauri::command]
pub fn studio_review_list_reports(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<Vec<StudioQualityReport>> {
    list_reports(&state.db, &project_id)
}

#[tauri::command]
pub fn studio_review_list_artifacts(state: State<'_, AppState>, project_id: String) -> AppResult<Vec<Value>> {
    state.db.studio_list_artifacts(&project_id)
}

#[tauri::command]
pub fn studio_review_list_revisions(state: State<'_, AppState>, project_id: String) -> AppResult<Vec<Value>> {
    state.db.studio_list_source_revisions(&project_id)
}

#[tauri::command]
pub fn studio_review_working_source(state: State<'_, AppState>, project_id: String) -> AppResult<Value> {
    describe_working_source(&state.db, &project_id)
}

#[tauri::command]
pub fn studio_review_list_refinements(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<Vec<StudioRefinementRecord>> {
    list_refinements(&state.db, &project_id)
}

#[tauri::command]
pub fn studio_review_get_refinement(
    state: State<'_, AppState>,
    project_id: String,
    refinement_id: String,
) -> AppResult<StudioRefinementRecord> {
    get_refinement(&state.db, &project_id, &refinement_id)
}

#[tauri::command]
pub fn studio_review_create_plan(
    state: State<'_, AppState>,
    project_id: String,
    report_id: Option<String>,
    finding_ids: Option<Vec<String>>,
    instructions: Option<String>,
) -> AppResult<StudioRefinementPlan> {
    let project = studio_project(&state.db, &project_id)?;
    create_studio_refinement_plan(
        &state.db,
        &state.paths,
        &project,
        report_id.as_deref(),
        finding_ids,
        instructions.as_deref(),
    )
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn studio_review_run_refinement(
    state: State<'_, AppState>,
    project_id: String,
    plan_id: Option<String>,
    instructions: Option<String>,
    coding_profile_id: String,
    coding_model_id: Option<String>,
    reviewer_profile_id: Option<String>,
    reviewer_model_id: Option<String>,
    mode: Option<String>,
    auto_render: Option<bool>,
    budget: Option<Value>,
) -> AppResult<StudioRefinementRecord> {
    let cancel = begin_studio_review(&project_id);
    run_studio_refinement(
        Arc::clone(&state.db),
        Arc::clone(&state.paths),
        Arc::clone(&state.secrets),
        Arc::clone(&state.renders),
        project_id,
        plan_id,
        instructions,
        coding_profile_id,
        coding_model_id,
        reviewer_profile_id,
        reviewer_model_id,
        mode.unwrap_or_else(|| "auto_fix_technical".into()),
        auto_render.unwrap_or(true),
        StudioReviewBudget::from_value(budget.as_ref()),
        cancel,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn studio_review_run_auto_refinement(
    state: State<'_, AppState>,
    project_id: String,
    instructions: Option<String>,
    coding_profile_id: String,
    coding_model_id: Option<String>,
    reviewer_profile_id: Option<String>,
    reviewer_model_id: Option<String>,
    mode: Option<String>,
    budget: Option<Value>,
) -> AppResult<crate::studio_review::refine::StudioRefinementOutcome> {
    let cancel = begin_studio_review(&project_id);
    run_studio_refinement_controller(
        Arc::clone(&state.db),
        Arc::clone(&state.paths),
        Arc::clone(&state.secrets),
        Arc::clone(&state.renders),
        project_id,
        mode.unwrap_or_else(|| "autonomous_refinement".into()),
        instructions,
        coding_profile_id,
        coding_model_id,
        reviewer_profile_id,
        reviewer_model_id,
        StudioReviewBudget::from_value(budget.as_ref()),
        cancel,
    )
    .await
}

#[tauri::command]
pub fn studio_review_revert(
    state: State<'_, AppState>,
    project_id: String,
    refinement_id: String,
) -> AppResult<StudioRefinementRecord> {
    revert_studio_refinement(&state.db, &state.paths, &project_id, &refinement_id)
}

#[tauri::command]
pub fn studio_review_accept(
    state: State<'_, AppState>,
    project_id: String,
    refinement_id: String,
) -> AppResult<StudioRefinementRecord> {
    accept_studio_revision(&state.db, &project_id, &refinement_id)
}

#[tauri::command]
pub fn studio_review_source_diff(
    state: State<'_, AppState>,
    project_id: String,
    refinement_id: Option<String>,
    from_revision_id: Option<String>,
    to_revision_id: Option<String>,
) -> AppResult<Value> {
    if let Some(rid) = refinement_id.as_deref() {
        return Ok(serde_json::to_value(revision_source_diff(&state.db, &project_id, rid)?)?);
    }
    let from = from_revision_id.ok_or_else(|| AppError::Validation("refinement_id or from_revision_id is required".into()))?;
    let to = to_revision_id.ok_or_else(|| AppError::Validation("to_revision_id is required".into()))?;
    Ok(serde_json::to_value(source_diff(&state.db, &project_id, &from, &to)?)?)
}

#[tauri::command]
pub fn studio_review_cancel(state: State<'_, AppState>, project_id: String) -> AppResult<bool> {
    let _ = studio_project(&state.db, &project_id)?;
    Ok(cancel_studio_review(&project_id))
}

#[allow(dead_code)]
pub fn revision_type_anchor(_: StudioSourceRevision) {}
