use framebridge_rust_studio_lib::video_editor::{
    ai::{agent_orchestrator::build_auto_skill_nle_prompt, onboarding::EditingProtocol},
    keyframes::evaluate_track,
    security::NlePaths,
    storage::NleDatabase,
    tools::{invoke_tool, list_tool_definitions},
    types::{ClipKind, NleAgentMode, NleClip, NlePermissionPolicy, NleTimeline, RationalFps},
};
use serde_json::json;
use std::path::PathBuf;

struct Fixture {
    root: PathBuf,
    db: NleDatabase,
    id: String,
}

impl Fixture {
    fn new(locked: bool) -> Self {
        let root = std::env::temp_dir().join(format!("fb_advanced_{}", uuid::Uuid::new_v4()));
        let db =
            NleDatabase::open(NlePaths::from_roots(root.join("data"), root.join("cache")).unwrap())
                .unwrap();
        let mut timeline =
            NleTimeline::default_for_resolution(320, 180, RationalFps::default(), "16:9");
        timeline.tracks[2].locked = locked;
        timeline.tracks[2].clips.push(NleClip::new_basic(
            "scene".into(),
            "Scene".into(),
            ClipKind::Video,
            None,
            0,
            6_000_000,
        ));
        let id = db.create_project("Advanced tests", timeline).unwrap().id;
        Self { root, db, id }
    }

    fn tool(
        &self,
        name: &str,
        mut args: serde_json::Value,
    ) -> framebridge_rust_studio_lib::error::AppResult<serde_json::Value> {
        args["project_id"] = json!(self.id);
        args["clip_id"] = json!("scene");
        invoke_tool(&self.db, name, &args)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn advanced_curve_tools_store_and_update_real_keyframes() {
    let f = Fixture::new(false);
    f.tool("editor.add_keyframe", json!({"property":"scale","time_us":0,"value":0.8,"easing":"bezier","bezier":[0.42,0,0.58,1]})).unwrap();
    f.tool(
        "editor.add_keyframe",
        json!({"property":"scale","time_us":4_000_000,"value":1.2}),
    )
    .unwrap();
    let p = f.db.get_project(&f.id).unwrap().unwrap();
    let scale = &p.timeline.tracks[2].clips[0].keyframes[0];
    assert_eq!(scale.keyframes[0].bezier, Some([0.42, 0.0, 0.58, 1.0]));
    assert!((evaluate_track(scale, 2_000_000, 1.0) - 1.0).abs() < 1e-8);
    let key = &scale.keyframes[1].id;
    f.tool(
        "editor.update_keyframe",
        json!({"keyframe_id":key,"time_us":5_000_000,"value":1.1}),
    )
    .unwrap();
    let updated = f.db.get_project(&f.id).unwrap().unwrap();
    let scale = &updated.timeline.tracks[2].clips[0].keyframes[0];
    assert_eq!(scale.keyframes[1].time_us, 5_000_000);
    assert_eq!(scale.keyframes[1].value, 1.1);
    f.tool("editor.remove_keyframe", json!({"keyframe_id":key}))
        .unwrap();
    assert_eq!(
        f.tool("editor.get_keyframes", json!({})).unwrap()[0]["keyframes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn invalid_keyframes_do_not_advance_revision() {
    let f = Fixture::new(false);
    for op in [
        json!({"property":"scale","time_us":6_000_001,"value":1}),
        json!({"property":"scale","time_us":-1,"value":1}),
        json!({"property":"scale","time_us":0,"value":1,"easing":"bezier","bezier":[-0.3,0,1,1]}),
        json!({"property":"scale","time_us":0,"value":1,"easing":"unsupported"}),
    ] {
        assert!(f.tool("editor.add_keyframe", op.clone()).is_err(), "{op}");
    }
    assert_eq!(f.db.get_project(&f.id).unwrap().unwrap().revision, 1);
}

#[test]
fn keyframes_respect_locked_tracks() {
    let f = Fixture::new(true);
    assert!(f
        .tool(
            "editor.add_keyframe",
            json!({"property":"scale","time_us":0,"value":1})
        )
        .is_err());
    assert_eq!(f.db.get_project(&f.id).unwrap().unwrap().revision, 1);
}

#[test]
fn speed_curve_tools_validate_points_and_load_selected_context() {
    let f = Fixture::new(false);
    let points = json!([{"position":0.0,"speed":1.0},{"position":0.5,"speed":3.0},{"position":0.9,"speed":0.25},{"position":1.0,"speed":1.0}]);
    f.tool("editor.set_speed_curve", json!({"points":points}))
        .unwrap();
    assert_eq!(
        f.tool("editor.get_clip", json!({})).unwrap()["speedRamp"],
        points
    );
    assert!(f
        .tool(
            "editor.set_speed_curve",
            json!({"points":[{"position":0.5,"speed":2},{"position":0.5,"speed":3.0}]})
        )
        .is_err());
    let p = f.db.get_project(&f.id).unwrap().unwrap();
    let prompt = build_auto_skill_nle_prompt(
        &f.db,
        &p,
        NleAgentMode::Edit,
        NlePermissionPolicy::AllowRoutine,
        EditingProtocol::StructuredJsonPlan,
        "Smooth the selected speed ramp",
        true,
        &["scene".into()],
        false,
        false,
        &[],
    );
    assert!(prompt.contains("set_speed_curve"));
    assert!(prompt.contains("\"speed_ramp\""));
}

#[test]
fn animation_skill_includes_enum_values_and_coordinate_units() {
    let f = Fixture::new(false);
    let p = f.db.get_project(&f.id).unwrap().unwrap();
    let prompt = build_auto_skill_nle_prompt(
        &f.db,
        &p,
        NleAgentMode::Edit,
        NlePermissionPolicy::AllowRoutine,
        EditingProtocol::StructuredJsonPlan,
        "Animate position and scale with easing",
        true,
        &["scene".into()],
        false,
        false,
        &[],
    );
    assert!(prompt
        .contains("property:x|y|positionX|positionY|scale|rotation|rotationDeg|opacity|volume"));
    assert!(prompt.contains("normalized canvas offsets"));
    assert!(prompt.contains("easing:linear|hold|easeIn|easeOut|easeInOut|bezier"));
}

#[test]
fn catalog_distinguishes_missing_handlers_from_working_tools() {
    let f = Fixture::new(false);
    let tools = list_tool_definitions(&f.db);
    for name in [
        "editor.redo",
        "editor.track_object",
        "editor.generate_captions",
    ] {
        let tool = tools.iter().find(|tool| tool.name == name).unwrap();
        assert!(!tool.available, "{name}");
    }
    let keyframe = tools
        .iter()
        .find(|tool| tool.name == "editor.add_keyframe")
        .unwrap();
    assert!(keyframe.input_schema["properties"].get("bezier").is_some());
}

#[test]
fn ffmpeg_export_follows_bezier_position_keyframes() {
    use framebridge_rust_studio_lib::video_editor::{
        media::probe_and_build_asset, render::build_ffmpeg_command_args, types::NleRenderRequest,
    };
    use std::{collections::HashMap, process::Command};

    let f = Fixture::new(false);
    let source = f.root.join("red.mp4");
    let output = f.root.join("bezier-position.mp4");
    let status = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=red:size=160x90:rate=24:d=6",
            "-c:v",
            "libx264",
            "-threads",
            "1",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&source)
        .status()
        .unwrap();
    assert!(status.success());

    let asset = probe_and_build_asset(&f.id, &source, false, "", &f.db.paths).unwrap();
    f.db.upsert_asset(&asset).unwrap();
    let mut p = f.db.get_project(&f.id).unwrap().unwrap();
    let clip = &mut p.timeline.tracks[2].clips[0];
    clip.asset_id = Some(asset.id.clone());
    clip.transform.scale_x = 0.25;
    clip.transform.scale_y = 0.25;
    p.timeline.recompute_duration();
    f.db.save_project_timeline(&f.id, None, p.timeline, false)
        .unwrap();

    f.tool("editor.add_keyframe", json!({"property":"x","time_us":0,"value":-0.25,"easing":"bezier","bezier":[0.42,0,0.58,1]})).unwrap();
    f.tool(
        "editor.add_keyframe",
        json!({"property":"x","time_us":4_000_000,"value":0.25}),
    )
    .unwrap();
    for (property, time_us, value) in [
        ("scale", 0, 0.25),
        ("scale", 4_000_000, 0.4),
        ("rotation", 0, 0.0),
        ("rotation", 4_000_000, 15.0),
        ("opacity", 0, 0.0),
        ("opacity", 500_000, 1.0),
    ] {
        f.tool(
            "editor.add_keyframe",
            json!({"property":property,"time_us":time_us,"value":value}),
        )
        .unwrap();
    }
    let p = f.db.get_project(&f.id).unwrap().unwrap();
    let req = NleRenderRequest {
        project_id: f.id.clone(),
        output_path: output.to_string_lossy().into_owned(),
        format: "mp4".into(),
        width: 320,
        height: 180,
        fps: RationalFps { num: 24, den: 1 },
        video_codec: "h264".into(),
        audio_codec: None,
        preset: "fast".into(),
        video_bitrate_kbps: None,
        audio_bitrate_kbps: None,
        crf: Some(16),
        use_hardware: false,
        burn_subtitles: false,
        transparent_alpha: false,
        range_start_us: None,
        range_end_us: None,
    };
    let (args, _) = build_ffmpeg_command_args(
        &p.timeline,
        &HashMap::from([(asset.id.clone(), asset)]),
        &req,
        "libx264",
        None,
        &f.root,
        &output,
    )
    .unwrap();
    let render = Command::new("ffmpeg")
        .args(["-filter_complex_threads", "1"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        render.status.success(),
        "{}",
        String::from_utf8_lossy(&render.stderr)
    );
    let track = &p.timeline.tracks[2].clips[0].keyframes[0];
    for seconds in [0, 1, 2, 3, 4, 5] {
        let frame = Command::new("ffmpeg")
            .args(["-v", "error", "-ss", &seconds.to_string(), "-i"])
            .arg(&output)
            .args([
                "-frames:v",
                "1",
                "-threads",
                "1",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "-",
            ])
            .output()
            .unwrap();
        assert!(frame.status.success());
        assert_eq!(frame.stdout.len(), 320 * 180 * 3);
        let row = &frame.stdout[90 * 320 * 3..91 * 320 * 3];
        let red: Vec<_> = row
            .chunks_exact(3)
            .enumerate()
            .filter(|(_, rgb)| rgb[0] > 160 && rgb[1] < 40)
            .map(|(x, _)| x)
            .collect();
        if seconds == 0 {
            assert!(
                red.is_empty(),
                "opacity at frame zero should hide the red subject"
            );
            continue;
        }
        let tracks = &p.timeline.tracks[2].clips[0].keyframes;
        let scale = evaluate_track(&tracks[1], seconds * 1_000_000, 0.25);
        let theta = evaluate_track(&tracks[2], seconds * 1_000_000, 0.0).to_radians();
        let expected_width = 320.0 * scale / theta.cos();
        assert!(
            (red.len() as f64 - expected_width).abs() < 6.0,
            "t={seconds}, red span is {}, expected {expected_width}",
            red.len()
        );
        let actual = (red[0] + red[red.len() - 1]) as f64 / 2.0;
        let expected = 320.0 * (0.5 + evaluate_track(track, seconds * 1_000_000, 0.0));
        assert!(
            (actual - expected).abs() <= 3.0,
            "t={seconds}s, center {actual}, expected {expected}"
        );
    }
    if let Some(dir) = std::env::var_os("FRAMEBRIDGE_ADVANCED_EVIDENCE_DIR") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(output, dir.join("bezier-position.mp4")).unwrap();
    }
}

#[test]
fn effect_and_mask_followups_modify_only_the_target_instances() {
    let f = Fixture::new(false);
    let mask = f
        .tool(
            "editor.apply_mask",
            json!({"shape":"circle","x":0.5,"y":0.4,"width":0.6,"height":0.4,"feather":0.05}),
        )
        .unwrap();
    let mask_id = mask["project"]["timeline"]["tracks"][2]["clips"][0]["masks"][0]["id"]
        .as_str()
        .unwrap();
    f.tool(
        "editor.apply_mask",
        json!({"shape":"rectangle","width":0.25}),
    )
    .unwrap();
    f.tool(
        "editor.update_mask",
        json!({"mask_id":mask_id,"feather":0.3,"invert":true}),
    )
    .unwrap();
    let clip = f.tool("editor.get_clip", json!({})).unwrap();
    assert_eq!(clip["masks"][0]["y"], 0.4);
    assert_eq!(clip["masks"][0]["feather"], 0.3);
    assert_eq!(clip["masks"][0]["invert"], true);
    assert_eq!(clip["masks"][1]["width"], 0.25);
    assert!(f
        .tool("editor.update_mask", json!({"mask_id":mask_id,"width":-1}))
        .is_err());

    f.tool(
        "editor.add_effect",
        json!({"effect_id":"vignette","intensity":0.3}),
    )
    .unwrap();
    f.tool(
        "editor.add_effect",
        json!({"effect_id":"glow","intensity":0.25}),
    )
    .unwrap();
    let clip = f.tool("editor.get_clip", json!({})).unwrap();
    let vignette = clip["effects"][0]["id"].as_str().unwrap();
    let glow = clip["effects"][1]["id"].as_str().unwrap();
    f.tool(
        "editor.update_effect",
        json!({"effect_instance_id":vignette,"enabled":false}),
    )
    .unwrap();
    f.tool(
        "editor.update_effect",
        json!({"effect_instance_id":glow,"intensity":0.4,"index":0}),
    )
    .unwrap();
    let clip = f.tool("editor.get_clip", json!({})).unwrap();
    assert_eq!(clip["effects"][0]["id"], glow);
    assert_eq!(clip["effects"][0]["intensity"], 0.4);
    assert_eq!(clip["effects"][1]["enabled"], false);
    assert_eq!(clip["effects"][1]["intensity"], 0.3);
    assert!(f
        .tool(
            "editor.update_effect",
            json!({"effect_instance_id":glow,"intensity":8})
        )
        .is_err());
    f.tool(
        "editor.remove_effect",
        json!({"effect_instance_id":vignette}),
    )
    .unwrap();
    f.tool("editor.remove_mask", json!({"mask_id":mask_id}))
        .unwrap();
    let clip = f.tool("editor.get_clip", json!({})).unwrap();
    assert_eq!(clip["effects"].as_array().unwrap().len(), 1);
    assert_eq!(clip["masks"].as_array().unwrap().len(), 1);
}

#[tokio::test]
#[ignore = "uses a real authenticated CLI and may consume model credits"]
async fn live_agent_creates_advanced_keyframes_from_natural_language() {
    use framebridge_rust_studio_lib::{
        agents::discovery::discover_installed_agents,
        db::models::AgentProfile,
        paths::SecretStore,
        video_editor::{
            ai::{
                agent_orchestrator::extract_transaction_from_text, onboarding::invoke_agent_once,
            },
            transactions::{commit_transaction, preview_transaction},
        },
    };

    let wanted = std::env::var("FRAMEBRIDGE_LIVE_AGENT").expect("set FRAMEBRIDGE_LIVE_AGENT");
    let agent = discover_installed_agents()
        .into_iter()
        .find(|d| d.adapter_kind == wanted && d.installed)
        .expect("selected live CLI is unavailable");
    let profile = AgentProfile {
        id: format!("advanced-live-{wanted}"),
        name: agent.display_name,
        adapter_kind: agent.adapter_kind,
        executable_path: agent.executable_path,
        input_mode: if agent.capabilities.supports_stdin {
            "stdin".into()
        } else {
            "arg".into()
        },
        timeout_secs: 90,
        deadline_policy: None,
        adapter_options: None,
        args: Vec::new(),
        model_arg_flag: None,
        env: Default::default(),
        working_dir_override: None,
        endpoint_url: None,
        secret_ref: None,
        has_secret: false,
        default_model: None,
        last_used_model: None,
        manual_models: Vec::new(),
        is_default: false,
        created_at: String::new(),
        updated_at: String::new(),
    };
    let f = Fixture::new(false);
    let source = f.root.join("live-color-bars.mp4");
    let gen = std::process::Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "smptebars=s=320x180:r=24:d=6",
            "-threads",
            "1",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        gen.status.success(),
        "{}",
        String::from_utf8_lossy(&gen.stderr)
    );
    let asset = framebridge_rust_studio_lib::video_editor::media::probe_and_build_asset(
        &f.id,
        &source,
        false,
        "",
        &f.db.paths,
    )
    .unwrap();
    f.db.upsert_asset(&asset).unwrap();
    let mut fixture_project = f.db.get_project(&f.id).unwrap().unwrap();
    fixture_project.timeline.tracks[2].clips[0].asset_id = Some(asset.id.clone());
    fixture_project.timeline.recompute_duration();
    f.db.save_project_timeline(&f.id, None, fixture_project.timeline, false)
        .unwrap();
    let before = f.db.get_project(&f.id).unwrap().unwrap();
    let request = "Animate the selected clip from 80% scale to 120% over four seconds. At two seconds move it toward the upper right. Rotate it smoothly from 0 to 15 degrees and fade opacity from 0 to 100% during the first 500 milliseconds. Use smooth easing.";
    let prompt = build_auto_skill_nle_prompt(
        &f.db,
        &before,
        NleAgentMode::Edit,
        NlePermissionPolicy::AllowRoutine,
        EditingProtocol::StructuredJsonPlan,
        request,
        true,
        &["scene".into()],
        false,
        false,
        &[],
    );
    let model = std::env::var("FRAMEBRIDGE_LIVE_MODEL").ok();
    eprintln!(
        "Agent {wanted}, discovery auth {}, model {}",
        agent.auth_status,
        model.as_deref().unwrap_or("agent default")
    );
    let response = invoke_agent_once(
        &profile,
        &SecretStore::new(f.root.join("secrets.json")),
        &f.root,
        &prompt,
        model,
        90,
    )
    .await
    .expect("live provider failed");
    let tx = extract_transaction_from_text(&response)
        .expect("agent did not return a structured transaction");
    assert_eq!(tx.project_id, f.id);
    assert_eq!(tx.base_revision, before.revision);
    let validation = preview_transaction(&f.db, &tx, NlePermissionPolicy::AllowRoutine).unwrap();
    assert!(validation.valid, "{:?}", validation.errors);
    let output = commit_transaction(&f.db, &tx, NlePermissionPolicy::AllowRoutine, false).unwrap();
    let clip = &output.project.timeline.tracks[2].clips[0];
    let sample = |props: &[&str], at: i64| {
        let track = clip
            .keyframes
            .iter()
            .find(|track| props.contains(&track.property.as_str()))
            .expect("agent omitted animated property");
        evaluate_track(track, at, 0.0)
    };
    assert!((sample(&["scale"], 0) - 0.8).abs() < 1e-6);
    assert!((sample(&["scale"], 4_000_000) - 1.2).abs() < 1e-6);
    assert!((sample(&["rotation", "rotationDeg"], 0)).abs() < 1e-6);
    assert!((sample(&["rotation", "rotationDeg"], 4_000_000) - 15.0).abs() < 1e-6);
    // "At two seconds move" can mean reaching the new position or starting the move there.
    for (properties, direction) in [
        (&["x", "positionX"][..], 1.0),
        (&["y", "positionY"][..], -1.0),
    ] {
        let value_at_two = direction * sample(properties, 2_000_000);
        let track = clip
            .keyframes
            .iter()
            .find(|track| properties.contains(&track.property.as_str()))
            .unwrap();
        assert!(
            value_at_two > 0.0
                || (value_at_two.abs() < 1e-9
                    && track.keyframes.iter().any(|key| key.time_us == 2_000_000)
                    && direction * sample(properties, 3_000_000) > 0.0)
        );
    }
    assert!((sample(&["opacity"], 0)).abs() < 1e-6);
    assert!((sample(&["opacity"], 500_000) - 1.0).abs() < 1e-6);
    let follow_request = "Move the final scale keyframe to 5 seconds, change rotation to minus 10 degrees and keep all other animation properties unchanged.";
    let follow_prompt = build_auto_skill_nle_prompt(
        &f.db,
        &output.project,
        NleAgentMode::Edit,
        NlePermissionPolicy::AllowRoutine,
        EditingProtocol::StructuredJsonPlan,
        follow_request,
        true,
        &["scene".into()],
        false,
        false,
        &[],
    );
    let follow = invoke_agent_once(
        &profile,
        &SecretStore::new(f.root.join("secrets.json")),
        &f.root,
        &follow_prompt,
        std::env::var("FRAMEBRIDGE_LIVE_MODEL").ok(),
        90,
    )
    .await
    .expect("live follow-up failed");
    let follow_tx =
        extract_transaction_from_text(&follow).expect("follow-up did not produce a transaction");
    assert_eq!(follow_tx.project_id, f.id);
    assert_eq!(follow_tx.base_revision, output.project.revision);
    let follow_validation =
        preview_transaction(&f.db, &follow_tx, NlePermissionPolicy::AllowRoutine).unwrap();
    assert!(follow_validation.valid, "{:?}", follow_validation.errors);
    let updated =
        commit_transaction(&f.db, &follow_tx, NlePermissionPolicy::AllowRoutine, false).unwrap();

    let mut expected = output.project.timeline.clone();
    let tracks = &mut expected.tracks[2].clips[0].keyframes;
    let scale = tracks
        .iter_mut()
        .find(|track| track.property == "scale")
        .unwrap();
    scale.keyframes.last_mut().unwrap().time_us = 5_000_000;
    let rotation = tracks
        .iter_mut()
        .find(|track| ["rotation", "rotationDeg"].contains(&track.property.as_str()))
        .unwrap();
    rotation.keyframes.last_mut().unwrap().value = -10.0;
    let timeline_json = |project: &framebridge_rust_studio_lib::video_editor::types::NleProject| {
        serde_json::to_value(&project.timeline).unwrap()
    };
    assert_eq!(
        timeline_json(&updated.project),
        serde_json::to_value(&expected).unwrap()
    );
    let checkpoint = updated
        .checkpoint
        .expect("follow-up must create a checkpoint");
    let restored = f.db.restore_checkpoint(&f.id, &checkpoint.id).unwrap();
    assert_eq!(timeline_json(&restored), timeline_json(&output.project));

    use framebridge_rust_studio_lib::video_editor::{render, types::NleRenderRequest};
    let video = f.root.join("live-keyframes.mp4");
    let req = NleRenderRequest {
        project_id: f.id.clone(),
        output_path: video.to_string_lossy().into_owned(),
        format: "mp4".into(),
        width: 320,
        height: 180,
        fps: RationalFps { num: 24, den: 1 },
        video_codec: "h264".into(),
        audio_codec: None,
        preset: "fast".into(),
        video_bitrate_kbps: None,
        audio_bitrate_kbps: None,
        crf: Some(20),
        use_hardware: false,
        burn_subtitles: false,
        transparent_alpha: false,
        range_start_us: None,
        range_end_us: None,
    };
    let (args, _) = render::build_ffmpeg_command_args(
        &updated.project.timeline,
        &std::collections::HashMap::from([(asset.id.clone(), asset)]),
        &req,
        "libx264",
        None,
        &f.root,
        &video,
    )
    .unwrap();
    let result = std::process::Command::new("ffmpeg")
        .args(["-filter_complex_threads", "1"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(render::verify_exported_file(&video, true).unwrap() > 0);
    if let Some(dir) = std::env::var_os("FRAMEBRIDGE_ADVANCED_EVIDENCE_DIR") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(video, dir.join(format!("live-keyframes-{wanted}.mp4"))).unwrap();
        let record = json!({
            "agent": wanted,
            "protocol": "structured_json_plan",
            "prompts": [request, follow_request],
            "generatedContextAndSkill": [prompt, follow_prompt],
            "operationResponses": [tx.operations, follow_tx.operations],
            "validation": [validation, follow_validation],
            "revisionSequence": [before.revision, output.project.revision, updated.project.revision, restored.revision],
            "timelineBefore": timeline_json(&before),
            "timelineAfterFirst": timeline_json(&output.project),
            "timelineAfterFollowup": timeline_json(&updated.project),
            "timelineAfterCheckpointRestore": timeline_json(&restored)
        });
        std::fs::write(
            dir.join(format!("live-keyframes-{wanted}.json")),
            serde_json::to_vec_pretty(&record).unwrap(),
        )
        .unwrap();
    }
    println!(
        "LIVE_ADVANCED_KEYFRAMES agent={wanted} revision={} -> {} -> {} -> {}",
        before.revision, output.project.revision, updated.project.revision, restored.revision
    );
}

#[test]
fn ffmpeg_export_matches_speed_curve_source_frames() {
    use framebridge_rust_studio_lib::video_editor::{
        keyframes::timeline_us_to_source_us, media::probe_and_build_asset,
        render::build_ffmpeg_command_args, types::NleRenderRequest,
    };
    use std::{collections::HashMap, process::Command};

    let f = Fixture::new(false);
    let source = f.root.join("source-frame-index.mp4");
    let output = f.root.join("speed-curve.mp4");
    // Frame n uses Y=25+n at 24 fps, preserving a machine-readable source-time indicator.
    let make = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "nullsrc=s=160x90:r=24:d=8,geq=lum='25+N':cb=128:cr=128",
            "-threads",
            "1",
            "-c:v",
            "libx264",
            "-crf",
            "0",
        ])
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        make.status.success(),
        "{}",
        String::from_utf8_lossy(&make.stderr)
    );
    let asset = probe_and_build_asset(&f.id, &source, false, "", &f.db.paths).unwrap();
    f.db.upsert_asset(&asset).unwrap();
    let mut p = f.db.get_project(&f.id).unwrap().unwrap();
    let clip = &mut p.timeline.tracks[2].clips[0];
    clip.asset_id = Some(asset.id.clone());
    clip.duration_us = 4_000_000;
    p.timeline.recompute_duration();
    f.db.save_project_timeline(&f.id, None, p.timeline, false)
        .unwrap();
    f.tool(
        "editor.set_speed_curve",
        json!({"points":[{"position":0,"speed":1},{"position":0.25,"speed":3},
        {"position":0.7,"speed":0.25},{"position":1,"speed":1}]}),
    )
    .unwrap();
    let p = f.db.get_project(&f.id).unwrap().unwrap();
    let req = NleRenderRequest {
        project_id: f.id.clone(),
        output_path: output.to_string_lossy().into_owned(),
        format: "mp4".into(),
        width: 320,
        height: 180,
        fps: RationalFps { num: 24, den: 1 },
        video_codec: "h264".into(),
        audio_codec: None,
        preset: "fast".into(),
        video_bitrate_kbps: None,
        audio_bitrate_kbps: None,
        crf: Some(0),
        use_hardware: false,
        burn_subtitles: false,
        transparent_alpha: false,
        range_start_us: None,
        range_end_us: None,
    };
    let (args, _) = build_ffmpeg_command_args(
        &p.timeline,
        &HashMap::from([(asset.id.clone(), asset)]),
        &req,
        "libx264",
        None,
        &f.root,
        &output,
    )
    .unwrap();
    let render = Command::new("ffmpeg")
        .args(["-filter_complex_threads", "1"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        render.status.success(),
        "{}",
        String::from_utf8_lossy(&render.stderr)
    );

    let clip = &p.timeline.tracks[2].clips[0];
    for time_us in [500_000, 1_000_000, 1_500_000, 2_500_000, 3_500_000] {
        let frame = Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-ss",
                &format!("{:.6}", time_us as f64 / 1e6),
                "-i",
            ])
            .arg(&output)
            .args([
                "-frames:v",
                "1",
                "-threads",
                "1",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "yuv420p",
                "-",
            ])
            .output()
            .unwrap();
        assert!(frame.status.success());
        assert!(!frame.stdout.is_empty());
        let actual = i64::from(frame.stdout[90 * 320 + 160]) - 25;
        let source_time =
            timeline_us_to_source_us(time_us, clip.duration_us, &clip.speed_ramp, clip.speed);
        let expected = (source_time as f64 * 24.0 / 1e6).round() as i64;
        assert!(
            (actual - expected).abs() <= 3,
            "t={time_us}us, source frame {actual}, expected {expected}"
        );
    }
    if let Some(dir) = std::env::var_os("FRAMEBRIDGE_ADVANCED_EVIDENCE_DIR") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(output, dir.join("speed-curve.mp4")).unwrap();
    }
}

#[test]
fn export_mask_filters_intersect_existing_alpha() {
    use framebridge_rust_studio_lib::video_editor::masking::build_mask_filters;
    use std::process::Command;
    let f = Fixture::new(false);
    f.tool(
        "editor.apply_mask",
        json!({"shape":"ellipse","width":0.5,"height":0.6,"feather":0}),
    )
    .unwrap();
    f.tool(
        "editor.apply_mask",
        json!({"shape":"rectangle","x":0.6,"width":0.5,"height":0.9,"feather":0}),
    )
    .unwrap();
    let project = f.db.get_project(&f.id).unwrap().unwrap();
    let masks = &project.timeline.tracks[2].clips[0].masks;
    let filter = build_mask_filters(masks).join(",");
    let out = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=red:s=160x90",
            "-filter_threads",
            "1",
            "-vf",
            &filter,
            "-frames:v",
            "1",
            "-threads",
            "1",
            "-pix_fmt",
            "yuva420p",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let alpha = |x: usize, y: usize| out.stdout[160 * 90 * 3 / 2 + y * 160 + x];
    assert_eq!(alpha(80, 45), 255);
    assert_eq!(alpha(130, 45), 0, "point belongs only to the second mask");
    assert_eq!(alpha(48, 45), 0, "point belongs only to the first mask");
}

#[test]
fn audio_tools_apply_pan_and_fades_to_decoded_samples() {
    use framebridge_rust_studio_lib::video_editor::audio::build_audio_filters;
    use std::process::Command;

    let f = Fixture::new(false);
    f.tool("editor.set_pan", json!({"pan":0.5})).unwrap();
    f.tool(
        "editor.set_fade",
        json!({"fade_in_us":1_000_000,"fade_out_us":2_000_000}),
    )
    .unwrap();
    assert!(f.tool("editor.set_pan", json!({"pan":5})).is_err());
    assert!(f
        .tool("editor.set_fade", json!({"fade_out_us":7_000_000}))
        .is_err());
    let p = f.db.get_project(&f.id).unwrap().unwrap();
    let clip = &p.timeline.tracks[2].clips[0];
    let filters = build_audio_filters(&clip.audio, 6_000_000, 1.0).join(",");
    let raw = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=6",
            "-af",
            &filters,
            "-ac",
            "2",
            "-ar",
            "48000",
            "-f",
            "f32le",
            "-",
        ])
        .output()
        .unwrap();
    assert!(
        raw.status.success(),
        "{}",
        String::from_utf8_lossy(&raw.stderr)
    );
    let rms = |seconds: f64, channel: usize| {
        let offset = (seconds * 48_000.0) as usize * 8;
        let window = &raw.stdout[offset..offset + 4800 * 8];
        (window
            .chunks_exact(8)
            .map(|frame| {
                let at = channel * 4;
                let sample = f32::from_le_bytes(frame[at..at + 4].try_into().unwrap());
                f64::from(sample * sample)
            })
            .sum::<f64>()
            / 4800.0)
            .sqrt()
    };
    let level = rms(2.0, 1);
    assert!(level > 0.05);
    assert!((rms(2.0, 0) / level - 0.5).abs() < 0.03);
    assert!((rms(0.45, 1) / level - 0.5).abs() < 0.03);
    assert!((rms(4.95, 1) / level - 0.5).abs() < 0.03);
}
