//! Live end-to-end multimodal review and self-refinement verification.
//! Requires authenticated Codex CLI + FFmpeg + (for RAEA) raea CLI.
//! Run explicitly with:
//!   cargo test --manifest-path src-tauri/Cargo.toml --test live_review_e2e -- --ignored --nocapture
use framebridge_rust_studio_lib::agents::adapters::TaskMode;
use framebridge_rust_studio_lib::agents::runner::{execute_agent_job, AgentExecutionParams, AgentRunManager};
use framebridge_rust_studio_lib::db::models::{AgentProfile, ChatSession, Project};
use framebridge_rust_studio_lib::db::Database;
use framebridge_rust_studio_lib::engines::{EngineRegistry, RenderManager};
use framebridge_rust_studio_lib::modality::detect_model_capabilities;
use framebridge_rust_studio_lib::paths::{resolve_executable, AppPaths, SecretStore};
use framebridge_rust_studio_lib::studio_review;
use framebridge_rust_studio_lib::video_editor::review as nle_review;
use framebridge_rust_studio_lib::video_editor::security::NlePaths;
use framebridge_rust_studio_lib::video_editor::storage::NleDatabase;
use framebridge_rust_studio_lib::video_editor::types::{
    ClipKind, NleClip, NleRenderRequest, NleTimeline, RationalFps, TextStyle,
};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

fn repo_evidence_dir() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let repo_root = manifest.parent().expect("repo root");
    let dir = repo_root.join("docs/verification/v1.3.0");
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn codex_profile(id: &str) -> AgentProfile {
    let exe = resolve_executable("codex").expect("codex CLI must be installed for live verification");
    let now = chrono::Utc::now().to_rfc3339();
    AgentProfile {
        deadline_policy: None,
        adapter_options: None,
        id: id.into(),
        name: "Codex Live Verification".into(),
        adapter_kind: "codex".into(),
        executable_path: Some(exe.to_string_lossy().into_owned()),
        args: vec![],
        input_mode: "arg".into(),
        model_arg_flag: Some("-m".into()),
        env: Default::default(),
        working_dir_override: None,
        timeout_secs: 240,
        endpoint_url: None,
        secret_ref: None,
        has_secret: false,
        default_model: Some("gpt-6.2-sol".into()),
        last_used_model: None,
        manual_models: vec!["gpt-6.2-sol".into()],
        is_default: false,
        created_at: now.clone(),
        updated_at: now,
    }
}

fn uuid_byte() -> u8 {
    uuid::Uuid::new_v4().as_bytes()[0]
}

#[test]
#[ignore]
fn live_codex_nle_visual_review_and_self_refinement() {
    assert!(resolve_executable("ffmpeg").is_some());
    assert!(resolve_executable("codex").is_some());
    let evidence_dir = repo_evidence_dir();
    let tmp = std::env::temp_dir().join(format!("fb_live_nle_{}", uuid::Uuid::new_v4()));
    let paths = NlePaths::from_roots(tmp.join("data"), tmp.join("cache")).unwrap();
    let db = NleDatabase::open(paths.clone()).unwrap();

    // Randomized visual fixture (ground truth kept only in this test, never in the prompt).
    let backgrounds: [(&str, &[&str]); 3] = [
        ("0x2D7A4A", &["green"]),
        ("0x4C3F78", &["purple", "violet", "indigo"]),
        ("0x305070", &["blue", "slate", "grey", "gray"]),
    ];
    let shapes: [(&str, &[&str]); 3] = [
        ("0xE0692E", &["orange", "red"]),
        ("0xE0C02E", &["yellow", "gold"]),
        ("0xE04A8A", &["pink", "magenta"]),
    ];
    let (bg_hex, bg_words) = backgrounds[uuid_byte() as usize % backgrounds.len()];
    let (shape_hex, shape_words) = shapes[(uuid_byte() as usize) % shapes.len()];
    let quadrant_idx = uuid_byte() as usize % 4;
    let (sx, sy): (u32, u32) = match quadrant_idx {
        0 => (50, 46),
        1 => (420, 46),
        2 => (50, 190),
        _ => (420, 190),
    };
    let review_text = "LIVE REVIEW TITLE";
    fs::create_dir_all(&tmp).unwrap();
    let video = tmp.join("fixture.mp4");
    let audio = tmp.join("tone.wav");
    let vf = format!(
        "drawbox=x={sx}:y={sy}:w=160:h=110:color={shape_hex}:t=fill"
    );
    let st = Command::new("ffmpeg")
        .args([
            "-v", "error", "-y",
            "-f", "lavfi", "-i", &format!("color=c={bg_hex}:s=640x360:d=2:r=24"),
            "-vf", &vf,
            "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
        ])
        .arg(&video)
        .status()
        .unwrap();
    assert!(st.success());
    let st = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=330:duration=2", "-c:a", "pcm_s16le"])
        .arg(&audio)
        .status()
        .unwrap();
    assert!(st.success());

    let mut tl = NleTimeline::default_for_resolution(640, 360, RationalFps { num: 24, den: 1 }, "16:9");
    let proj = db.create_project("Live NLE Review Fixture", tl.clone()).unwrap();
    let v_asset = nle_review::observe::file_sha256(&video).map(|_| {
        framebridge_rust_studio_lib::video_editor::media::probe_and_build_asset(&proj.id, &video, false, "", &paths).unwrap()
    }).unwrap();
    let a_asset = framebridge_rust_studio_lib::video_editor::media::probe_and_build_asset(&proj.id, &audio, false, "", &paths).unwrap();
    db.upsert_asset(&v_asset).unwrap();
    db.upsert_asset(&a_asset).unwrap();
    let mut vclip = NleClip::new_basic("scene".into(), "Scene".into(), ClipKind::Video, Some(v_asset.id.clone()), 0, 2_000_000);
    vclip.transform.x = 0.0;
    let mut tclip = NleClip::new_basic("title".into(), "Title".into(), ClipKind::Text, None, 0, 2_000_000);
    tclip.text = Some(TextStyle {
        content: review_text.into(),
        font_size: 92.0,
        ..TextStyle::default()
    });
    tclip.transform.x = 0.38;
    tclip.transform.y = -0.18;
    let aclip = NleClip::new_basic("tone".into(), "Tone".into(), ClipKind::Audio, Some(a_asset.id.clone()), 0, 2_000_000);
    tl.tracks[0].clips.push(tclip);
    tl.tracks[2].clips.push(vclip);
    tl.tracks[3].clips.push(aclip);
    tl.recompute_duration();
    let saved = db.save_project_timeline(&proj.id, None, tl, false).unwrap();

    let profile = codex_profile("codex-live-explorer");
    let overrides = framebridge_rust_studio_lib::modality::load_capability_overrides(&tmp.join("appdata"));
    let caps = detect_model_capabilities(&profile, "gpt-6.2-sol", overrides.as_ref());
    assert!(caps.image_input, "codex/gpt-6.2-sol must deliver image attachments: {:?}", caps);

    let budget = nle_review::ReviewBudget {
        max_sampled_frames: 6,
        max_preview_max_edge: 480,
        max_iterations: 2,
        max_runtime_ms: 240_000,
        ..Default::default()
    };
    let secrets = Arc::new(SecretStore::new(tmp.join("secrets.json")));
    let db_arc = Arc::new(db);
    let rt = tokio::runtime::Runtime::new().unwrap();
    let flag = nle_review::begin_review(&saved.id);
    let report = rt
        .block_on(nle_review::agent_review::run_agent_review(
            Arc::clone(&db_arc),
            secrets,
            profile,
            Some("gpt-6.2-sol".into()),
            saved.id.clone(),
            tmp.join("appdata"),
            budget.clone(),
            "review_only".into(),
            Some("Inspect the attached rendered frames. Identify the main background color, the color and position of the main geometric shape, overlapping elements, and any visual readability problem. Return only the requested JSON." .into()),
            Some(500_000),
            false,
            flag,
        ))
        .expect("live NLE multimodal review must succeed");
    assert_eq!(report.visual_review_status, "multimodal_completed", "limitations={:?}", report.limitations);
    assert_eq!(report.timeline_revision, saved.revision);
    let review_findings: Vec<_> = report.findings.iter().filter(|f| f.source == "reviewer_visual").collect();
    assert!(!review_findings.is_empty(), "expected reviewer findings; report={:?}", report.limitations);
    let desc = report.measurements["reviewerOutput"]["visualDescription"]
        .as_str()
        .unwrap_or("")
        .to_lowercase();
    let bg_seen = bg_words.iter().any(|w| desc.contains(w));
    let shape_seen = shape_words.iter().any(|w| desc.contains(w)) || desc.contains("rectangle") || desc.contains("square") || desc.contains("box");
    let position_hint = match quadrant_idx {
        0 | 1 => desc.contains("top") || desc.contains("upper"),
        _ => desc.contains("bottom") || desc.contains("lower"),
    } || desc.contains("left") || desc.contains("right");
    let readability_seen = desc.contains("clip") || desc.contains("edge") || desc.contains("cut off") || desc.contains("cropp") || desc.contains("overflow") || desc.contains("readab");
    assert!(bg_seen, "live vision description did not identify background color ({bg_words:?}): {desc}");
    assert!(shape_seen || position_hint, "live vision description did not identify shape/position: {desc}");
    assert!(readability_seen, "live vision description did not identify text readability/clipping issue: {desc}");
    let attachments = report.measurements["visualReview"]["attachmentsSent"].as_array().unwrap();
    assert!(attachments.len() >= 2);
    for p in attachments {
        let bytes = fs::read(p.as_str().unwrap()).unwrap();
        assert_eq!(&bytes[..2], &[0xFF, 0xD8]);
    }
    // Save an actual observed rendered frame for evidence
    let first_frame = report.observations.iter().find(|o| o.media_kind == "frame").expect("frame observation");
    fs::copy(&first_frame.artifact_path, evidence_dir.join("nle-live-observed-frame.jpg")).unwrap();
    let sheet = report.observations.iter().find(|o| o.media_kind == "contact_sheet");
    if let Some(sheet) = sheet {
        fs::copy(&sheet.artifact_path, evidence_dir.join("nle-live-contact-sheet.jpg")).unwrap();
    }

    // Technical self-refinement on the same real project (fixes clipped title via validated EditorTransaction).
    let outcome = nle_review::refine::run_refinement_controller(
        &db_arc,
        &saved.id,
        "auto_fix_technical",
        false,
        &budget,
        None,
    )
    .expect("NLE refinement controller must complete");
    assert!(outcome.iterations >= 1);
    let accepted = outcome.refinements.last().expect("refinement record");
    assert!(accepted.status == "accepted" || accepted.status == "verified", "status={} error={:?}", accepted.status, accepted.error);
    let verification = accepted.verification.as_ref().expect("verification summary");
    assert!(verification.resolved_keys.iter().any(|k| k.starts_with("text_safe_area:")), "verification={verification:?}");
    assert!(verification.objective_verified, "verification={verification:?}");
    let after_project = db_arc.get_project(&saved.id).unwrap().unwrap();
    let after_title = after_project.timeline.tracks.iter().flat_map(|t| t.clips.iter()).find(|c| c.id == "title").unwrap();
    assert_eq!(after_title.text.as_ref().unwrap().content, review_text);
    assert!(after_title.text.as_ref().unwrap().font_size < 92.0);
    // Copy before/after comparison frames for evidence
    if let (Some(b), Some(a)) = (&accepted.before_frame_observation, &accepted.after_frame_observation) {
        fs::copy(&b.artifact_path, evidence_dir.join("nle-live-before-refinement.jpg")).unwrap();
        fs::copy(&a.artifact_path, evidence_dir.join("nle-live-after-refinement.jpg")).unwrap();
    }

    // Export verified final media with the existing FFmpeg export engine.
    let export_path = evidence_dir.join("nle-live-refined-export.mp4");
    let queue = framebridge_rust_studio_lib::video_editor::render::NleRenderQueue::default();
    let job = rt
        .block_on(queue.start_export(
            None,
            Arc::clone(&db_arc),
            paths.clone(),
            NleRenderRequest {
                project_id: saved.id.clone(),
                output_path: export_path.to_string_lossy().into_owned(),
                format: "mp4".into(),
                width: 640,
                height: 360,
                fps: RationalFps { num: 24, den: 1 },
                video_codec: "h264".into(),
                audio_codec: Some("aac".into()),
                preset: "fast".into(),
                video_bitrate_kbps: None,
                audio_bitrate_kbps: Some(128),
                crf: Some(24),
                use_hardware: false,
                burn_subtitles: true,
                transparent_alpha: false,
                range_start_us: None,
                range_end_us: None,
            },
        ))
        .unwrap();
    let mut completed = false;
    for _ in 0..120 {
        std::thread::sleep(std::time::Duration::from_millis(250));
        if let Some(j) = db_arc.list_render_jobs(Some(&saved.id)).unwrap().into_iter().find(|j| j.id == job.id) {
            if j.status == "completed" {
                completed = true;
                break;
            }
            assert_ne!(j.status, "failed", "export failed: {:?}", j.error);
        }
    }
    assert!(completed, "NLE live export did not complete");
    let size = framebridge_rust_studio_lib::video_editor::render::verify_exported_file(&export_path, true).unwrap();
    assert!(size > 10_000);

    // Undo / revert restores the original editable timeline state (source media untouched).
    let reverted = nle_review::refine::revert_refinement(&db_arc, &after_project, &accepted.id).unwrap();
    assert_eq!(reverted.status, "reverted");
    let restored = db_arc.get_project(&saved.id).unwrap().unwrap();
    let restored_title = restored.timeline.tracks.iter().flat_map(|t| t.clips.iter()).find(|c| c.id == "title").unwrap();
    assert!((restored_title.text.as_ref().unwrap().font_size - 92.0).abs() < 0.01);
    assert!(verification.improvement_checks.iter().any(|c| c.name == "rendered_pixels_changed" && c.improved));

    let evidence = json!({
        "generatedAt": chrono::Utc::now().to_rfc3339(),
        "agent": { "adapter": "codex", "model": "gpt-6.2-sol", "capabilities": caps },
        "groundTruth": {
            "backgroundHex": bg_hex, "backgroundWords": bg_words,
            "shapeHex": shape_hex, "shapeWords": shape_words,
            "shapePosition": { "x": sx, "y": sy, "quadrant": quadrant_idx },
            "title": review_text,
            "injectedDefects": ["clipped title near right/top frame edge"]
        },
        "observation": {
            "reportId": report.report_id,
            "timelineRevision": report.timeline_revision,
            "visualReviewStatus": report.visual_review_status,
            "attachmentsSent": attachments,
            "visualDescription": desc,
            "reviewerFindings": review_findings.iter().map(|f| json!({
                "category": f.category, "severity": f.severity, "classification": f.classification,
                "description": f.description, "evidence": f.evidence, "suggestedCorrection": f.suggested_correction
            })).collect::<Vec<_>>(),
            "checks": { "backgroundColorRecognized": bg_seen, "shapeOrPositionRecognized": shape_seen || position_hint, "readabilityIssueRecognized": readability_seen },
            "frameArtifact": first_frame.artifact_path,
            "limitations": report.limitations,
        },
        "selfRefinement": {
            "outcome": outcome,
            "beforeExportRevision": after_project.revision,
            "finalExportPath": export_path.to_string_lossy(),
            "finalExportBytes": size,
        },
        "revert": { "status": reverted.status, "restoredFontSize": restored_title.text.as_ref().unwrap().font_size },
    });
    fs::write(
        evidence_dir.join("live-nle-review-refinement.json"),
        serde_json::to_vec_pretty(&evidence).unwrap(),
    )
    .unwrap();
    println!("LIVE NLE EVIDENCE: {}", evidence_dir.join("live-nle-review-refinement.json").display());
    println!("LIVE NLE DESCRIPTION: {desc}");
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
#[ignore]
fn live_codex_raea_studio_visual_review_and_source_refinement() {
    assert!(resolve_executable("ffmpeg").is_some());
    assert!(resolve_executable("codex").is_some());
    assert!(resolve_executable("raea").is_some(), "raea CLI required for live RAEA engine verification");
    let evidence_dir = repo_evidence_dir();
    let tmp = std::env::temp_dir().join(format!("fb_live_studio_{}", uuid::Uuid::new_v4()));
    let root = tmp.join("project");
    fs::create_dir_all(root.join("compositions")).unwrap();
    fs::create_dir_all(root.join("out")).unwrap();
    let tsx = r##"import { AbsoluteFill, Composition, registerRoot } from "raea";

function Scene() {
  return (
    <AbsoluteFill style={{ background: "#FF00FF", color: "#FFFFFF", justifyContent: "center", alignItems: "center", fontSize: 54, fontWeight: 800 }}>
      <div style={{ position: "absolute", left: 48, top: 48, width: 140, height: 96, background: "#E0A020" }} />
      <span>FRAMEBRIDGE REVIEW</span>
    </AbsoluteFill>
  );
}

registerRoot(() => (
  <Composition id="main" width={640} height={360} fps={24} durationInFrames={36} component={() => <Scene />} />
));
"##;
    fs::write(root.join("compositions/main.tsx"), tsx).unwrap();
    let paths = Arc::new(AppPaths::from_roots(tmp.join("data"), tmp.join("config")).unwrap());
    let db = Arc::new(Database::open(&paths).unwrap());
    let secrets = Arc::new(SecretStore::new(paths.secrets_path.clone()));
    let renders = Arc::new(RenderManager::default());
    let now = chrono::Utc::now().to_rfc3339();
    let project = Project {
        id: uuid::Uuid::new_v4().to_string(),
        name: "Live RAEA Review Fixture".into(),
        root_path: root.to_string_lossy().into_owned(),
        engine_id: "raea".into(),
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
    let coding = codex_profile("codex-live-coding");
    db.upsert_agent_profile(&coding).unwrap();

    let rendered = studio_review::tools::render_project_blocking(&db, &paths, &project.id, "draft")
        .expect("initial RAEA draft render must succeed");
    let artifact_id = rendered["artifactId"].as_str().unwrap().to_string();
    let budget = studio_review::StudioReviewBudget {
        max_observed_frames: 5,
        max_review_max_edge: 480,
        max_refinement_iterations: 1,
        max_agent_calls: 1,
        max_runtime_ms: 420_000,
        ..Default::default()
    };
    let technical = studio_review::analysis::inspect_render(
        &db, &paths, &project, Some(&artifact_id), "review_only", &budget, None,
    )
    .expect("RAEA technical review");
    assert_eq!(technical.engine_id, "raea");
    assert!(technical.measurements["validation"]["valid"].as_bool().unwrap_or(false), "RAEA validation failed: {:?}", technical.measurements["validation"]);
    assert!(
        technical.findings.iter().any(|f| f.key.as_deref() == Some("rendered_saturation")),
        "expected real rendered saturation finding; findings={:?}",
        technical.findings.iter().map(|f| f.key.clone()).collect::<Vec<_>>()
    );
    let tech_sheet = technical.observations.iter().find(|o| o.observation_type == "contact_sheet").unwrap();
    fs::copy(&tech_sheet.artifact_path, evidence_dir.join("raea-live-initial-contact-sheet.jpg")).unwrap();

    let rt = tokio::runtime::Runtime::new().unwrap();
    let review = rt
        .block_on(studio_review::refine::run_studio_agent_review(
            Arc::clone(&db),
            Arc::clone(&paths),
            Arc::clone(&secrets),
            coding.clone(),
            Some("gpt-6.2-sol".into()),
            project.id.clone(),
            Some(artifact_id.clone()),
            budget.clone(),
            "review_only".into(),
            Some("Inspect the actual rendered frames. Describe the main background color and shapes, and report specific objective visual quality problems with concrete evidence and minimal source corrections for the existing RAEA composition.".into()),
            Some(500_000),
            false,
            Arc::new(AtomicBool::new(false)),
        ))
        .expect("live RAEA multimodal review");
    assert_eq!(review.visual_review_status, "multimodal_completed", "limitations={:?}", review.limitations);
    let desc = review.measurements["reviewerOutput"]["visualDescription"].as_str().unwrap_or("").to_lowercase();
    assert!(
        desc.contains("magenta") || desc.contains("pink") || desc.contains("purple") || desc.contains("fuchsia"),
        "vision description did not identify the magenta fixture color: {desc}"
    );
    let attachments = review.measurements["visualReview"]["attachmentsSent"].as_array().unwrap();
    assert!(attachments.len() >= 2);
    let reviewer_findings: Vec<_> = review.findings.iter().filter(|f| f.source == "reviewer_visual").collect();
    assert!(!reviewer_findings.is_empty(), "expected reviewer findings: {:?}", review.limitations);
    let review_sheet = review.observations.iter().find(|o| o.observation_type == "contact_sheet").unwrap();
    fs::copy(&review_sheet.artifact_path, evidence_dir.join("raea-live-reviewed-contact-sheet.jpg")).unwrap();

    // Autonomous source refinement: Codex edits compositions/main.tsx, RAEA validates/renders, technical review verifies.
    let outcome = rt
        .block_on(studio_review::refine::run_studio_refinement_controller(
            Arc::clone(&db),
            Arc::clone(&paths),
            Arc::clone(&secrets),
            Arc::clone(&renders),
            project.id.clone(),
            "auto_fix_technical".into(),
            Some("Keep the existing RAEA composition and art direction; fix the identified objective technical issue with minimal source edits.".into()),
            "codex-live-coding".into(),
            Some("gpt-6.2-sol".into()),
            None,
            None,
            budget.clone(),
            Arc::new(AtomicBool::new(false)),
        ))
        .expect("live RAEA source refinement");
    assert!(!outcome.refinements.is_empty(), "refinement outcome={outcome:?}");
    let record = outcome.refinements.last().unwrap();
    assert!(
        matches!(record.status.as_str(), "accepted" | "verified" | "partial"),
        "refinement status={} error={:?} verification={:?}",
        record.status,
        record.error,
        record.verification
    );
    let verification = record.verification.as_ref().expect("verification");
    if matches!(record.status.as_str(), "accepted" | "verified") {
        assert!(verification.resolved_keys.iter().any(|k| k == "rendered_saturation"), "verification={verification:?}");
    }
    assert!(verification.improvement_detected, "verification={verification:?}");
    assert!(!verification.resolved_keys.is_empty(), "expected at least one targeted finding resolved; verification={verification:?}");
    assert!(record.changed_files.iter().any(|f| f.contains("compositions/main.tsx")) || !record.changed_files.is_empty());
    let tsx_after = fs::read_to_string(root.join("compositions/main.tsx")).unwrap();
    assert_ne!(tsx_after, tsx, "coding agent must modify the real RAEA source");
    assert!(!tsx_after.contains("#FF00FF"), "expected agent to tone down the extreme magenta source color");
    let diff = studio_review::refine::revision_source_diff(&db, &project.id, &record.id).unwrap();
    assert!(diff.diff.contains("compositions/main.tsx"));
    assert!(diff.changed_files.iter().any(|c| c.path == "compositions/main.tsx"));
    let after_report = studio_review::analysis::get_report(&db, record.after_report_id.as_deref().unwrap()).unwrap();
    let before_sat = review.measurements["visual"]["meanSaturation"].as_f64().unwrap_or(1.0);
    let after_sat = after_report.measurements["visual"]["meanSaturation"].as_f64().unwrap_or(1.0);
    assert!(after_sat < before_sat, "saturation should drop: {before_sat} -> {after_sat}");
    let after_sheet = after_report.observations.iter().find(|o| o.observation_type == "contact_sheet").unwrap();
    fs::copy(&after_sheet.artifact_path, evidence_dir.join("raea-live-refined-contact-sheet.jpg")).unwrap();
    // Export final real RAEA MP4 and copy as evidence
    let final_render = studio_review::tools::render_project_blocking(&db, &paths, &project.id, "final")
        .expect("final RAEA render after refinement");
    let final_artifact = studio_review::studio_artifact(&db, &project.id, final_render["artifactId"].as_str().unwrap()).unwrap();
    let final_output = PathBuf::from(final_artifact.output_path.as_deref().unwrap());
    let final_copy = evidence_dir.join("raea-live-refined-final.mp4");
    fs::copy(&final_output, &final_copy).unwrap();
    let meta = studio_review::probe_video_meta(&final_copy).unwrap();
    assert!(meta["durationSecs"].as_f64().unwrap_or(0.0) > 1.0);
    // Undo refinement restores original source revision, preserves newer manual-edit protection
    let reverted = studio_review::refine::revert_studio_refinement(&db, &paths, &project.id, &record.id).unwrap();
    assert_eq!(reverted.status, "reverted");
    let tsx_restored = fs::read_to_string(root.join("compositions/main.tsx")).unwrap();
    assert_eq!(tsx_restored, tsx, "revert must restore the original source revision");

    let evidence = json!({
        "generatedAt": chrono::Utc::now().to_rfc3339(),
        "engineId": "raea",
        "agent": { "adapter": "codex", "model": "gpt-6.2-sol" },
        "initialRenderArtifactId": artifact_id,
        "technicalReport": {
            "reportId": technical.report_id, "sourceRevisionId": technical.source_revision_id,
            "findingKeys": technical.findings.iter().map(|f| f.key.clone()).collect::<Vec<_>>(),
            "validation": technical.measurements["validation"],
            "visual": technical.measurements["visual"],
        },
        "multimodalReview": {
            "reportId": review.report_id, "visualReviewStatus": review.visual_review_status,
            "visualDescription": desc, "attachmentsSent": attachments,
            "reviewerFindings": reviewer_findings.iter().map(|f| json!({
                "category": f.category, "severity": f.severity, "classification": f.classification,
                "description": f.description, "evidence": f.evidence, "suggestedCorrection": f.suggested_correction,
                "sourceFiles": f.source_files
            })).collect::<Vec<_>>(),
        },
        "refinement": {
            "outcome": outcome,
            "changedFiles": record.changed_files,
            "validationAfter": record.validation_after,
            "verification": verification,
            "sourceDiff": diff.diff.chars().take(8000).collect::<String>(),
            "saturationBefore": before_sat,
            "saturationAfter": after_sat,
            "finalExportPath": final_copy.to_string_lossy(),
            "finalExportMeta": meta,
        },
        "revert": { "status": reverted.status, "sourceRestoredToInitial": tsx_restored == tsx },
    });
    fs::write(
        evidence_dir.join("live-raea-studio-review-refinement.json"),
        serde_json::to_vec_pretty(&evidence).unwrap(),
    )
    .unwrap();
    println!("LIVE RAEA EVIDENCE: {}", evidence_dir.join("live-raea-studio-review-refinement.json").display());
    println!("LIVE RAEA DESCRIPTION: {desc}");
    let _ = fs::remove_dir_all(&tmp);
}


#[test]
#[ignore]
fn live_codex_hyperframes_generation_validation_preview_review_refinement_export() {
    assert!(resolve_executable("ffmpeg").is_some());
    assert!(resolve_executable("codex").is_some());
    let evidence_dir = repo_evidence_dir();
    let tmp = std::env::temp_dir().join(format!("fb_live_hf_{}", uuid::Uuid::new_v4()));
    let root = tmp.join("project");
    fs::create_dir_all(&root).unwrap();
    let paths = Arc::new(AppPaths::from_roots(tmp.join("data"), tmp.join("config")).unwrap());
    let db = Arc::new(Database::open(&paths).unwrap());
    let secrets = Arc::new(SecretStore::new(paths.secrets_path.clone()));
    let renders = Arc::new(RenderManager::default());
    let registry = EngineRegistry::load(&paths.custom_engines_dir);
    let adapter = registry.get("hyperframes").expect("hyperframes adapter");
    let status = adapter.detect();
    assert!(
        status.installed,
        "HyperFrames headless CLI must be auto-detected (without FRAMEBRIDGE_HYPERFRAMES_CLI): {status:?}"
    );
    let cli_path = status.cli_path.clone().expect("cli path");
    let cli_version = status.version.clone().unwrap_or_default();
    println!("LIVE HYPERFRAMES CLI: {cli_path} ({cli_version})");
    adapter.init_project(&root, "blank-hyperframes").expect("init HyperFrames project");
    let starter_html = fs::read_to_string(root.join("index.html")).unwrap();

    let now = chrono::Utc::now().to_rfc3339();
    let project = Project {
        id: uuid::Uuid::new_v4().to_string(),
        name: "Live HyperFrames Review Fixture".into(),
        root_path: root.to_string_lossy().into_owned(),
        engine_id: "hyperframes".into(),
        agent_profile_id: None,
        model_id: None,
        selected_skills: vec![],
        archived: false,
        template_id: Some("blank-hyperframes".into()),
        created_at: now.clone(),
        updated_at: now.clone(),
        last_opened_at: now,
    };
    db.insert_project(&project).unwrap();
    let coding = codex_profile("codex-live-coding");
    db.upsert_agent_profile(&coding).unwrap();
    let session = ChatSession {
        id: uuid::Uuid::new_v4().to_string(),
        project_id: project.id.clone(),
        agent_profile_id: Some(coding.id.clone()),
        external_session_id: None,
        title: "Live HyperFrames Generation".into(),
        created_at: chrono::Utc::now().to_rfc3339(),
        updated_at: chrono::Utc::now().to_rfc3339(),
    };
    db.upsert_session(&session).unwrap();

    // 1. AI generation with the real Codex coding agent (TaskMode::Generate, project filesystem edits).
    let gen_prompt = r#"Create a complete 2-second 640x360 24fps HyperFrames composition in index.html for this project.
Art direction (keep it flat and static): a vivid magenta (#FF00FF) full-frame background, a solid mustard-gold (#E0A020) rectangle 140px wide by 96px tall at top-left position (48px, 48px), and a bold white uppercase title "FRAMEBRIDGE" centered horizontally in the lower half of the frame. Everything must be fully visible inside the frame for the entire 2 seconds.
Technical requirements: keep the pinned local scripts/GSAP tag from index.html exactly (assets/gsap-3.14.2.min.js with its integrity attribute); declare data-composition-id="main" data-width="640" data-height="360" data-fps="24" data-duration="2" on #root; give every timed element class="clip", data-start, data-duration and a stable id; register a paused GSAP timeline on window.__timelines["main"] that keeps the static layout visible for 2 seconds; no CSS animations/transitions, no timers, no repeat:-1, no remote URLs or network requests. Write index.html once and finish immediately without running shell commands or validation."#;
    let mut approvals: Vec<String> = Vec::new();
    let run_manager = Arc::new(AgentRunManager::default());
    let approvals_manager = Arc::clone(&run_manager);
    let rt = tokio::runtime::Runtime::new().unwrap();
    let gen_message = rt
        .block_on(execute_agent_job(
            AgentExecutionParams {
            audio_tools: None,
                run_id: uuid::Uuid::new_v4().to_string(),
                project: project.clone(),
                profile: coding.clone(),
                session: session.clone(),
                user_message_id: uuid::Uuid::new_v4().to_string(),
                assistant_message_id: uuid::Uuid::new_v4().to_string(),
                prompt: gen_prompt.into(),
                full_prompt: gen_prompt.into(),
                model_id: Some("gpt-6.2-sol".into()),
                reasoning_effort: None,
                attachments: vec![],
                mode: TaskMode::Generate,
                full_access: false,
                initial_logs: vec![],
            },
            Arc::clone(&db),
            Arc::clone(&paths),
            Arc::clone(&secrets),
            Arc::clone(&run_manager),
            move |ev: framebridge_rust_studio_lib::agents::runner::AgentStreamEvent| {
                if let Some(id) = ev.approval_id {
                    let m = Arc::clone(&approvals_manager);
                    tokio::spawn(async move {
                        m.resolve_approval(&id, false).await;
                    });
                }
            },
        ))
        .expect("live Codex HyperFrames generation");
    let _ = &mut approvals;
    assert_eq!(gen_message.status, "completed", "generation failed: {:?} {}", gen_message.content, gen_message.logs.join("\n"));
    let generated_html = fs::read_to_string(root.join("index.html")).unwrap();
    assert_ne!(generated_html, starter_html, "AI generation must modify the real HyperFrames source");
    assert!(generated_html.to_lowercase().contains("ff00ff") || generated_html.to_lowercase().contains("magenta"), "expected generated magenta art direction: {generated_html}");
    assert!(generated_html.contains("FRAMEBRIDGE"), "expected generated title in index.html");
    assert!(generated_html.contains("assets/gsap-3.14.2.min.js"), "generated source must keep pinned local GSAP");

    // 2. Real HyperFrames validation (installed CLI lint through the existing engine adapter).
    let validation = adapter.validate_project(&root).expect("HyperFrames validation");
    assert!(validation.valid, "HyperFrames validation failed: {validation:?}");
    assert!(validation.checks.iter().any(|c| c.contains("HyperFrames lint passed")), "validation checks={:?}", validation.checks);
    let inspected = adapter.inspect_composition(&root).unwrap();
    assert_eq!(inspected.composition_id, "main");
    assert_eq!((inspected.width, inspected.height), (640, 360));
    assert!((inspected.fps - 24.0).abs() < 0.01);
    assert!((inspected.duration_secs - 2.0).abs() < 0.25);

    // 3. Real draft render through the registered artifact pipeline.
    let rendered = studio_review::tools::render_project_blocking(&db, &paths, &project.id, "draft")
        .expect("HyperFrames draft render");
    let artifact_id = rendered["artifactId"].as_str().unwrap().to_string();
    let draft_artifact = studio_review::studio_artifact(&db, &project.id, &artifact_id).unwrap();
    let draft_path = PathBuf::from(draft_artifact.output_path.as_deref().expect("draft output path"));
    assert!(draft_path.is_file());
    let draft_copy = evidence_dir.join("hyperframes-live-draft.mp4");
    fs::copy(&draft_path, &draft_copy).unwrap();
    let draft_meta = studio_review::probe_video_meta(&draft_copy).unwrap();
    assert!(draft_meta["durationSecs"].as_f64().unwrap_or(0.0) > 1.5, "draft meta={draft_meta}");
    let inspected_after = adapter.inspect_composition(&root).unwrap();
    assert_eq!(
        inspected_after.latest_output_path.as_deref(),
        Some(draft_path.to_string_lossy().as_ref()),
        "engine inspection must expose the draft output for preview"
    );

    // 4. Technical inspection + real multimodal review with attached rendered frames.
    let budget = studio_review::StudioReviewBudget {
        max_observed_frames: 5,
        max_review_max_edge: 480,
        max_refinement_iterations: 1,
        max_agent_calls: 2,
        max_runtime_ms: 420_000,
        ..Default::default()
    };
    let technical = studio_review::analysis::inspect_render(
        &db, &paths, &project, Some(&artifact_id), "review_only", &budget, None,
    )
    .expect("HyperFrames technical review");
    assert_eq!(technical.engine_id, "hyperframes");
    assert!(technical.measurements["validation"]["valid"].as_bool().unwrap_or(false), "validation={:?}", technical.measurements["validation"]);
    let sat_finding = technical
        .findings
        .iter()
        .find(|f| f.key.as_deref() == Some("rendered_saturation"))
        .expect("expected real rendered saturation finding");
    let sat_finding_id = sat_finding.id.clone();
    let before_sat = technical.measurements["visual"]["meanSaturation"].as_f64().unwrap_or(1.0);
    let tech_sheet = technical.observations.iter().find(|o| o.observation_type == "contact_sheet").unwrap();
    fs::copy(&tech_sheet.artifact_path, evidence_dir.join("hyperframes-live-initial-contact-sheet.jpg")).unwrap();

    let review = rt
        .block_on(studio_review::refine::run_studio_agent_review(
            Arc::clone(&db),
            Arc::clone(&paths),
            Arc::clone(&secrets),
            coding.clone(),
            Some("gpt-6.2-sol".into()),
            project.id.clone(),
            Some(artifact_id.clone()),
            budget.clone(),
            "review_only".into(),
            Some("Inspect the actual rendered frames. Describe the main background color, shapes and title visibility, and report specific objective visual quality problems with concrete evidence and minimal source corrections for the existing HyperFrames index.html.".into()),
            Some(500_000),
            false,
            Arc::new(AtomicBool::new(false)),
        ))
        .expect("live HyperFrames multimodal review");
    assert_eq!(review.visual_review_status, "multimodal_completed", "limitations={:?}", review.limitations);
    let desc = review.measurements["reviewerOutput"]["visualDescription"].as_str().unwrap_or("").to_lowercase();
    assert!(
        desc.contains("magenta") || desc.contains("pink") || desc.contains("purple") || desc.contains("fuchsia"),
        "vision description did not identify the magenta fixture color: {desc}"
    );
    assert!(
        desc.contains("rectangle") || desc.contains("square") || desc.contains("box") || desc.contains("gold") || desc.contains("mustard"),
        "vision description did not identify the rectangle: {desc}"
    );
    assert!(desc.contains("framebridge") || desc.contains("title") || desc.contains("text"), "vision description did not identify the title: {desc}");
    let attachments = review.measurements["visualReview"]["attachmentsSent"].as_array().unwrap();
    assert!(attachments.len() >= 2);
    for p in attachments {
        let bytes = fs::read(p.as_str().unwrap()).unwrap();
        assert_eq!(&bytes[..2], &[0xFF, 0xD8]);
    }
    let reviewer_findings: Vec<_> = review.findings.iter().filter(|f| f.source == "reviewer_visual").collect();
    assert!(!reviewer_findings.is_empty(), "expected reviewer findings: {:?}", review.limitations);
    let review_sheet = review.observations.iter().find(|o| o.observation_type == "contact_sheet").unwrap();
    fs::copy(&review_sheet.artifact_path, evidence_dir.join("hyperframes-live-reviewed-contact-sheet.jpg")).unwrap();

    // 5. Autonomous agent source refinement -> validation -> revised draft render -> verification.
    let html_before_refine = fs::read_to_string(root.join("index.html")).unwrap();
    let outcome = rt
        .block_on(studio_review::refine::run_studio_refinement_controller(
            Arc::clone(&db),
            Arc::clone(&paths),
            Arc::clone(&secrets),
            Arc::clone(&renders),
            project.id.clone(),
            "auto_fix_technical".into(),
            Some("Keep the existing HyperFrames composition and art direction; fix the identified objective technical issue with minimal source edits to index.html.".into()),
            "codex-live-coding".into(),
            Some("gpt-6.2-sol".into()),
            None,
            None,
            budget.clone(),
            Arc::new(AtomicBool::new(false)),
        ))
        .expect("live HyperFrames source refinement");
    assert!(!outcome.refinements.is_empty(), "refinement outcome={outcome:?}");
    let record = outcome.refinements.last().unwrap();
    assert!(
        matches!(record.status.as_str(), "accepted" | "verified"),
        "refinement status={} error={:?} verification={:?} outcome={:?}",
        record.status,
        record.error,
        record.verification,
        outcome.stopped_reason
    );
    let verification = record.verification.as_ref().expect("verification");
    assert!(verification.resolved_keys.iter().any(|k| k == "rendered_saturation"), "verification={verification:?}");
    assert!(verification.objective_verified, "verification={verification:?}");
    assert!(verification.improvement_detected, "verification={verification:?}");
    assert!(record.changed_files.iter().any(|f| f.contains("index.html")), "changed={:?}", record.changed_files);
    let html_after = fs::read_to_string(root.join("index.html")).unwrap();
    assert_ne!(html_after, html_before_refine, "coding agent must modify the real HyperFrames source");
    let diff = studio_review::refine::revision_source_diff(&db, &project.id, &record.id).unwrap();
    assert!(diff.diff.contains("index.html"));
    let after_report = studio_review::analysis::get_report(&db, record.after_report_id.as_deref().unwrap()).unwrap();
    let after_sat = after_report.measurements["visual"]["meanSaturation"].as_f64().unwrap_or(1.0);
    assert!(after_sat < before_sat, "saturation should drop: {before_sat} -> {after_sat}");
    let after_sheet = after_report.observations.iter().find(|o| o.observation_type == "contact_sheet").unwrap();
    fs::copy(&after_sheet.artifact_path, evidence_dir.join("hyperframes-live-refined-contact-sheet.jpg")).unwrap();
    let revised_artifact_id = record.result_artifact_id.clone().expect("revised render artifact id");
    let revised_artifact = studio_review::studio_artifact(&db, &project.id, &revised_artifact_id).unwrap();
    let revised_path = PathBuf::from(revised_artifact.output_path.as_deref().unwrap());
    assert!(revised_path.is_file());
    let revised_copy = evidence_dir.join("hyperframes-live-refined-draft.mp4");
    fs::copy(&revised_path, &revised_copy).unwrap();

    // 6. Real before/after frame comparison from the two registered render artifacts.
    let comparison = studio_review::analysis::compare_artifact_renders(
        &db,
        &paths,
        &project,
        &artifact_id,
        &revised_artifact_id,
        Some(1_000_000),
        &budget,
    )
    .expect("HyperFrames before/after comparison");
    assert!(comparison.mean_absolute_pixel_diff > 0.1, "expected visible render change: {comparison:?}");
    assert!(comparison.changed_pixel_ratio > 0.05, "expected changed pixels: {comparison:?}");
    fs::copy(&comparison.before.artifact_path, evidence_dir.join("hyperframes-live-compare-before.jpg")).unwrap();
    fs::copy(&comparison.after.artifact_path, evidence_dir.join("hyperframes-live-compare-after.jpg")).unwrap();

    // 7. Final MP4 export through the existing engine pipeline.
    let final_render = studio_review::tools::render_project_blocking(&db, &paths, &project.id, "final")
        .expect("final HyperFrames render after refinement");
    let final_artifact = studio_review::studio_artifact(&db, &project.id, final_render["artifactId"].as_str().unwrap()).unwrap();
    let final_output = PathBuf::from(final_artifact.output_path.as_deref().unwrap());
    let final_copy = evidence_dir.join("hyperframes-live-refined-final.mp4");
    fs::copy(&final_output, &final_copy).unwrap();
    let final_meta = studio_review::probe_video_meta(&final_copy).unwrap();
    assert!(final_meta["durationSecs"].as_f64().unwrap_or(0.0) > 1.5, "final meta={final_meta}");
    assert_eq!(final_meta["width"].as_u64(), Some(640), "final meta={final_meta}");
    assert_eq!(final_meta["height"].as_u64(), Some(360), "final meta={final_meta}");

    // 8. Undo refinement restores the generated source revision (recovery check).
    let reverted = studio_review::refine::revert_studio_refinement(&db, &paths, &project.id, &record.id).unwrap();
    assert_eq!(reverted.status, "reverted");
    let html_restored = fs::read_to_string(root.join("index.html")).unwrap();
    assert_eq!(html_restored, html_before_refine, "revert must restore the pre-refinement source revision");

    let evidence = json!({
        "generatedAt": chrono::Utc::now().to_rfc3339(),
        "engineId": "hyperframes",
        "hyperframesCli": { "path": cli_path, "version": cli_version, "studioGuiPath": status.studio_gui_path },
        "agent": { "adapter": "codex", "model": "gpt-6.2-sol" },
        "generation": {
            "mode": "Generate",
            "messageId": gen_message.id,
            "status": gen_message.status,
            "changedFiles": gen_message.changed_files,
            "sourceLen": generated_html.len(),
        },
        "validation": validation,
        "composition": inspected,
        "draftRender": {
            "artifactId": artifact_id,
            "outputPath": draft_copy.to_string_lossy(),
            "meta": draft_meta,
        },
        "technicalReport": {
            "reportId": technical.report_id,
            "sourceRevisionId": technical.source_revision_id,
            "findingKeys": technical.findings.iter().map(|f| f.key.clone()).collect::<Vec<_>>(),
            "saturationFindingId": sat_finding_id,
            "meanSaturationBefore": before_sat,
            "validation": technical.measurements["validation"],
            "visual": technical.measurements["visual"],
        },
        "multimodalReview": {
            "reportId": review.report_id,
            "visualReviewStatus": review.visual_review_status,
            "visualDescription": desc,
            "attachmentsSent": attachments,
            "reviewerFindings": reviewer_findings.iter().map(|f| json!({
                "category": f.category, "severity": f.severity, "classification": f.classification,
                "description": f.description, "evidence": f.evidence, "suggestedCorrection": f.suggested_correction,
                "sourceFiles": f.source_files
            })).collect::<Vec<_>>(),
        },
        "refinement": {
            "outcome": outcome,
            "changedFiles": record.changed_files,
            "validationAfter": record.validation_after,
            "verification": verification,
            "sourceDiff": diff.diff.chars().take(8000).collect::<String>(),
            "saturationBefore": before_sat,
            "saturationAfter": after_sat,
            "revisedArtifactId": revised_artifact_id,
            "revisedDraftPath": revised_copy.to_string_lossy(),
        },
        "beforeAfterComparison": {
            "fromArtifactId": comparison.from_artifact_id,
            "toArtifactId": comparison.to_artifact_id,
            "timestampUs": comparison.timestamp_us,
            "meanAbsolutePixelDiff": comparison.mean_absolute_pixel_diff,
            "maxChannelDiff": comparison.max_channel_diff,
            "changedPixelRatio": comparison.changed_pixel_ratio,
            "beforeFrame": evidence_dir.join("hyperframes-live-compare-before.jpg").to_string_lossy(),
            "afterFrame": evidence_dir.join("hyperframes-live-compare-after.jpg").to_string_lossy(),
        },
        "finalExport": {
            "artifactId": final_artifact.id,
            "path": final_copy.to_string_lossy(),
            "meta": final_meta,
        },
        "revert": { "status": reverted.status, "sourceRestoredToGenerated": html_restored == html_before_refine },
    });
    fs::write(
        evidence_dir.join("live-hyperframes-generation-review-refinement.json"),
        serde_json::to_vec_pretty(&evidence).unwrap(),
    )
    .unwrap();
    println!("LIVE HYPERFRAMES EVIDENCE: {}", evidence_dir.join("live-hyperframes-generation-review-refinement.json").display());
    println!("LIVE HYPERFRAMES DESCRIPTION: {desc}");
    let _ = fs::remove_dir_all(&tmp);
}

#[allow(dead_code)]
fn _ensure_public_types(_: Value) {}
