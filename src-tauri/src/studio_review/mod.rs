//! Engine-independent multimodal review and autonomous source refinement for the
//! HyperFrames and RAEA code-to-video workflows.
//!
//! Rendered frames are extracted from real registered render artifacts (never placeholders);
//! source edits are performed by existing configured coding agents inside authorized project
//! directories with lightweight source-only snapshots (no media duplication). NLE timeline
//! commands are never applied to code-to-video projects.
pub mod analysis;
pub mod observe;
pub mod refine;
pub mod sources;
pub mod tools;

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::paths::AppPaths;
use crate::video_editor::review::observe::{file_sha256, run_ffmpeg_cancellable, sha256_hex};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub const STUDIO_REVIEW_SCHEMA_VERSION: &str = "1.0";
pub const STUDIO_REVIEW_TOOL_VERSION: &str = "1.0";

// Per-project cancellation flags for studio review/refinement
static STUDIO_CANCEL: OnceLock<Mutex<std::collections::HashMap<String, Arc<AtomicBool>>>> = OnceLock::new();

pub fn studio_cancel_flag(project_id: &str) -> Arc<AtomicBool> {
    let map = STUDIO_CANCEL.get_or_init(Default::default);
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .entry(project_id.to_string())
        .or_insert_with(|| Arc::new(AtomicBool::new(false)))
        .clone()
}

pub fn begin_studio_review(project_id: &str) -> Arc<AtomicBool> {
    let flag = studio_cancel_flag(project_id);
    flag.store(false, Ordering::SeqCst);
    flag
}

pub fn cancel_studio_review(project_id: &str) -> bool {
    studio_cancel_flag(project_id).swap(true, Ordering::SeqCst) == false
}

pub fn studio_check_cancel(cancel: Option<&AtomicBool>) -> AppResult<()> {
    if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
        Err(AppError::Process("Studio review cancelled by user".into()))
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Shared store paths / helpers
// ---------------------------------------------------------------------------

pub fn studio_root(paths: &AppPaths) -> PathBuf {
    paths.data_dir.join("studio-review")
}

pub fn studio_root_from_db(db: &Database) -> PathBuf {
    db.db_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("studio-review")
}

pub fn project_cache_dir(paths: &AppPaths, project_id: &str) -> AppResult<PathBuf> {
    crate::paths::validate_clean_subpath(project_id)?;
    let dir = studio_root(paths).join("cache").join(project_id);
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn now_iso() -> String {
    Utc::now().to_rfc3339()
}

pub fn new_id(prefix: &str) -> String {
    format!("{prefix}_{}", uuid::Uuid::new_v4().simple())
}

// ---------------------------------------------------------------------------
// Schemas
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioReviewBudget {
    pub max_refinement_iterations: u32,
    pub max_agent_calls: u32,
    pub max_observed_frames: u32,
    pub max_review_max_edge: u32,
    pub max_runtime_ms: u64,
    pub max_temp_disk_mb: u32,
    pub max_tokens: Option<u64>,
}

impl Default for StudioReviewBudget {
    fn default() -> Self {
        Self {
            max_refinement_iterations: 2,
            max_agent_calls: 4,
            max_observed_frames: 18,
            max_review_max_edge: 480,
            max_runtime_ms: 600_000,
            max_temp_disk_mb: 512,
            max_tokens: None,
        }
    }
}

impl StudioReviewBudget {
    pub fn from_value(v: Option<&Value>) -> Self {
        let mut b = Self::default();
        if let Some(obj) = v {
            if let Some(x) = obj.get("maxRefinementIterations").and_then(|x| x.as_u64()) {
                b.max_refinement_iterations = x.clamp(1, 5) as u32;
            }
            if let Some(x) = obj.get("maxAgentCalls").and_then(|x| x.as_u64()) {
                b.max_agent_calls = x.clamp(0, 10) as u32;
            }
            if let Some(x) = obj.get("maxObservedFrames").and_then(|x| x.as_u64()) {
                b.max_observed_frames = x.clamp(4, 48) as u32;
            }
            if let Some(x) = obj.get("maxReviewMaxEdge").and_then(|x| x.as_u64()) {
                b.max_review_max_edge = x.clamp(160, 1280) as u32;
            }
            if let Some(x) = obj.get("maxRuntimeMs").and_then(|x| x.as_u64()) {
                b.max_runtime_ms = x.clamp(10_000, 7_200_000);
            }
            if let Some(x) = obj.get("maxTempDiskMb").and_then(|x| x.as_u64()) {
                b.max_temp_disk_mb = x.clamp(32, 4096) as u32;
            }
            b.max_tokens = obj.get("maxTokens").and_then(|x| x.as_u64());
        }
        b
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioSourceRevision {
    pub id: String,
    pub project_id: String,
    pub parent_id: Option<String>,
    pub label: String,
    pub source_digest: String,
    /// { "snapshotDir": "...", "files": [{ "path", "sha256", "size" }], "scope": "..." }
    pub manifest: Value,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioRenderArtifact {
    pub id: String,
    pub project_id: String,
    pub engine_id: String,
    pub quality: String,
    pub render_job_id: Option<String>,
    pub output_path: Option<String>,
    pub source_revision_id: Option<String>,
    pub source_digest: String,
    pub status: String,
    pub error: Option<String>,
    pub created_at: String,
    pub finished_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioObservation {
    pub id: String,
    pub project_id: String,
    pub engine_id: String,
    pub source_revision: String,
    pub source_digest: String,
    pub render_job_id: Option<String>,
    pub render_artifact_id: String,
    pub timestamp_us: i64,
    pub range_end_us: Option<i64>,
    pub resolution: String,
    pub frame_width: u32,
    pub frame_height: u32,
    /// "frame" | "contact_sheet" | "segment" | "audio_segment" | "metadata" | "export_frame"
    pub observation_type: String,
    pub capture_status: String,
    pub observation_source: String,
    pub artifact_path: String,
    pub artifact_sha256: String,
    pub preview_quality: String,
    /// True when current project source digest differs from the render artifact's source revision.
    pub stale: bool,
    pub observed_at: String,
    pub frame_times_us: Vec<i64>,
    pub frame_count: u32,
    pub metadata: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StudioSeverity {
    Critical,
    Major,
    Minor,
    Suggestion,
}

impl StudioSeverity {
    pub fn rank(&self) -> u8 {
        match self {
            StudioSeverity::Critical => 0,
            StudioSeverity::Major => 1,
            StudioSeverity::Minor => 2,
            StudioSeverity::Suggestion => 3,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioFinding {
    pub id: String,
    pub key: Option<String>,
    pub project_id: String,
    pub engine_id: String,
    pub source_revision: String,
    pub render_artifact_id: String,
    pub category: String,
    pub severity: StudioSeverity,
    pub confidence: Option<f64>,
    /// "objective" | "subjective" | "heuristic"
    pub classification: String,
    pub timestamp_us: Option<i64>,
    pub range_start_us: Option<i64>,
    pub range_end_us: Option<i64>,
    pub observation_refs: Vec<String>,
    pub description: String,
    pub evidence: Vec<String>,
    pub affected_scene: Option<String>,
    pub source_files: Vec<String>,
    pub suggested_correction: Option<String>,
    pub expected_impact: Option<String>,
    pub required_capabilities: Vec<String>,
    /// "open" | "verified_fixed" | "dismissed" | "unverified"
    pub status: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StudioResourceUsage {
    pub observed_frames: u32,
    pub agent_calls: u32,
    pub renders_requested: u32,
    pub elapsed_ms: u64,
    pub temp_disk_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioQualityReport {
    pub report_id: String,
    pub schema_version: String,
    pub project_id: String,
    pub engine_id: String,
    pub source_revision_id: String,
    pub source_digest: String,
    pub render_artifact_id: String,
    pub created_at: String,
    pub mode: String,
    /// "technical_only" | "multimodal_completed" | "multimodal_failed" | "technical_text_only"
    pub visual_review_status: String,
    pub reviewer_profile_id: Option<String>,
    pub reviewer_model_id: Option<String>,
    pub observations: Vec<StudioObservation>,
    pub findings: Vec<StudioFinding>,
    pub measurements: Value,
    pub limitations: Vec<String>,
    pub budget: StudioReviewBudget,
    pub resource_usage: StudioResourceUsage,
    pub status: String,
}

impl StudioQualityReport {
    pub fn open_findings(&self) -> Vec<&StudioFinding> {
        self.findings.iter().filter(|f| f.status == "open").collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioImprovementCheck {
    pub name: String,
    pub before: Value,
    pub after: Value,
    pub improved: bool,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioVerificationSummary {
    pub targeted_finding_ids: Vec<String>,
    pub targeted_finding_keys: Vec<String>,
    pub resolved_keys: Vec<String>,
    pub remaining_keys: Vec<String>,
    pub new_finding_ids: Vec<String>,
    pub improvement_checks: Vec<StudioImprovementCheck>,
    pub objective_verified: bool,
    pub improvement_detected: bool,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioRefinementPlan {
    pub plan_id: String,
    pub project_id: String,
    pub engine_id: String,
    pub base_revision_id: String,
    pub report_id: String,
    pub target_finding_ids: Vec<String>,
    pub target_finding_keys: Vec<String>,
    pub corrective_instructions: String,
    pub expected_impact: String,
    pub status: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioRefinementRecord {
    pub id: String,
    pub project_id: String,
    pub engine_id: String,
    pub plan_id: String,
    pub base_revision_id: String,
    pub result_revision_id: Option<String>,
    pub base_artifact_id: Option<String>,
    pub result_artifact_id: Option<String>,
    pub before_report_id: Option<String>,
    pub after_report_id: Option<String>,
    pub coding_profile_id: Option<String>,
    pub coding_model_id: Option<String>,
    pub reviewer_profile_id: Option<String>,
    pub reviewer_model_id: Option<String>,
    pub changed_files: Vec<String>,
    pub source_diff: String,
    pub validation_before: Option<Value>,
    pub validation_after: Option<Value>,
    pub verification: Option<StudioVerificationSummary>,
    /// "planned" | "agent_ran" | "validation_failed" | "rendered" | "verified" | "partial"
    /// | "no_improvement" | "failed" | "reverted" | "accepted" | "cancelled"
    pub status: String,
    pub error: Option<String>,
    pub agent_summary: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub reverted_at: Option<String>,
    pub accepted_at: Option<String>,
    pub automatic: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioCapabilities {
    pub schema_version: String,
    pub tool_api_version: String,
    pub engine_id: String,
    pub engine_installed: bool,
    pub engine_version: Option<String>,
    pub ffmpeg_available: bool,
    pub ffprobe_available: bool,
    pub ocr_available: bool,
    pub modes: Vec<String>,
    pub tools: Vec<Value>,
    pub supported_observation_types: Vec<String>,
    pub rendering_engine: String,
    pub partial_render_supported: bool,
    pub notes: Vec<String>,
}

// ---------------------------------------------------------------------------
// Project / artifact helpers
// ---------------------------------------------------------------------------

pub fn studio_project(db: &Database, project_id: &str) -> AppResult<crate::db::models::Project> {
    db.get_project(project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))
}

pub fn studio_artifact(db: &Database, project_id: &str, artifact_id: &str) -> AppResult<StudioRenderArtifact> {
    let raw = db
        .studio_get_artifact(artifact_id)?
        .ok_or_else(|| AppError::NotFound(format!("Render artifact '{artifact_id}' not found")))?;
    let artifact: StudioRenderArtifact = serde_json::from_value(raw)?;
    if artifact.project_id != project_id {
        return Err(AppError::PermissionDenied(
            "Render artifact belongs to a different project".into(),
        ));
    }
    Ok(artifact)
}

pub fn latest_completed_artifact(db: &Database, project_id: &str) -> AppResult<Option<StudioRenderArtifact>> {
    for raw in db.studio_list_artifacts(project_id)? {
        if let Ok(a) = serde_json::from_value::<StudioRenderArtifact>(raw) {
            if a.status == "completed"
                && a.output_path
                    .as_deref()
                    .is_some_and(|p| Path::new(p).is_file())
            {
                return Ok(Some(a));
            }
        }
    }
    Ok(None)
}

pub fn require_artifact(
    db: &Database,
    project_id: &str,
    artifact_id: Option<&str>,
) -> AppResult<StudioRenderArtifact> {
    let artifact = match artifact_id {
        Some(id) if !id.trim().is_empty() => studio_artifact(db, project_id, id)?,
        _ => latest_completed_artifact(db, project_id)?.ok_or_else(|| {
            AppError::NotFound(
                "No completed render artifact is registered for this project yet. Render a draft first (render artifacts are recorded automatically)."
                    .into(),
            )
        })?,
    };
    if artifact.status != "completed" {
        return Err(AppError::Validation(format!(
            "Render artifact '{}' is not completed (status: {})",
            artifact.id, artifact.status
        )));
    }
    let output = artifact
        .output_path
        .as_deref()
        .ok_or_else(|| AppError::Validation("Render artifact has no output path".into()))?;
    if !Path::new(output).is_file() {
        return Err(AppError::NotFound(format!(
            "Rendered output file is missing: {output}"
        )));
    }
    Ok(artifact)
}

pub fn artifact_is_stale(_db: &Database, project: &crate::db::models::Project, artifact: &StudioRenderArtifact) -> bool {
    let root = match Path::new(&project.root_path).canonicalize() {
        Ok(r) => r,
        Err(_) => return true,
    };
    match sources::compute_source_digest(&root) {
        Ok((digest, _)) => digest != artifact.source_digest,
        Err(_) => true,
    }
}

pub fn probe_video_meta(path: &Path) -> AppResult<Value> {
    let ffprobe = crate::paths::resolve_executable("ffprobe")
        .ok_or_else(|| AppError::Unavailable("ffprobe not installed".into()))?;
    let output = Command::new(ffprobe)
        .args([
            "-v", "error",
            "-show_entries",
            "format=duration,size,bit_rate:stream=index,codec_type,codec_name,width,height,r_frame_rate,avg_frame_rate,sample_rate,channels,duration",
            "-of", "json",
        ])
        .arg(path)
        .stdin(std::process::Stdio::null())
        .output()?;
    if !output.status.success() {
        return Err(AppError::Process("ffprobe failed to inspect rendered video".into()));
    }
    let val: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|_| json!({}));
    let streams = val.get("streams").and_then(|s| s.as_array()).cloned().unwrap_or_default();
    let video = streams.iter().find(|s| s.get("codec_type").and_then(|v| v.as_str()) == Some("video")).cloned().unwrap_or(Value::Null);
    let audio = streams.iter().find(|s| s.get("codec_type").and_then(|v| v.as_str()) == Some("audio")).cloned().unwrap_or(Value::Null);
    let duration = val
        .pointer("/format/duration")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .or_else(|| video.get("duration").and_then(|v| v.as_str()).and_then(|s| s.parse::<f64>().ok()))
        .unwrap_or(0.0);
    Ok(json!({
        "durationSecs": duration,
        "sizeBytes": val.pointer("/format/size").and_then(|v| v.as_str()).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0),
        "bitRate": val.pointer("/format/bit_rate").and_then(|v| v.as_str()).and_then(|s| s.parse::<u64>().ok()),
        "video": video,
        "audio": audio,
        "width": video.get("width").and_then(|v| v.as_u64()).unwrap_or(0),
        "height": video.get("height").and_then(|v| v.as_u64()).unwrap_or(0),
        "hasAudio": audio.get("codec_type").is_some(),
    }))
}

pub fn artifact_data_url(paths: &AppPaths, project_id: &str, artifact_path: &str) -> AppResult<String> {
    let root = project_cache_dir(paths, project_id)?;
    let root_canon = fs::canonicalize(&root)?;
    let target = fs::canonicalize(artifact_path)?;
    if !target.starts_with(&root_canon) {
        // Also allow reading registered render output frames under project cache only
        return Err(AppError::PermissionDenied(
            "Artifact path is outside the authorized Studio review cache".into(),
        ));
    }
    let meta = fs::metadata(&target)?;
    if meta.len() > 2 * 1024 * 1024 {
        return Err(AppError::Validation("Artifact too large for inline preview".into()));
    }
    use base64::Engine;
    let bytes = fs::read(&target)?;
    let mime = match target.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => "image/jpeg",
    };
    Ok(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

// Expose engine registry helper for studio commands/tools.
pub fn engine_registry(paths: &AppPaths) -> crate::engines::EngineRegistry {
    crate::engines::EngineRegistry::load(&paths.custom_engines_dir)
}

#[allow(dead_code)]
pub fn file_hash(path: &Path) -> AppResult<String> {
    file_sha256(path)
}

#[allow(dead_code)]
pub fn digest_of(text: &str) -> String {
    sha256_hex(text.as_bytes())
}

#[allow(dead_code)]
pub fn run_ffmpeg(args: &[String], cancel: Option<&AtomicBool>, log: &Path) -> AppResult<()> {
    run_ffmpeg_cancellable(args, cancel, log)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::models::AgentProfile;
    use crate::paths::SecretStore;
    use crate::engines::RenderManager;
    use crate::studio_review::analysis::{inspect_render, latest_report};
    use crate::studio_review::sources::describe_working_source;
    use crate::studio_review::refine::{
        accept_studio_revision, create_studio_refinement_plan, revert_studio_refinement,
        run_studio_agent_review, run_studio_refinement, run_studio_refinement_controller,
    };
    use crate::studio_review::sources::{create_source_checkpoint, restore_source_revision};
    use crate::studio_review::tools::{
        invoke_studio_tool, render_project_blocking, studio_tool_definitions, StudioToolContext,
    };
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    fn have_ffmpeg() -> bool {
        crate::paths::resolve_executable("ffmpeg").is_some()
            && crate::paths::resolve_executable("ffprobe").is_some()
    }

    struct StudioFixture {
        tmp: PathBuf,
        paths: Arc<AppPaths>,
        db: Arc<Database>,
        secrets: Arc<SecretStore>,
        renders: Arc<RenderManager>,
        project: crate::db::models::Project,
        root: PathBuf,
        agent_log: PathBuf,
    }

    impl Drop for StudioFixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.tmp);
        }
    }

    fn write_exec(path: &Path, content: &str) {
        fs::write(path, content).unwrap();
        let mut perms = fs::metadata(path).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(path, perms).unwrap();
    }

    fn setup_engine_fixture(tag: &str, initial_color: &str) -> StudioFixture {
        let tmp = std::env::temp_dir().join(format!("fb_studio_review_{tag}_{}", uuid::Uuid::new_v4()));
        let root = tmp.join("project");
        fs::create_dir_all(&root).unwrap();
        let paths = Arc::new(AppPaths::from_roots(tmp.join("data"), tmp.join("config")).unwrap());
        let db = Arc::new(Database::open(&paths).unwrap());
        let secrets = Arc::new(SecretStore::new(paths.secrets_path.clone()));
        let renders = Arc::new(RenderManager::default());
        let render_script = tmp.join("render-engine.sh");
        write_exec(
            &render_script,
            &format!(
                "#!/bin/sh\ncolor=$(cat \"$1/color.txt\")\nffmpeg -v error -y -f lavfi -i \"color=c=${{color}}:s=320x180:d=1.3:r=24\" -c:v libx264 -preset ultrafast -pix_fmt yuv420p \"$2\"\n"
            ),
        );
        fs::write(
            paths.custom_engines_dir.join("testengine.json"),
            serde_json::to_string_pretty(&json!({
                "id": "testengine",
                "displayName": "Studio Review Fixture Engine",
                "executable": render_script.to_string_lossy(),
                "renderArgs": ["{project_dir}", "{output}"],
                "entryFile": "index.html"
            }))
            .unwrap(),
        )
        .unwrap();
        fs::write(root.join("color.txt"), initial_color).unwrap();
        fs::write(root.join("index.html"), "<!doctype html><html><body><h1>Fixture composition</h1></body></html>").unwrap();
        fs::write(root.join("notes.md"), "Original creative brief: clean flat-vector look.\n").unwrap();
        // Binary/media payload that must NOT be duplicated into source snapshots.
        let media = tmp.join("external-media.bin");
        fs::write(&media, vec![0u8; 4096]).unwrap();
        let _ = media;
        let now = now_iso();
        let project = crate::db::models::Project {
            id: uuid::Uuid::new_v4().to_string(),
            name: "Studio Review Fixture".into(),
            root_path: root.to_string_lossy().into_owned(),
            engine_id: "testengine".into(),
            agent_profile_id: None,
            model_id: None,
            selected_skills: vec![],
            archived: false,
            template_id: None,
            created_at: now.clone(),
            updated_at: now.clone(),
            last_opened_at: now,
        };
        db.insert_project(&project).unwrap();
        let agent_log = tmp.join("agent.log");
        StudioFixture { tmp, paths, db, secrets, renders, project, root, agent_log }
    }

    fn install_fake_coding_agent(fx: &StudioFixture, new_color: &str) -> AgentProfile {
        let script = fx.tmp.join("fake-coding.sh");
        write_exec(
            &script,
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" >> \"{}\"\nprintf '%s' '{}' > color.txt\nprintf '{{\"type\":\"text\",\"part\":{{\"text\":\"Updated color.txt to reduce excessive saturation.\"}}}}\\n'\n",
                fx.agent_log.display(),
                new_color
            ),
        );
        let now = now_iso();
        AgentProfile {
            deadline_policy: None,
            adapter_options: None,
            id: "coding-fixture".into(),
            name: "Fixture Coding Agent".into(),
            adapter_kind: "opencode".into(),
            executable_path: Some(script.to_string_lossy().into_owned()),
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
            created_at: now.clone(),
            updated_at: now,
        }
    }

    fn ctx(fx: &StudioFixture) -> StudioToolContext {
        StudioToolContext {
            db: Arc::clone(&fx.db),
            paths: Arc::clone(&fx.paths),
            secrets: Arc::clone(&fx.secrets),
            renders: Arc::clone(&fx.renders),
        }
    }

    #[test]
    fn studio_tool_registry_and_custom_engine_artifact_registration() {
        if !have_ffmpeg() { return; }
        let fx = setup_engine_fixture("registry", "0xFF00FF");
        let tools = studio_tool_definitions();
        let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
        for req in [
            "studio.get_project", "studio.get_engine_capabilities", "studio.capture_frame",
            "studio.capture_frame_sequence", "studio.capture_segment", "studio.generate_contact_sheet",
            "studio.inspect_render", "studio.analyze_audio", "studio.inspect_safe_areas",
            "studio.compare_renders", "studio.create_refinement_plan", "studio.create_source_checkpoint",
            "studio.validate_composition", "studio.request_draft_render", "studio.get_source_diff",
            "studio.restore_source_revision", "studio.accept_revision", "studio.cancel_review",
        ] {
            assert!(names.contains(&req), "missing studio tool {req}");
        }
        let caps = invoke_studio_tool(&ctx(&fx), "studio.get_capabilities", &json!({ "project_id": fx.project.id })).unwrap();
        assert_eq!(caps["engineId"], "testengine");
        assert_eq!(caps["engineInstalled"], true);
        assert_eq!(caps["partialRenderSupported"], false);
        assert_eq!(caps["schemaVersion"], "1.0");
        let rendered = invoke_studio_tool(
            &ctx(&fx),
            "studio.request_draft_render",
            &json!({ "project_id": fx.project.id, "quality": "draft" }),
        )
        .unwrap();
        assert_eq!(rendered["job"]["status"], "completed");
        let aid = rendered["artifactId"].as_str().unwrap();
        let artifact = super::studio_artifact(&fx.db, &fx.project.id, aid).unwrap();
        assert!(Path::new(artifact.output_path.as_deref().unwrap()).is_file());
        assert!(artifact.source_revision_id.is_some());
        let rev = sources::get_source_revision(&fx.db, artifact.source_revision_id.as_deref().unwrap()).unwrap();
        let files = rev.manifest["files"].as_array().unwrap();
        let paths: Vec<&str> = files.iter().filter_map(|f| f["path"].as_str()).collect();
        assert!(paths.contains(&"color.txt"));
        assert!(paths.contains(&"index.html"));
        assert!(!paths.iter().any(|p| p.ends_with(".mp4") || p.ends_with(".bin")), "source snapshot must exclude media binaries: {paths:?}");
        // Snapshot lives in app data, not inside project directory
        let snap = Path::new(rev.manifest["snapshotDir"].as_str().unwrap());
        assert!(snap.is_dir());
        assert!(!fx.root.join("source").exists());
        let val = invoke_studio_tool(&ctx(&fx), "studio.validate_composition", &json!({ "project_id": fx.project.id })).unwrap();
        assert_eq!(val["valid"], true);
    }

    #[test]
    fn studio_technical_review_observes_real_rendered_fixture_and_rejects_stale_or_invalid() {
        if !have_ffmpeg() { return; }
        let fx = setup_engine_fixture("analysis", "0xFF00FF");
        // Register a real rendered artifact via FFmpeg containing a black opening + clipped audio.
        let rev = create_source_checkpoint(&fx.db, &studio_root(&fx.paths), &fx.project.id, "Initial", false).unwrap();
        let out = fx.root.join("fixture.mp4");
        let st = Command::new("ffmpeg")
            .args([
                "-v", "error", "-y",
                "-f", "lavfi", "-i", "color=c=black:s=320x180:d=0.6:r=24",
                "-f", "lavfi", "-i", "color=c=0xFF00FF:s=320x180:d=1.4:r=24",
                "-f", "lavfi", "-i", "aevalsrc=1.4*sin(2*PI*440*t):d=2:s=48000",
                "-filter_complex", "[0:v][1:v]concat=n=2:v=1:a=0[v]",
                "-map", "[v]", "-map", "2:a", "-t", "2",
                "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
                "-c:a", "aac", "-b:a", "128k",
            ])
            .arg(&out)
            .status()
            .unwrap();
        assert!(st.success(), "fixture render failed");
        fx.db.studio_upsert_artifact(
            "artifact-fixture",
            &fx.project.id,
            "testengine",
            "draft",
            None,
            Some(&out.to_string_lossy()),
            Some(&rev.id),
            &rev.source_digest,
            "completed",
            &now_iso(),
            Some(&now_iso()),
        )
        .unwrap();
        let budget = StudioReviewBudget { max_observed_frames: 6, max_review_max_edge: 320, ..Default::default() };
        let report = inspect_render(&fx.db, &fx.paths, &fx.project, Some("artifact-fixture"), "review_only", &budget, None).unwrap();
        assert_eq!(report.schema_version, "1.0");
        assert_eq!(report.project_id, fx.project.id);
        assert_eq!(report.engine_id, "testengine");
        assert_eq!(report.render_artifact_id, "artifact-fixture");
        assert_eq!(report.source_revision_id, rev.id);
        assert_eq!(report.visual_review_status, "technical_only");
        assert!(!report.observations.is_empty());
        let frame = report.observations.iter().find(|o| o.observation_type == "frame").expect("frame observation");
        assert_eq!(frame.project_id, fx.project.id);
        assert!(Path::new(&frame.artifact_path).is_file());
        let bytes = fs::read(&frame.artifact_path).unwrap();
        assert_eq!(&bytes[..2], &[0xFF, 0xD8]);
        assert!(!frame.stale);
        let keys: Vec<String> = report.findings.iter().filter_map(|f| f.key.clone()).collect();
        assert!(keys.iter().any(|k| k.starts_with("rendered_black_frame")), "expected black frame finding; keys={keys:?}");
        assert!(keys.iter().any(|k| k == "rendered_saturation"), "expected saturation finding; keys={keys:?}");
        assert!(keys.iter().any(|k| k == "audio_clipping"), "expected audio clipping finding; keys={keys:?}");
        assert!(report.findings.iter().all(|f| f.confidence.is_none()));
        assert!(report.measurements["visual"]["framesSampled"].as_u64().unwrap() > 0);
        assert!(report.measurements["audio"]["rendered"].as_bool().unwrap());
        assert_eq!(report.measurements["validation"]["valid"], true);
        // Invalid timestamp rejected
        let bad = invoke_studio_tool(&ctx(&fx), "studio.capture_frame", &json!({
            "project_id": fx.project.id, "artifact_id": "artifact-fixture", "time_us": 99_000_000
        }));
        assert!(bad.is_err());
        // Source change invalidates staleness label but never silently reuses cache
        fs::write(fx.root.join("color.txt"), "0x4A5D6B").unwrap();
        let fresh = invoke_studio_tool(&ctx(&fx), "studio.capture_frame", &json!({
            "project_id": fx.project.id, "artifact_id": "artifact-fixture", "time_us": 1_000_000, "budget": { "maxReviewMaxEdge": 320 }
        })).unwrap();
        assert_eq!(fresh["stale"], true, "observation from old source revision must be explicitly labelled stale");
        assert_eq!(fresh["renderArtifactId"], "artifact-fixture");
        // Compare renders
        let cmp = invoke_studio_tool(&ctx(&fx), "studio.compare_renders", &json!({
            "project_id": fx.project.id, "from_artifact_id": "artifact-fixture", "to_artifact_id": "artifact-fixture", "time_us": 500_000
        })).unwrap();
        assert_eq!(cmp["meanAbsolutePixelDiff"], 0.0);
    }

    #[test]
    fn studio_refinement_agent_edit_validate_render_verify_accept_revert_and_conflict() {
        if !have_ffmpeg() { return; }
        let fx = setup_engine_fixture("refine", "0xFF00FF");
        let coding = install_fake_coding_agent(&fx, "0x4A5D6B");
        fx.db.upsert_agent_profile(&coding).unwrap();
        let rendered = render_project_blocking(&fx.db, &fx.paths, &fx.project.id, "draft").unwrap();
        let aid = rendered["artifactId"].as_str().unwrap().to_string();
        let budget = StudioReviewBudget { max_observed_frames: 6, max_review_max_edge: 320, max_refinement_iterations: 2, max_agent_calls: 4, ..Default::default() };
        let report = inspect_render(&fx.db, &fx.paths, &fx.project, Some(&aid), "auto_fix_technical", &budget, None).unwrap();
        let sat_finding = report
            .findings
            .iter()
            .find(|f| f.key.as_deref() == Some("rendered_saturation"))
            .expect("fixture must produce an objective saturation finding");
        assert_eq!(sat_finding.classification, "objective");
        assert!(sat_finding.suggested_correction.is_some());
        let plan = create_studio_refinement_plan(&fx.db, &fx.paths, &fx.project, Some(&report.report_id), None, Some("Reduce saturation without changing art direction")).unwrap();
        assert!(plan.target_finding_keys.iter().any(|k| k == "rendered_saturation"));

        let cancel = Arc::new(AtomicBool::new(false));
        let record = tokio::runtime::Runtime::new().unwrap().block_on(run_studio_refinement(
            Arc::clone(&fx.db),
            Arc::clone(&fx.paths),
            Arc::clone(&fx.secrets),
            Arc::clone(&fx.renders),
            fx.project.id.clone(),
            Some(plan.plan_id.clone()),
            None,
            "coding-fixture".into(),
            Some("gpt-5".into()),
            None,
            None,
            "auto_fix_technical".into(),
            true,
            budget.clone(),
            cancel,
        )).unwrap();
        assert_eq!(record.status, "verified", "status={} error={:?} verification={:?}", record.status, record.error, record.verification);
        assert!(record.changed_files.iter().any(|f| f.starts_with("color.txt")));
        assert!(record.source_diff.contains("color.txt"));
        assert!(record.source_diff.contains("#305070") || record.source_diff.contains("0x4A5D6B") || record.source_diff.contains("4A5D6B") || !record.source_diff.is_empty());
        assert!(record.result_artifact_id.is_some());
        let verification = record.verification.as_ref().unwrap();
        assert!(verification.resolved_keys.iter().any(|k| k == "rendered_saturation"));
        assert!(verification.improvement_detected);
        assert!(verification.objective_verified, "verification={verification:?}");
        let after_report = analysis::get_report(&fx.db, record.after_report_id.as_deref().unwrap()).unwrap();
        assert!(after_report.findings.iter().all(|f| f.key.as_deref() != Some("rendered_saturation")));
        let before_sat = report.measurements["visual"]["meanSaturation"].as_f64().unwrap();
        let after_sat = after_report.measurements["visual"]["meanSaturation"].as_f64().unwrap();
        assert!(after_sat < before_sat, "saturation {before_sat} -> {after_sat}");
        assert_eq!(fs::read_to_string(fx.root.join("color.txt")).unwrap(), "0x4A5D6B");
        // Agent actually invoked with real prompt + actual rendered frame attachments
        let logged = fs::read_to_string(&fx.agent_log).unwrap_or_default();
        assert!(!logged.is_empty());
        assert!(logged.contains("Update") || logged.contains("Reduce") || logged.contains("saturation") || logged.contains("color.txt"));
        assert!(logged.contains("-f"), "expected opencode attachment flags with real frames for vision-capable model: {logged}");
        // Accept revision
        let accepted = accept_studio_revision(&fx.db, &fx.project.id, &record.id).unwrap();
        assert_eq!(accepted.status, "accepted");
        // Revert restores original source and records source revision
        let reverted = revert_studio_refinement(&fx.db, &fx.paths, &fx.project.id, &record.id).unwrap();
        assert_eq!(reverted.status, "reverted");
        assert_eq!(fs::read_to_string(fx.root.join("color.txt")).unwrap(), "0xFF00FF");
        let working = describe_working_source(&fx.db, &fx.project.id).unwrap();
        assert_eq!(working["matchesLatest"], true);
        // Manual edit after revert creates a real conflict on restore
        fs::write(fx.root.join("color.txt"), "0x112233").unwrap();
        let restore_err = restore_source_revision(&fx.db, &studio_root(&fx.paths), &fx.project.id, &record.base_revision_id, "Console restore").unwrap_err();
        assert!(matches!(restore_err, AppError::Conflict(_)), "expected SOURCE_CONFLICT, got {restore_err:?}");
        assert_eq!(fs::read_to_string(fx.root.join("color.txt")).unwrap(), "0x112233", "manual edit must be preserved");
        // History persisted and listable
        let hist = invoke_studio_tool(&ctx(&fx), "studio.get_refinements", &json!({ "project_id": fx.project.id })).unwrap();
        assert!(hist.as_array().unwrap().iter().any(|r| r["id"] == record.id));
    }

    #[test]
    fn studio_multimodal_reviewer_fixture_receives_real_frames_and_text_only_is_refused() {
        if !have_ffmpeg() { return; }
        let mut fx = setup_engine_fixture("reviewer", "0xFF00FF");
        let rendered = render_project_blocking(&fx.db, &fx.paths, &fx.project.id, "draft").unwrap();
        let aid = rendered["artifactId"].as_str().unwrap().to_string();
        let response = r#"```json
{"visual_description":"Observed a highly saturated magenta frame filling the canvas.","findings":[{"category":"color","severity":"MINOR","classification":"objective","timestampUs":0,"description":"Rendered image is dominated by extreme magenta saturation","evidence":["visual observation of magenta frame"],"sourceFiles":["color.txt"],"suggestedCorrection":"Reduce saturation in color.txt","expectedImpact":"More balanced color"}]}
```"#;
        let script = fx.tmp.join("fake-reviewer.sh");
        write_exec(
            &script,
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" >> \"{}\"\ncat <<'JSON_EOF'\n{{\"type\":\"item.completed\",\"item\":{{\"type\":\"agent_message\",\"text\":{}}}}}\nJSON_EOF\n",
                fx.agent_log.display(),
                serde_json::to_string(response).unwrap()
            ),
        );
        let now = now_iso();
        let profile = AgentProfile {
            deadline_policy: None,
            adapter_options: None,
            id: "reviewer-fixture".into(),
            name: "Fixture Reviewer".into(),
            adapter_kind: "codex".into(),
            executable_path: Some(script.to_string_lossy().into_owned()),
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
            created_at: now.clone(),
            updated_at: now,
        };
        let budget = StudioReviewBudget { max_observed_frames: 4, max_review_max_edge: 320, ..Default::default() };
        // Unknown/text-only model is refused unless allow_text_only is explicitly requested
        let refused = tokio::runtime::Runtime::new().unwrap().block_on(run_studio_agent_review(
            Arc::clone(&fx.db), Arc::clone(&fx.paths), Arc::clone(&fx.secrets), profile.clone(),
            Some("deepseek-v3".into()), fx.project.id.clone(), Some(aid.clone()), budget.clone(),
            "review_only".into(), Some("Describe the frame".into()), None, false, Arc::new(AtomicBool::new(false)),
        ));
        assert!(refused.is_err());
        let report = tokio::runtime::Runtime::new().unwrap().block_on(run_studio_agent_review(
            Arc::clone(&fx.db), Arc::clone(&fx.paths), Arc::clone(&fx.secrets), profile,
            Some("gpt-5".into()), fx.project.id.clone(), Some(aid.clone()), budget,
            "review_only".into(), Some("Describe colors and layout".into()), None, false, Arc::new(AtomicBool::new(false)),
        )).unwrap();
        assert_eq!(report.visual_review_status, "multimodal_completed");
        assert_eq!(report.reviewer_profile_id.as_deref(), Some("reviewer-fixture"));
        let reviewer_findings: Vec<_> = report.findings.iter().filter(|f| f.source == "reviewer_visual").collect();
        assert_eq!(reviewer_findings.len(), 1);
        assert_eq!(reviewer_findings[0].classification, "objective");
        assert_eq!(reviewer_findings[0].confidence, None);
        let sent = report.measurements["visualReview"]["attachmentsSent"].as_array().unwrap();
        assert!(sent.len() >= 2);
        for p in sent {
            let bytes = fs::read(p.as_str().unwrap()).unwrap();
            assert_eq!(&bytes[..2], &[0xFF, 0xD8]);
        }
        let logged = fs::read_to_string(&fx.agent_log).unwrap();
        assert!(logged.contains("-i"), "codex reviewer did not receive -i image flag: {logged}");
        assert!(logged.contains(sent[0].as_str().unwrap()));
        assert!(report.measurements["reviewerOutput"]["visualDescription"].as_str().unwrap().contains("magenta"));

        // Autonomous controller creates plan, edits via agent, renders, verifies, accepts and stops on resolved findings
        fx.agent_log = fx.tmp.join("coding.log");
        let coding = install_fake_coding_agent(&fx, "0x4A5D6B");
        fx.db.upsert_agent_profile(&coding).unwrap();
        let outcome = tokio::runtime::Runtime::new().unwrap().block_on(run_studio_refinement_controller(
            Arc::clone(&fx.db), Arc::clone(&fx.paths), Arc::clone(&fx.secrets), Arc::clone(&fx.renders),
            fx.project.id.clone(), "autonomous_refinement".into(), None,
            "coding-fixture".into(), Some("gpt-5".into()), None, None,
            StudioReviewBudget { max_refinement_iterations: 2, max_agent_calls: 4, max_observed_frames: 4, max_review_max_edge: 320, ..Default::default() },
            Arc::new(AtomicBool::new(false)),
        )).unwrap();
        assert!(outcome.iterations >= 1);
        assert!(!outcome.refinements.is_empty());
        assert!(matches!(outcome.stopped_reason.as_str(), "targeted_findings_resolved" | "no_actionable_findings" | "iteration_limit_reached"), "unexpected stop reason {}", outcome.stopped_reason);
        let latest_report = latest_report(&fx.db, &fx.project.id).unwrap().unwrap();
        assert!(latest_report.findings.iter().all(|f| f.key.as_deref() != Some("rendered_saturation")));
    }
}
