use framebridge_rust_studio_lib::agents::discovery::discover_installed_agents;
use framebridge_rust_studio_lib::db::models::AgentProfile;
use framebridge_rust_studio_lib::paths::SecretStore;
use framebridge_rust_studio_lib::video_editor::ai::agent_orchestrator::{
    build_auto_skill_nle_prompt, extract_transaction_from_text,
};
use framebridge_rust_studio_lib::video_editor::ai::capability_registry::{
    build_capability_registry, ORDINARY_MODEL_TOOLS,
};
use framebridge_rust_studio_lib::video_editor::ai::onboarding::{
    detect_agent_editing_protocols, invoke_agent_once, run_agent_onboarding_test, EditingProtocol,
};
use framebridge_rust_studio_lib::video_editor::ai::skill_generator::{
    generate_editor_skill, SkillTier,
};
use framebridge_rust_studio_lib::video_editor::security::NlePaths;
use framebridge_rust_studio_lib::video_editor::storage::NleDatabase;
use framebridge_rust_studio_lib::video_editor::tools::list_tool_definitions;
use framebridge_rust_studio_lib::video_editor::transactions::{
    commit_transaction, preview_transaction, EditorTransaction,
};
use framebridge_rust_studio_lib::video_editor::types::{
    ClipKind, NleAgentMode, NleClip, NlePermissionPolicy, NleTimeline, RationalFps,
};
use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

fn temp_env(prefix: &str) -> (PathBuf, NleDatabase, SecretStore) {
    let tmp = std::env::temp_dir().join(format!("{prefix}_{}", uuid::Uuid::new_v4()));
    let paths = NlePaths::from_roots(tmp.join("data"), tmp.join("cache")).unwrap();
    let db = NleDatabase::open(paths).unwrap();
    let secrets = SecretStore::new(tmp.join("secrets.json"));
    (tmp, db, secrets)
}

#[test]
fn skill_generator_tracks_live_tool_api_and_skips_greetings() {
    let (tmp, db, _) = temp_env("fb_skill_gen");
    let live_tools = list_tool_definitions(&db);
    let full = generate_editor_skill(
        &db,
        SkillTier::Full,
        None,
        None,
        NlePermissionPolicy::ConfirmBeforeApply,
    );
    assert_eq!(full.included_tool_count, live_tools.len());
    assert_eq!(full.total_tool_count, live_tools.len());
    for tool in &live_tools {
        assert!(
            full.markdown.contains(&tool.name),
            "Full generated skill missing live tool '{}'",
            tool.name
        );
    }
    assert!(!full.markdown.contains("HyperFrames"));
    assert!(!full.markdown.contains("RAEA"));
    assert!(!full.markdown.contains("Mech Pixel"));

    let minimal = generate_editor_skill(
        &db,
        SkillTier::Minimal,
        None,
        None,
        NlePermissionPolicy::AllowRoutine,
    );
    assert!(
        minimal.estimated_tokens < 1500,
        "Minimal skill too large: {} est tokens",
        minimal.estimated_tokens
    );
    for op in ORDINARY_MODEL_TOOLS {
        assert!(
            minimal.markdown.contains(op),
            "Minimal skill missing ordinary-model tool '{op}'"
        );
    }

    let tl = NleTimeline::default_for_resolution(1920, 1080, RationalFps::default(), "16:9");
    let proj = db.create_project("Greeting Isolation Test", tl).unwrap();

    let greet = build_auto_skill_nle_prompt(
        &db,
        &proj,
        NleAgentMode::Chat,
        NlePermissionPolicy::ConfirmBeforeApply,
        EditingProtocol::StructuredJsonPlan,
        "Hello!",
        true,
        &[],
        false,
        false,
        &[],
    );
    assert!(!greet.contains("FrameBridge Video Editor Skill"));
    assert!(!greet.contains("base_revision"));
    assert!(!greet.contains("HyperFrames"));
    assert!(!greet.contains("RAEA"));

    let edit_prompt = build_auto_skill_nle_prompt(
        &db,
        &proj,
        NleAgentMode::Edit,
        NlePermissionPolicy::ConfirmBeforeApply,
        EditingProtocol::StructuredJsonPlan,
        "Apply cinematic color filter and add Vietnamese captions",
        true,
        &[],
        false,
        false,
        &[],
    );
    assert!(edit_prompt.contains("FrameBridge Video Editor Skill"));
    assert!(edit_prompt.contains("base_revision"));
    assert!(edit_prompt.contains("apply_color_filter"));
    assert!(edit_prompt.contains("create_captions"));
    assert!(!edit_prompt.contains("HyperFrames"));

    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn capability_registry_and_ordinary_model_ergonomics() {
    let (tmp, db, _) = temp_env("fb_cap_reg");
    let reg = build_capability_registry(&db, NlePermissionPolicy::ConfirmBeforeApply);
    assert_eq!(reg.schema_version, "1.0");
    assert_eq!(reg.effects.len(), 33);
    assert_eq!(reg.transitions.len(), 15);
    assert!(!reg.media_formats.video.is_empty());
    assert!(!reg.media_formats.subtitle.is_empty());
    assert!(!reg.current_permissions.allows_direct_db_write);
    assert!(!reg.current_permissions.allows_arbitrary_shell);

    let mut tl = NleTimeline::default_for_resolution(1920, 1080, RationalFps::default(), "16:9");
    let clip = NleClip::new_basic("c-only".into(), "Solo Clip".into(), ClipKind::Video, None, 0, 4_000_000);
    tl.tracks[2].clips.push(clip);
    let proj = db.create_project("Ergonomics Test", tl).unwrap();

    // Actionable correction hints for stale revision & unknown clip
    let bad_rev = EditorTransaction {
        schema_version: "1.0".into(),
        project_id: proj.id.clone(),
        base_revision: 42,
        description: "stale rev".into(),
        idempotency_key: None,
        operations: vec![serde_json::json!({ "type": "set_opacity", "clip_id": "missing-clip", "opacity": 0.5 })],
    };
    let prev = preview_transaction(&db, &bad_rev, NlePermissionPolicy::AllowRoutine).unwrap();
    assert!(!prev.valid);
    assert!(prev.correction_hints.iter().any(|h| h.contains("\"base_revision\": 1")));
    assert!(prev.correction_hints.iter().any(|h| h.contains("c-only")));

    // Ordinary-model aliases + auto-resolved single clip
    let good = EditorTransaction {
        schema_version: "1.0".into(),
        project_id: proj.id.clone(),
        base_revision: 1,
        description: "Ordinary model edit".into(),
        idempotency_key: None,
        operations: vec![
            serde_json::json!({ "type": "apply_color_filter", "preset": "cinematic" }),
            serde_json::json!({ "type": "set_opacity", "opacity": 0.85 }),
            serde_json::json!({ "type": "create_captions", "text": "Xin chào Việt Nam", "time_us": 0, "duration_us": 2_000_000 }),
        ],
    };
    let committed = commit_transaction(&db, &good, NlePermissionPolicy::AllowRoutine, false).unwrap();
    assert_eq!(committed.project.revision, 2);
    assert!((committed.project.timeline.tracks[2].clips[0].color.contrast - 0.18).abs() < 0.01);
    assert!((committed.project.timeline.tracks[2].clips[0].opacity - 0.85).abs() < 0.01);
    let sub_count: usize = committed
        .project
        .timeline
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .map(|c| c.subtitles.len())
        .sum();
    assert_eq!(sub_count, 1);

    // export_video requires explicit confirmation even under AllowRoutine
    let exp_tx = EditorTransaction {
        schema_version: "1.0".into(),
        project_id: proj.id.clone(),
        base_revision: 2,
        description: "Export".into(),
        idempotency_key: None,
        operations: vec![serde_json::json!({ "type": "export_video", "format": "mp4", "resolution": "1080p" })],
    };
    let exp_prev = preview_transaction(&db, &exp_tx, NlePermissionPolicy::AllowRoutine).unwrap();
    assert!(exp_prev.valid);
    assert!(exp_prev.requires_confirmation);

    let _ = std::fs::remove_dir_all(tmp);
}

#[tokio::test]
async fn unknown_custom_test_adapter_auto_onboards_and_edits_without_recompilation() {
    let (tmp, db, secrets) = temp_env("fb_unknown_agent");
    let script_path = tmp.join("unknown_custom_agent.py");
    let script = r#"#!/usr/bin/env python3
import json, re, sys

prompt = sys.stdin.read()
pids = [p for p in re.findall(r'"project_id"\s*:\s*"([^"]+)"', prompt) if p not in ("<project_id>", "example-project")]
pid = pids[0] if pids else "unknown"
revs = re.findall(r'"base_revision"\s*:\s*(\d+)', prompt)
rev = int(revs[0]) if revs else 1

if "ONBOARDING_READ_TEST" in prompt:
    print(f"Confirmed reading project_id={pid}, base_revision={rev}, clip=clip-probe-1")
elif "ONBOARDING_EDIT_TEST" in prompt:
    tx = {
        "schema_version": "1.0",
        "project_id": pid,
        "base_revision": rev,
        "description": "Unknown custom adapter verification marker",
        "operations": [
            {"type": "add_marker", "time_us": 1000000, "label": "onboarding-verified"}
        ]
    }
    print("Applying edit:\n```json\n" + json.dumps(tx) + "\n```")
else:
    tx = {
        "schema_version": "1.0",
        "project_id": pid,
        "base_revision": rev,
        "description": "Convert to vertical short with Vietnamese captions",
        "operations": [
            {"type": "set_aspect_ratio", "ratio": "9:16"},
            {"type": "apply_color_filter", "preset": "cinematic"},
            {"type": "create_captions", "text": "Kiểm thử tùy chỉnh thành công", "time_us": 0, "duration_us": 2500000}
        ]
    }
    print("Done:\n```json\n" + json.dumps(tx) + "\n```")
"#;
    std::fs::write(&script_path, script).unwrap();
    let mut perms = std::fs::metadata(&script_path).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&script_path, perms).unwrap();

    let now = chrono::Utc::now().to_rfc3339();
    let profile = AgentProfile {
        deadline_policy: None,
        adapter_options: None,
        id: "unknown-test-adapter-1".into(),
        name: "Brand New Unknown Test CLI".into(),
        adapter_kind: "custom_cli".into(),
        executable_path: Some(script_path.to_string_lossy().into_owned()),
        args: vec![],
        input_mode: "stdin".into(),
        model_arg_flag: None,
        env: BTreeMap::new(),
        working_dir_override: None,
        timeout_secs: 30,
        endpoint_url: None,
        secret_ref: None,
        has_secret: false,
        default_model: None,
        last_used_model: None,
        manual_models: vec![],
        is_default: false,
        created_at: now.clone(),
        updated_at: now,
    };

    let compat = detect_agent_editing_protocols(Some(&profile), None);
    assert_eq!(compat.selected_protocol, EditingProtocol::StructuredJsonPlan);
    assert!(compat.structured_plan_editing_supported);
    assert!(!compat.model_discovery_supported); // honest: unknown custom_cli doesn't advertise discovery

    // Run full Step 4 (Read) + Step 5 (Reversible Edit + Checkpoint Rollback) onboarding probe
    let report = run_agent_onboarding_test(&db, &secrets, Some(&profile), None, None)
        .await
        .unwrap();
    assert_eq!(report.read_test.status, "PASS", "read detail: {}", report.read_test.detail);
    assert_eq!(report.edit_test.status, "PASS", "edit detail: {}", report.edit_test.detail);
    assert!(report.rollback_verified);
    assert!(report.compatibility.verified_by_live_test);
    // Disposable project must be completely cleaned up from nle.db
    assert!(db.list_projects(true).unwrap().is_empty());

    // Now verify persistent real NLE timeline mutation via the same unknown custom adapter
    let mut tl = NleTimeline::default_for_resolution(1920, 1080, RationalFps::default(), "16:9");
    tl.tracks[2].clips.push(NleClip::new_basic(
        "v1".into(),
        "Sample".into(),
        ClipKind::Video,
        None,
        0,
        4_000_000,
    ));
    let proj = db.create_project("Persistent Custom Agent Edit", tl).unwrap();
    let prompt = build_auto_skill_nle_prompt(
        &db,
        &proj,
        NleAgentMode::Edit,
        NlePermissionPolicy::AllowRoutine,
        compat.selected_protocol,
        "Make vertical cinematic short with Vietnamese captions",
        true,
        &[],
        false,
        false,
        &[],
    );
    let resp = invoke_agent_once(&profile, &secrets, &tmp, &prompt, None, 20)
        .await
        .unwrap();
    let tx = extract_transaction_from_text(&resp).expect("valid tx from unknown adapter");
    let committed = commit_transaction(&db, &tx, NlePermissionPolicy::AllowRoutine, false).unwrap();
    assert_eq!(committed.project.revision, 2);
    assert_eq!(committed.project.timeline.aspect_preset, "9:16");
    let reopened = db.get_project(&proj.id).unwrap().unwrap();
    assert_eq!(reopened.revision, 2);
    assert_eq!(reopened.timeline.aspect_preset, "9:16");

    let _ = std::fs::remove_dir_all(tmp);
}

#[tokio::test]
#[ignore = "live external AI agent test"]
async fn live_external_ai_agent_performs_real_timeline_edit() {
    let (tmp, db, secrets) = temp_env("fb_live_agent");
    let discovered = discover_installed_agents();
    let wanted = std::env::var("FRAMEBRIDGE_LIVE_AGENT").ok();

    let candidates: Vec<_> = discovered
        .into_iter()
        .filter(|d| d.installed)
        .filter(|d| wanted.as_deref().is_none_or(|w| d.adapter_kind == w))
        .collect();

    if candidates.is_empty() {
        println!("LIVE_AGENT_RESULT: BLOCKED — No installed external AI CLI agents found.");
        let _ = std::fs::remove_dir_all(tmp);
        return;
    }

    let mut any_pass = false;
    for d in &candidates {
        let now = chrono::Utc::now().to_rfc3339();
        let profile = AgentProfile {
            deadline_policy: None,
            adapter_options: None,
            id: format!("live-{}", d.adapter_kind),
            name: d.display_name.clone(),
            adapter_kind: d.adapter_kind.clone(),
            executable_path: d.executable_path.clone(),
            args: vec![],
            input_mode: if d.capabilities.supports_stdin { "stdin".into() } else { "arg".into() },
            model_arg_flag: None,
            env: BTreeMap::new(),
            working_dir_override: None,
            timeout_secs: 45,
            endpoint_url: None,
            secret_ref: None,
            has_secret: false,
            default_model: None,
            last_used_model: None,
            manual_models: vec![],
            is_default: false,
            created_at: now.clone(),
            updated_at: now,
        };
        println!(
            "PROBING agent={} auth_status={} detail={}",
            d.adapter_kind,
            d.auth_status,
            d.auth_detail.as_deref().unwrap_or("")
        );
        match run_agent_onboarding_test(&db, &secrets, Some(&profile), Some(d), None).await {
            Ok(rep) => {
                println!(
                    "LIVE_AGENT_RESULT agent={} protocol={:?} read={} ({}ms) edit={} ({}ms) rollback={} | read_detail={} | edit_detail={}",
                    d.adapter_kind,
                    rep.selected_protocol,
                    rep.read_test.status,
                    rep.read_test.latency_ms,
                    rep.edit_test.status,
                    rep.edit_test.latency_ms,
                    rep.rollback_verified,
                    rep.read_test.detail,
                    rep.edit_test.detail
                );
                if rep.read_test.status == "PASS" && rep.edit_test.status == "PASS" && rep.rollback_verified {
                    any_pass = true;
                    break;
                }
            }
            Err(e) => {
                println!("LIVE_AGENT_RESULT agent={} ERROR={e}", d.adapter_kind);
            }
        }
    }

    let _ = std::fs::remove_dir_all(tmp);
    println!("LIVE_AGENT_ANY_PASS={any_pass}");
}
