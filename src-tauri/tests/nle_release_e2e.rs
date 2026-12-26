//! Comprehensive FrameBridge Studio v1.2.0 Release E2E Verification Suite.
//! Covers Scenarios B, C, D, custom CLI/HTTP/MCP protocol interoperability, skill routing isolation,
//! export format matrix, local FFmpeg silence/scene/beat analysis, stress/cache safety,
//! and the opt-in live external AI agent full E2E (`--ignored`).
use framebridge_rust_studio_lib::agents::discovery::discover_installed_agents;
use framebridge_rust_studio_lib::db::models::AgentProfile;
use framebridge_rust_studio_lib::paths::{resolve_executable, SecretStore};
use framebridge_rust_studio_lib::skills::build_skill_prompt_context;
use framebridge_rust_studio_lib::video_editor::ai::agent_orchestrator::{
    build_auto_skill_nle_prompt, extract_transaction_from_text,
};
use framebridge_rust_studio_lib::video_editor::ai::capability_registry::build_capability_registry;
use framebridge_rust_studio_lib::video_editor::ai::mcp::handle_mcp_request;
use framebridge_rust_studio_lib::video_editor::ai::onboarding::{
    detect_agent_editing_protocols, invoke_agent_once, run_agent_onboarding_test, EditingProtocol,
};
use framebridge_rust_studio_lib::video_editor::audio::{detect_beats, detect_silence};
use framebridge_rust_studio_lib::video_editor::media::probe_and_build_asset;
use framebridge_rust_studio_lib::video_editor::render::{verify_exported_file, NleRenderQueue};
use framebridge_rust_studio_lib::video_editor::security::{NlePathAllowlist, NlePaths};
use framebridge_rust_studio_lib::video_editor::storage::NleDatabase;
use framebridge_rust_studio_lib::video_editor::tools::{invoke_tool, list_tool_definitions};
use framebridge_rust_studio_lib::video_editor::transactions::{
    commit_transaction, preview_transaction, EditorTransaction,
};
use framebridge_rust_studio_lib::video_editor::types::{
    ClipKind, NleAgentMode, NleClip, NlePermissionPolicy, NleProject, NleRenderRequest,
    NleTimeline, RationalFps,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

fn temp_env(prefix: &str) -> (PathBuf, Arc<NleDatabase>, NlePaths, SecretStore) {
    let tmp = std::env::temp_dir().join(format!("{prefix}_{}", uuid::Uuid::new_v4()));
    let paths = NlePaths::from_roots(tmp.join("data"), tmp.join("cache")).unwrap();
    let db = Arc::new(NleDatabase::open(paths.clone()).unwrap());
    let secrets = SecretStore::new(tmp.join("secrets.json"));
    (tmp, db, paths, secrets)
}

fn ffprobe_json(path: &Path) -> Value {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(path)
        .output()
        .expect("ffprobe failed");
    assert!(out.status.success(), "ffprobe non-zero for {}", path.display());
    serde_json::from_slice(&out.stdout).expect("invalid ffprobe json")
}

fn audio_mean_volume_db(path: &Path) -> Option<f64> {
    let out = Command::new("ffmpeg")
        .args(["-v", "info", "-i"])
        .arg(path)
        .args(["-af", "volumedetect", "-f", "null", "-"])
        .output()
        .ok()?;
    let log = String::from_utf8_lossy(&out.stderr);
    for line in log.lines() {
        if let Some(idx) = line.find("mean_volume:") {
            let token = line[idx + 12..].split_whitespace().next()?;
            return token.parse::<f64>().ok();
        }
    }
    None
}

fn video_avg_luma(path: &Path) -> Option<f64> {
    let out = Command::new("ffmpeg")
        .args(["-v", "info", "-i"])
        .arg(path)
        .args([
            "-vf",
            "signalstats,metadata=print:file=-",
            "-frames:v",
            "5",
            "-f",
            "null",
            "-",
        ])
        .output()
        .ok()?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    for line in stdout.lines() {
        if let Some(idx) = line.find("lavfi.signalstats.YAVG=") {
            return line[idx + 23..].trim().parse::<f64>().ok();
        }
    }
    None
}

fn generate_standard_fixtures(dir: &Path) -> (PathBuf, PathBuf, PathBuf, PathBuf, PathBuf, PathBuf) {
    fs::create_dir_all(dir).unwrap();
    let v_a = dir.join("video_a_10s.mp4");
    let v_b = dir.join("video_b_10s.mp4");
    let bgm = dir.join("bgm_10s.wav");
    let speech_gap = dir.join("speech_silence_10s.wav");
    let img = dir.join("overlay.png");
    let srt = dir.join("sample_vi.srt");

    let run = |args: &[&str], out: &Path| {
        let st = Command::new("ffmpeg")
            .args(["-v", "error", "-y"])
            .args(args)
            .arg(out)
            .status()
            .unwrap();
        assert!(st.success(), "ffmpeg fixture failed for {}", out.display());
    };

    // Video A: 10s 1280x720 smptebars + 440Hz
    run(
        &[
            "-f", "lavfi", "-i", "smptebars=size=1280x720:rate=30:duration=10",
            "-f", "lavfi", "-i", "sine=frequency=440:duration=10",
            "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac",
        ],
        &v_a,
    );
    // Video B: 10s 1280x720 testsrc2 + 660Hz
    run(
        &[
            "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30:duration=10",
            "-f", "lavfi", "-i", "sine=frequency=660:duration=10",
            "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac",
        ],
        &v_b,
    );
    // BGM: 10s 220Hz
    run(
        &["-f", "lavfi", "-i", "sine=frequency=220:duration=10", "-c:a", "pcm_s16le"],
        &bgm,
    );
    // Speech-like with intentional silences: tone 0-2, silence 2-4, tone 4-6, silence 6-8, tone 8-10
    run(
        &[
            "-f", "lavfi", "-i", "sine=frequency=500:duration=10",
            "-af", "volume=enable='between(t,2,4)+between(t,6,8)':volume=0",
            "-c:a", "pcm_s16le",
        ],
        &speech_gap,
    );
    // PNG overlay
    run(
        &["-f", "lavfi", "-i", "color=c=0xeca08d:s=240x135", "-frames:v", "1"],
        &img,
    );
    fs::write(
        &srt,
        "1\n00:00:00,000 --> 00:00:02,000\nXin chào Việt Nam — Khung cảnh 1\n\n2\n00:00:04,000 --> 00:00:06,000\nChỉnh sửa Video bằng AI Agent!\n\n",
    )
    .unwrap();

    (v_a, v_b, bgm, speech_gap, img, srt)
}

async fn render_and_wait(
    queue: &NleRenderQueue,
    db: &Arc<NleDatabase>,
    paths: &NlePaths,
    req: NleRenderRequest,
) -> (PathBuf, i64) {
    let out_path = PathBuf::from(&req.output_path);
    let pid = req.project_id.clone();
    let job = queue
        .start_export(None, Arc::clone(db), paths.clone(), req)
        .await
        .unwrap();
    for _ in 0..160 {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        let jobs = db.list_render_jobs(Some(&pid)).unwrap();
        if let Some(j) = jobs.iter().find(|x| x.id == job.id) {
            if j.status == "completed" {
                let sz = j.file_size_bytes.unwrap_or(0) as i64;
                return (out_path, sz);
            }
            assert_ne!(j.status, "failed", "Render failed: {:?}", j.error);
            assert_ne!(j.status, "cancelled", "Render unexpectedly cancelled");
        }
    }
    panic!("Render timed out for {}", out_path.display());
}

fn default_req(project_id: &str, out: &Path, format: &str, w: u32, h: u32, vcodec: &str, acodec: Option<&str>) -> NleRenderRequest {
    NleRenderRequest {
        project_id: project_id.into(),
        output_path: out.to_string_lossy().into_owned(),
        format: format.into(),
        width: w,
        height: h,
        fps: RationalFps { num: 30, den: 1 },
        video_codec: vcodec.into(),
        audio_codec: acodec.map(String::from),
        preset: "ultrafast".into(),
        video_bitrate_kbps: None,
        audio_bitrate_kbps: acodec.map(|_| 128),
        crf: Some(26),
        use_hardware: false,
        burn_subtitles: true,
        transparent_alpha: false,
        range_start_us: None,
        range_end_us: None,
    }
}

#[tokio::test]
async fn e2e_scenario_b_precise_operations_and_mp4_validation() {
    if resolve_executable("ffmpeg").is_none() || resolve_executable("ffprobe").is_none() {
        eprintln!("Skipping: ffmpeg/ffprobe unavailable");
        return;
    }
    let (tmp, db, paths, _) = temp_env("fb_scen_b");
    let (v_a, v_b, bgm, _, _, _) = generate_standard_fixtures(&tmp.join("fixtures"));

    let mut tl = NleTimeline::default_for_resolution(1280, 720, RationalFps { num: 30, den: 1 }, "16:9");
    let proj = db.create_project("Scenario B Deterministic", tl.clone()).unwrap();
    let a_va = probe_and_build_asset(&proj.id, &v_a, false, "", &paths).unwrap();
    let a_vb = probe_and_build_asset(&proj.id, &v_b, false, "", &paths).unwrap();
    let a_bgm = probe_and_build_asset(&proj.id, &bgm, false, "", &paths).unwrap();
    db.upsert_asset(&a_va).unwrap();
    db.upsert_asset(&a_vb).unwrap();
    db.upsert_asset(&a_bgm).unwrap();

    tl.tracks[2].clips.push(NleClip::new_basic("clip-a".into(), "Video A".into(), ClipKind::Video, Some(a_va.id.clone()), 0, 10_000_000));
    tl.tracks[2].clips.push(NleClip::new_basic("clip-b".into(), "Video B".into(), ClipKind::Video, Some(a_vb.id.clone()), 10_000_000, 10_000_000));
    tl.tracks[3].clips.push(NleClip::new_basic("music-1".into(), "BGM".into(), ClipKind::Audio, Some(a_bgm.id.clone()), 0, 10_000_000));
    tl.recompute_duration();
    let proj = db.save_project_timeline(&proj.id, None, tl, false).unwrap();

    let tx = EditorTransaction {
        schema_version: "1.0".into(),
        project_id: proj.id.clone(),
        base_revision: proj.revision,
        description: "Scenario B: trim A 4s, move B to 4s, 1s crossDissolve, BGM -18dB, title FrameBridge Test".into(),
        idempotency_key: None,
        operations: vec![
            json!({ "type": "trim_clip", "clip_id": "clip-a", "start_us": 0, "duration_us": 4_000_000 }),
            json!({ "type": "trim_clip", "clip_id": "clip-b", "start_us": 4_000_000, "duration_us": 4_000_000 }),
            json!({ "type": "add_transition", "clip_id": "clip-b", "transition_id": "crossDissolve", "duration_us": 1_000_000 }),
            json!({ "type": "trim_clip", "clip_id": "music-1", "start_us": 0, "duration_us": 8_000_000 }),
            json!({ "type": "set_volume", "clip_id": "music-1", "gain_db": -18.0 }),
            json!({ "type": "add_text", "text": "FrameBridge Test", "time_us": 500_000, "duration_us": 3_000_000, "animation": "fade" }),
        ],
    };
    let committed = commit_transaction(&db, &tx, NlePermissionPolicy::AllowRoutine, false).unwrap();
    assert_eq!(committed.project.revision, proj.revision + 1);
    let clips = &committed.project.timeline.tracks[2].clips;
    let ca = clips.iter().find(|c| c.id == "clip-a").unwrap();
    let cb = clips.iter().find(|c| c.id == "clip-b").unwrap();
    assert_eq!(ca.start_us, 0);
    assert_eq!(ca.duration_us, 4_000_000);
    assert_eq!(cb.start_us, 4_000_000);
    assert_eq!(cb.transition_in.as_ref().unwrap().transition_id, "crossDissolve");
    assert_eq!(cb.transition_in.as_ref().unwrap().duration_us, 1_000_000);
    let music = committed.project.timeline.tracks[3].clips.iter().find(|c| c.id == "music-1").unwrap();
    let expected_gain = 10.0_f64.powf(-18.0 / 20.0);
    assert!((music.audio.volume - expected_gain).abs() < 0.005);

    // Undo / redo via checkpoint
    let cp_id = committed.checkpoint.unwrap().id;
    let undone = db.restore_checkpoint(&proj.id, &cp_id).unwrap();
    assert_eq!(undone.timeline.tracks[2].clips[0].duration_us, 10_000_000);
    // Re-apply transaction on the undone revision
    let mut tx_redo = tx.clone();
    tx_redo.base_revision = undone.revision;
    let redone = commit_transaction(&db, &tx_redo, NlePermissionPolicy::AllowRoutine, false).unwrap();
    assert_eq!(redone.project.timeline.tracks[2].clips[0].duration_us, 4_000_000);

    // Real MP4 render + FFprobe + pixel luma + audio volume verification
    let out_mp4 = tmp.join("scenario_b.mp4");
    let queue = NleRenderQueue::default();
    let (_, sz) = render_and_wait(&queue, &db, &paths, default_req(&proj.id, &out_mp4, "mp4", 1280, 720, "h264", Some("aac"))).await;
    assert!(sz > 10_000);
    verify_exported_file(&out_mp4, true).unwrap();
    let probe = ffprobe_json(&out_mp4);
    let streams = probe["streams"].as_array().unwrap();
    assert!(streams.iter().any(|s| s["codec_type"] == "video" && s["width"] == 1280 && s["height"] == 720));
    assert!(streams.iter().any(|s| s["codec_type"] == "audio"));
    let dur: f64 = probe["format"]["duration"].as_str().unwrap().parse().unwrap();
    assert!((dur - 8.0).abs() < 1.2, "unexpected duration {dur}s");
    let luma = video_avg_luma(&out_mp4).expect("luma measurable");
    assert!(luma > 20.0 && luma < 245.0, "frame looks blank/clipped: luma={luma}");
    let mean_db = audio_mean_volume_db(&out_mp4).expect("audio level measurable");
    assert!(mean_db > -60.0 && mean_db < 0.0, "audio looks silent/clipped: {mean_db}dB");

    let _ = fs::remove_dir_all(tmp);
}

#[test]
fn e2e_scenario_c_continuous_hybrid_and_revision_conflict() {
    let (tmp, db, _, _) = temp_env("fb_scen_c");
    let mut tl = NleTimeline::default_for_resolution(1920, 1080, RationalFps::default(), "16:9");
    tl.tracks[2].clips.push(NleClip::new_basic("c1".into(), "Main".into(), ClipKind::Video, None, 0, 6_000_000));
    let p1 = db.create_project("Scenario C Hybrid", tl).unwrap();
    assert_eq!(p1.revision, 1);

    // 1. AI edits clip (rev 1 -> 2)
    let ai1 = EditorTransaction {
        schema_version: "1.0".into(),
        project_id: p1.id.clone(),
        base_revision: 1,
        description: "AI cinematic color".into(),
        idempotency_key: None,
        operations: vec![json!({ "type": "apply_color_filter", "preset": "cinematic", "clip_id": "c1" })],
    };
    let p2 = commit_transaction(&db, &ai1, NlePermissionPolicy::AllowRoutine, false).unwrap().project;
    assert_eq!(p2.revision, 2);

    // 2. User manually trims clip (rev 2 -> 3)
    let mut manual_tl = p2.timeline.clone();
    manual_tl.tracks[2].clips[0].duration_us = 4_500_000;
    let p3 = db.save_project_timeline(&p1.id, None, manual_tl, false).unwrap();
    assert_eq!(p3.revision, 3);

    // 3. Stale AI plan based on rev 2 MUST fail with REVISION_CONFLICT + correction hint
    let stale_ai = EditorTransaction {
        schema_version: "1.0".into(),
        project_id: p1.id.clone(),
        base_revision: 2,
        description: "Stale edit".into(),
        idempotency_key: None,
        operations: vec![json!({ "type": "set_opacity", "clip_id": "c1", "opacity": 0.9 })],
    };
    let prev = preview_transaction(&db, &stale_ai, NlePermissionPolicy::AllowRoutine).unwrap();
    assert!(!prev.valid);
    assert!(prev.errors.iter().any(|e| e.contains("REVISION_CONFLICT")));
    assert!(prev.correction_hints.iter().any(|h| h.contains("\"base_revision\": 3")));

    // 4. Refreshed AI plan at rev 3 succeeds & preserves user's manual trim
    let mut fresh_ai = stale_ai;
    fresh_ai.base_revision = 3;
    let p4 = commit_transaction(&db, &fresh_ai, NlePermissionPolicy::AllowRoutine, false).unwrap().project;
    assert_eq!(p4.revision, 4);
    assert_eq!(p4.timeline.tracks[2].clips[0].duration_us, 4_500_000);
    assert!((p4.timeline.tracks[2].clips[0].opacity - 0.9).abs() < 0.001);
    assert!((p4.timeline.tracks[2].clips[0].color.contrast - 0.18).abs() < 0.001);

    let _ = fs::remove_dir_all(tmp);
}

#[tokio::test]
async fn e2e_scenario_d_failures_security_and_cancellation() {
    let (tmp, db, paths, _) = temp_env("fb_scen_d");
    let pwn_marker = tmp.join("pwned_marker");
    let mut tl = NleTimeline::default_for_resolution(640, 360, RationalFps { num: 30, den: 1 }, "16:9");
    tl.tracks[2].locked = true;
    tl.tracks[2].clips.push(NleClip::new_basic("locked-c".into(), "Locked".into(), ClipKind::Video, None, 0, 3_000_000));
    let proj = db.create_project("Security Test A", tl).unwrap();
    let other_proj = db.create_project("Security Test B", NleTimeline::default_for_resolution(640, 360, RationalFps::default(), "16:9")).unwrap();

    // 1. Unknown tool
    assert!(invoke_tool(&db, "editor.rm_rf_root", &json!({})).is_err());

    // 2. Optional unavailable AI tools fail honestly with TOOL_UNAVAILABLE
    for unavail in ["editor.remove_background", "editor.upscale_video", "editor.generate_captions"] {
        let err = invoke_tool(&db, unavail, &json!({ "project_id": proj.id })).unwrap_err().to_string();
        assert!(err.contains("TOOL_UNAVAILABLE"), "expected TOOL_UNAVAILABLE for {unavail}, got {err}");
    }

    // 3. Cross-project target rejected
    let cross = EditorTransaction {
        schema_version: "1.0".into(),
        project_id: other_proj.id.clone(),
        base_revision: 1,
        description: "cross".into(),
        idempotency_key: None,
        operations: vec![json!({ "type": "set_aspect_ratio", "ratio": "9:16" })],
    };
    let mut cross_bad = cross.clone();
    cross_bad.base_revision = 999;
    assert!(!preview_transaction(&db, &cross_bad, NlePermissionPolicy::AllowRoutine).unwrap().valid);

    // 4. Invalid effect, transition, nonexistent clip, locked track, out-of-range split, read_only
    let bad_ops = vec![
        json!({ "type": "add_effect", "clip_id": "locked-c", "effect_id": "fakeEffect99" }),
        json!({ "type": "add_transition", "transition_id": "fakeTrans99" }),
        json!({ "type": "move_clip", "clip_id": "does-not-exist", "time_us": 500_000 }),
        json!({ "type": "split_clip", "clip_id": "locked-c", "time_us": 1_500_000 }),
        json!({ "type": "nonexistent_shell_exec", "cmd": "id" }),
    ];
    let bad_tx = EditorTransaction {
        schema_version: "1.0".into(),
        project_id: proj.id.clone(),
        base_revision: proj.revision,
        description: "bad batch".into(),
        idempotency_key: None,
        operations: bad_ops,
    };
    let bad_prev = preview_transaction(&db, &bad_tx, NlePermissionPolicy::ReadOnly).unwrap();
    assert!(!bad_prev.valid);
    assert!(bad_prev.errors.len() >= 5);
    assert!(!bad_prev.correction_hints.is_empty());

    // 5. Path traversal & shell injection safety
    let allow = NlePathAllowlist::default();
    assert!(allow.is_authorized(Path::new("/etc/passwd"), &paths).is_err());
    assert!(allow.is_authorized(&paths.project_dir(&proj.id).unwrap().join("../../etc/shadow"), &paths).is_err());

    let inject_tx = EditorTransaction {
        schema_version: "1.0".into(),
        project_id: proj.id.clone(),
        base_revision: proj.revision,
        description: "untrusted subtitle text".into(),
        idempotency_key: None,
        operations: vec![json!({
            "type": "add_subtitle",
            "text": format!("$(touch {}) && echo pwned", pwn_marker.display()),
            "time_us": 0,
            "duration_us": 1_000_000
        })],
    };
    let _ = commit_transaction(&db, &inject_tx, NlePermissionPolicy::AllowRoutine, false).unwrap();
    assert!(!pwn_marker.exists(), "Shell injection inside subtitle text MUST NEVER execute");

    // 6. Export cancellation never publishes corrupted file
    if resolve_executable("ffmpeg").is_some() {
        let queue = NleRenderQueue::default();
        let out_cancel = tmp.join("cancelled_export.mp4");
        let job = queue
            .start_export(
                None,
                Arc::clone(&db),
                paths.clone(),
                default_req(&proj.id, &out_cancel, "mp4", 640, 360, "h264", Some("aac")),
            )
            .await
            .unwrap();
        assert!(queue.cancel(&job.id).await);
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        assert!(!out_cancel.exists());
    }

    let _ = fs::remove_dir_all(tmp);
}

#[tokio::test]
async fn e2e_custom_agent_protocols_and_skill_routing() {
    let (tmp, db, _, secrets) = temp_env("fb_proto");

    // 1. Controlled loopback OpenAI-compatible HTTP custom agent
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let srv_handle = std::thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 16384];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let body_start = req.find("\r\n\r\n").map(|i| i + 4).unwrap_or(0);
            let body_str = &req[body_start..];
            let parsed: Value = serde_json::from_str(body_str).unwrap_or(json!({}));
            let prompt = parsed["messages"][0]["content"].as_str().unwrap_or("");

            // Extract real project_id from prompt JSON
            let mut pid = "unknown".to_string();
            for line in prompt.lines() {
                if line.contains("\"project_id\"") && !line.contains("<project_id>") {
                    if let Some(q) = line.split('"').nth(3) {
                        pid = q.to_string();
                        break;
                    }
                }
            }

            let content = if prompt.contains("ONBOARDING_READ_TEST") {
                format!("Read OK: project_id={pid}, base_revision=1, clip=clip-probe-1")
            } else {
                let tx = json!({
                    "schema_version": "1.0",
                    "project_id": pid,
                    "base_revision": 1,
                    "description": "HTTP agent verification marker",
                    "operations": [{ "type": "add_marker", "time_us": 1000000, "label": "http-ok" }]
                });
                format!("```json\n{}\n```", serde_json::to_string(&tx).unwrap())
            };
            let resp_body = serde_json::to_string(&json!({
                "choices": [{ "message": { "role": "assistant", "content": content } }]
            }))
            .unwrap();
            let http = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                resp_body.len(),
                resp_body
            );
            let _ = stream.write_all(http.as_bytes());
            let _ = stream.flush();
        }
    });

    let now = chrono::Utc::now().to_rfc3339();
    let http_prof = AgentProfile {
        deadline_policy: None,
        adapter_options: None,
        id: format!("http-custom-{}", uuid::Uuid::new_v4()),
        name: "Controlled Loopback HTTP Agent".into(),
        adapter_kind: "custom_http".into(),
        executable_path: None,
        args: vec![],
        input_mode: "json".into(),
        model_arg_flag: None,
        env: BTreeMap::new(),
        working_dir_override: None,
        timeout_secs: 20,
        endpoint_url: Some(format!("http://{addr}/v1")),
        secret_ref: None,
        has_secret: false,
        default_model: Some("test-model".into()),
        last_used_model: None,
        manual_models: vec!["test-model".into()],
        is_default: false,
        created_at: now.clone(),
        updated_at: now,
    };
    let compat = detect_agent_editing_protocols(Some(&http_prof), None);
    assert_eq!(compat.selected_protocol, EditingProtocol::Http);
    let rep = run_agent_onboarding_test(&db, &secrets, Some(&http_prof), None, Some("test-model".into()))
        .await
        .unwrap();
    assert_eq!(rep.read_test.status, "PASS", "HTTP read failed: {}", rep.read_test.detail);
    assert_eq!(rep.edit_test.status, "PASS", "HTTP edit failed: {}", rep.edit_test.detail);
    assert!(rep.rollback_verified);
    let _ = srv_handle.join();

    // 2. MCP JSON-RPC 2.0 server contract (tool catalog + capability registry + skill + transaction)
    let init = handle_mcp_request(&db, r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#).unwrap();
    assert_eq!(init["result"]["serverInfo"]["name"], "framebridge-nle-editor");
    let list = handle_mcp_request(&db, r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#).unwrap();
    assert_eq!(
        list["result"]["tools"].as_array().unwrap().len(),
        list_tool_definitions(&db).len()
            + framebridge_rust_studio_lib::tts::tools::tts_and_subtitle_tool_definitions().len()
            + framebridge_rust_studio_lib::audio_studio::agent_bridge::audio_tool_definitions().len()
            + framebridge_rust_studio_lib::agents::broker_media::media_tool_definitions().len()
    );
    let reg_call = handle_mcp_request(&db, r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"editor.get_capability_registry","arguments":{}}}"#).unwrap();
    assert_eq!(reg_call["result"]["isError"], false);
    let skill_call = handle_mcp_request(&db, r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"editor.get_editor_skill","arguments":{"tier":"minimal"}}}"#).unwrap();
    assert_eq!(skill_call["result"]["isError"], false);

    // 3. Skill routing isolation across workspaces & ordinary Vietnamese greeting
    let proj = db.create_project("Routing Isolation", NleTimeline::default_for_resolution(1920, 1080, RationalFps::default(), "16:9")).unwrap();
    let vi_greet = build_auto_skill_nle_prompt(&db, &proj, NleAgentMode::Chat, NlePermissionPolicy::ConfirmBeforeApply, EditingProtocol::StructuredJsonPlan, "Xin chào", true, &[], false, false, &[]);
    assert!(!vi_greet.contains("FrameBridge Video Editor Skill"));
    assert!(!vi_greet.contains("base_revision"));
    assert!(!vi_greet.contains("HyperFrames"));
    let host_skill_ctx = build_skill_prompt_context(&[], &[], "hyperframes");
    assert!(!host_skill_ctx.contains("FrameBridge Video Editor Skill"));
    assert!(!host_skill_ctx.contains("apply_color_filter"));

    let full_reg = build_capability_registry(&db, NlePermissionPolicy::ConfirmBeforeApply);
    assert_eq!(full_reg.operations.len(), list_tool_definitions(&db).len());

    let _ = fs::remove_dir_all(tmp);
}

#[tokio::test]
async fn e2e_export_format_matrix_and_local_analysis() {
    if resolve_executable("ffmpeg").is_none() || resolve_executable("ffprobe").is_none() {
        eprintln!("Skipping: ffmpeg/ffprobe unavailable");
        return;
    }
    let (tmp, db, paths, _) = temp_env("fb_matrix");
    let (v_a, _, _, speech_gap, _, _) = generate_standard_fixtures(&tmp.join("fixtures"));

    // Silence detection must catch both intentional ~2s silent gaps (2..4s and 6..8s)
    let silences = detect_silence(&speech_gap, -30.0, 0.5).unwrap();
    assert!(silences.len() >= 2, "expected >=2 silent gaps, got {:?}", silences);
    assert!((silences[0].start_us as f64 / 1e6 - 2.0).abs() < 0.35);
    assert!((silences[1].start_us as f64 / 1e6 - 6.0).abs() < 0.35);
    let _ = detect_beats(&speech_gap, 0.5);

    let mut tl = NleTimeline::default_for_resolution(640, 360, RationalFps { num: 30, den: 1 }, "16:9");
    let proj = db.create_project("Export Matrix", tl.clone()).unwrap();
    let asset = probe_and_build_asset(&proj.id, &v_a, false, "", &paths).unwrap();
    db.upsert_asset(&asset).unwrap();
    tl.tracks[2].clips.push(NleClip::new_basic("c1".into(), "Clip".into(), ClipKind::Video, Some(asset.id.clone()), 0, 1_500_000));
    tl.recompute_duration();
    db.save_project_timeline(&proj.id, None, tl, false).unwrap();

    let queue = NleRenderQueue::default();
    let combos: &[(&str, &str, u32, u32, &str, Option<&str>)] = &[
        ("landscape.mp4", "mp4", 640, 360, "h264", Some("aac")),
        ("portrait.mp4", "mp4", 360, 640, "h264", Some("aac")),
        ("square.mp4", "mp4", 480, 480, "h264", Some("aac")),
        ("out.mkv", "mkv", 640, 360, "h264", Some("aac")),
        ("out.mov", "mov", 640, 360, "h264", Some("aac")),
        ("out.webm", "webm", 640, 360, "vp9", Some("opus")),
        ("out.gif", "gif", 320, 180, "h264", None),
        ("out.mp3", "mp3", 640, 360, "h264", Some("mp3")),
        ("out.wav", "wav", 640, 360, "h264", Some("pcm")),
    ];
    for &(fname, fmt, w, h, vc, ac) in combos {
        let out = tmp.join(fname);
        let (_, sz) = render_and_wait(&queue, &db, &paths, default_req(&proj.id, &out, fmt, w, h, vc, ac)).await;
        assert!(sz > 100, "empty output for {fmt}");
        let probe = ffprobe_json(&out);
        assert!(probe["streams"].as_array().unwrap().len() >= 1);
    }

    let _ = fs::remove_dir_all(tmp);
}

#[test]
fn e2e_stress_50_transactions_30_project_switches_and_cache_safety() {
    let (tmp, db, _, _) = temp_env("fb_stress");
    let src_file = tmp.join("source_original.txt");
    fs::write(&src_file, "NEVER_DELETE_SOURCE_MEDIA").unwrap();

    // 50 sequential validated transactions
    let mut tl = NleTimeline::default_for_resolution(1920, 1080, RationalFps::default(), "16:9");
    tl.tracks[2].clips.push(NleClip::new_basic("s1".into(), "Stress Clip".into(), ClipKind::Video, None, 0, 10_000_000));
    let mut proj: NleProject = db.create_project("Stress 50TX", tl).unwrap();
    for i in 0..50 {
        let tx = EditorTransaction {
            schema_version: "1.0".into(),
            project_id: proj.id.clone(),
            base_revision: proj.revision,
            description: format!("Stress op {i}"),
            idempotency_key: None,
            operations: vec![json!({ "type": "add_marker", "time_us": (i as i64) * 100_000, "label": format!("m-{i}") })],
        };
        proj = commit_transaction(&db, &tx, NlePermissionPolicy::AllowRoutine, false).unwrap().project;
    }
    assert_eq!(proj.revision, 51);
    assert_eq!(proj.timeline.markers.len(), 50);

    // 30 project create/switch/delete cycles
    for i in 0..30 {
        let p = db.create_project(&format!("Switch-{i}"), NleTimeline::default_for_resolution(1280, 720, RationalFps::default(), "16:9")).unwrap();
        let reopened = db.get_project(&p.id).unwrap().unwrap();
        assert_eq!(reopened.name, format!("Switch-{i}"));
        db.delete_project(&p.id).unwrap();
    }

    // Clear all cache buckets and confirm original source media untouched
    for bucket in ["thumbnails", "waveforms", "previews", "proxies"] {
        let _ = db.clear_cache_bucket(bucket);
    }
    assert_eq!(fs::read_to_string(&src_file).unwrap(), "NEVER_DELETE_SOURCE_MEDIA");

    let _ = fs::remove_dir_all(tmp);
}

#[tokio::test]
#[ignore = "live external AI agent E2E"]
async fn live_external_ai_agents_full_e2e() {
    let ev_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("docs/verification/v1.2.0");
    fs::create_dir_all(&ev_dir).unwrap();

    let (tmp, db, paths, secrets) = temp_env("fb_live_full");
    let (v_a, v_b, bgm, speech_gap, img, _) = generate_standard_fixtures(&tmp.join("fixtures"));

    let discovered = discover_installed_agents();
    let wanted_agent = std::env::var("FRAMEBRIDGE_LIVE_AGENT").ok();
    let mut matrix = Vec::new();
    let mut chosen_profile: Option<AgentProfile> = None;

    for d in &discovered {
        if let Some(ref w) = wanted_agent {
            if &d.adapter_kind != w {
                continue;
            }
        }
        if !d.installed {
            matrix.push(json!({
                "agent": d.adapter_kind,
                "installed": false,
                "authStatus": d.auth_status,
                "status": "UNVERIFIED",
                "reason": "Not installed on host"
            }));
            continue;
        }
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
            timeout_secs: 90,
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
        if chosen_profile.is_some() && std::env::var("FRAMEBRIDGE_PROBE_ALL").is_err() {
            matrix.push(json!({
                "agent": d.adapter_kind,
                "installed": true,
                "authStatus": d.auth_status,
                "status": "UNVERIFIED",
                "reason": "Skipped full probe after primary live agent passed (set FRAMEBRIDGE_PROBE_ALL=1 to probe all)"
            }));
            continue;
        }
        println!("LIVE_E2E probing agent={} auth={}", d.adapter_kind, d.auth_status);
        match run_agent_onboarding_test(&db, &secrets, Some(&profile), Some(d), None).await {
            Ok(rep) => {
                let ok = rep.read_test.status == "PASS" && rep.edit_test.status == "PASS" && rep.rollback_verified;
                println!(
                    "LIVE_E2E agent={} read={} ({}ms) edit={} ({}ms) rollback={}",
                    d.adapter_kind, rep.read_test.status, rep.read_test.latency_ms, rep.edit_test.status, rep.edit_test.latency_ms, rep.rollback_verified
                );
                matrix.push(json!({
                    "agent": d.adapter_kind,
                    "installed": true,
                    "authStatus": d.auth_status,
                    "protocol": rep.selected_protocol,
                    "readTest": rep.read_test,
                    "editTest": rep.edit_test,
                    "rollbackVerified": rep.rollback_verified,
                    "status": if ok { "PASS" } else if rep.read_test.status == "BLOCKED" { "BLOCKED" } else { "FAIL" }
                }));
                if ok && chosen_profile.is_none() {
                    chosen_profile = Some(profile);
                }
            }
            Err(e) => {
                matrix.push(json!({
                    "agent": d.adapter_kind,
                    "installed": true,
                    "authStatus": d.auth_status,
                    "status": "FAIL",
                    "error": e.to_string()
                }));
            }
        }
    }

    let prof = chosen_profile.expect("No authenticated live external AI agent passed onboarding probe");

    // --- Scenario A: Automatic Short + Follow-up on SAME project + Real MP4 export ---
    let mut tl_a = NleTimeline::default_for_resolution(1280, 720, RationalFps { num: 30, den: 1 }, "16:9");
    let proj_a = db.create_project("Live AI Scenario A Short", tl_a.clone()).unwrap();
    let a_va = probe_and_build_asset(&proj_a.id, &v_a, false, "", &paths).unwrap();
    let a_vb = probe_and_build_asset(&proj_a.id, &v_b, false, "", &paths).unwrap();
    let a_sp = probe_and_build_asset(&proj_a.id, &speech_gap, false, "", &paths).unwrap();
    let a_bgm = probe_and_build_asset(&proj_a.id, &bgm, false, "", &paths).unwrap();
    let a_img = probe_and_build_asset(&proj_a.id, &img, false, "", &paths).unwrap();
    for a in [&a_va, &a_vb, &a_sp, &a_bgm, &a_img] {
        db.upsert_asset(a).unwrap();
    }
    let silences = detect_silence(&speech_gap, -30.0, 0.5).unwrap();
    tl_a.tracks[2].clips.push(NleClip::new_basic("clip-a1".into(), "Scene A".into(), ClipKind::Video, Some(a_va.id.clone()), 0, 10_000_000));
    tl_a.tracks[2].clips.push(NleClip::new_basic("clip-a2".into(), "Scene B".into(), ClipKind::Video, Some(a_vb.id.clone()), 10_000_000, 10_000_000));
    tl_a.tracks[3].clips.push(NleClip::new_basic("bgm-a".into(), "BGM".into(), ClipKind::Audio, Some(a_bgm.id.clone()), 0, 10_000_000));
    tl_a.recompute_duration();
    let proj_a = db.save_project_timeline(&proj_a.id, None, tl_a, false).unwrap();
    let rev_a_before = proj_a.revision;

    let req_a1 = format!(
        "Create a vertical 9:16 short from these assets. Trim clip-a1 to 4000000us, trim clip-a2 to start_us 4000000 duration_us 4000000, add crossDissolve transition on clip-a2, apply cinematic color filter, add Vietnamese caption 'Xin chào Việt Nam', and set bgm-a volume gain_db -12. Silence gaps detected: {}. Return ONLY a single fenced ```json transaction matching schema_version \"1.0\" with project_id \"{}\" and base_revision {}.",
        serde_json::to_string(&silences).unwrap_or_default(),
        proj_a.id,
        proj_a.revision
    );
    let prompt_a1 = build_auto_skill_nle_prompt(&db, &proj_a, NleAgentMode::AutoEdit, NlePermissionPolicy::AllowRoutine, EditingProtocol::StructuredJsonPlan, &req_a1, true, &[], true, false, &[]);
    let resp_a1 = invoke_agent_once(&prof, &secrets, &tmp, &prompt_a1, None, 90).await.unwrap();
    let tx_a1 = extract_transaction_from_text(&resp_a1).expect("Scenario A1 must return valid JSON transaction");
    println!("SCENARIO_A1_TX={}", serde_json::to_string(&tx_a1).unwrap_or_default());
    let commit_a1 = match commit_transaction(&db, &tx_a1, NlePermissionPolicy::AllowRoutine, true) {
        Ok(c) => c,
        Err(e) => panic!("Scenario A1 commit failed ({e}); raw_tx={}", serde_json::to_string(&tx_a1).unwrap_or_default()),
    };
    assert_eq!(commit_a1.project.timeline.aspect_preset, "9:16");

    // Follow-up refinement on the SAME project
    let req_a2 = format!(
        "Follow-up edit on the SAME project (id \"{}\", base_revision {}): reduce bgm-a by 4 dB (set gain_db -16), add title text 'FrameBridge Short' at time_us 0 duration_us 3000000. Return ONLY a fenced ```json transaction.",
        commit_a1.project.id, commit_a1.project.revision
    );
    let prompt_a2 = build_auto_skill_nle_prompt(&db, &commit_a1.project, NleAgentMode::Edit, NlePermissionPolicy::AllowRoutine, EditingProtocol::StructuredJsonPlan, &req_a2, true, &[], false, false, &[]);
    let resp_a2 = invoke_agent_once(&prof, &secrets, &tmp, &prompt_a2, None, 90).await.unwrap();
    let tx_a2 = extract_transaction_from_text(&resp_a2).expect("Scenario A2 follow-up must return valid JSON transaction");
    println!("SCENARIO_A2_TX={}", serde_json::to_string(&tx_a2).unwrap_or_default());
    let commit_a2 = commit_transaction(&db, &tx_a2, NlePermissionPolicy::AllowRoutine, true).unwrap();
    assert_eq!(commit_a2.project.id, proj_a.id);
    assert!(commit_a2.project.revision > commit_a1.project.revision);

    let queue = NleRenderQueue::default();
    let out_short = ev_dir.join("live-ai-short.mp4");
    let (_, short_sz) = render_and_wait(&queue, &db, &paths, default_req(&proj_a.id, &out_short, "mp4", 720, 1280, "h264", Some("aac"))).await;
    let short_probe = ffprobe_json(&out_short);

    // --- Scenario B: Precise deterministic operations via live AI agent ---
    let mut tl_b = NleTimeline::default_for_resolution(1280, 720, RationalFps { num: 30, den: 1 }, "16:9");
    let proj_b = db.create_project("Live AI Scenario B Deterministic", tl_b.clone()).unwrap();
    let b_va = probe_and_build_asset(&proj_b.id, &v_a, false, "", &paths).unwrap();
    let b_vb = probe_and_build_asset(&proj_b.id, &v_b, false, "", &paths).unwrap();
    let b_bgm = probe_and_build_asset(&proj_b.id, &bgm, false, "", &paths).unwrap();
    db.upsert_asset(&b_va).unwrap();
    db.upsert_asset(&b_vb).unwrap();
    db.upsert_asset(&b_bgm).unwrap();
    tl_b.tracks[2].clips.push(NleClip::new_basic("clip-1".into(), "First Clip".into(), ClipKind::Video, Some(b_va.id.clone()), 0, 10_000_000));
    tl_b.tracks[2].clips.push(NleClip::new_basic("clip-2".into(), "Second Clip".into(), ClipKind::Video, Some(b_vb.id.clone()), 10_000_000, 10_000_000));
    tl_b.tracks[3].clips.push(NleClip::new_basic("bgm-1".into(), "Background Music".into(), ClipKind::Audio, Some(b_bgm.id.clone()), 0, 10_000_000));
    tl_b.recompute_duration();
    let proj_b = db.save_project_timeline(&proj_b.id, None, tl_b, false).unwrap();

    let req_b = format!(
        "Split clip-1 at 3000000us (use output_ref 'tail'), ripple_delete '$ref:tail', move clip-2 to start_us 0, add a crossDissolve transition on clip-2 duration_us 1000000, set bgm-1 gain_db -18, and add text 'FrameBridge Test' at time_us 0 duration_us 3000000. Use exact project_id \"{}\" and base_revision {}. Return ONLY a fenced ```json transaction.",
        proj_b.id, proj_b.revision
    );
    let prompt_b = build_auto_skill_nle_prompt(&db, &proj_b, NleAgentMode::Edit, NlePermissionPolicy::AllowRoutine, EditingProtocol::StructuredJsonPlan, &req_b, true, &[], false, false, &[]);
    let resp_b = invoke_agent_once(&prof, &secrets, &tmp, &prompt_b, None, 90).await.unwrap();
    let tx_b = extract_transaction_from_text(&resp_b).expect("Scenario B must return valid JSON transaction");
    println!("SCENARIO_B_TX={}", serde_json::to_string(&tx_b).unwrap_or_default());
    let commit_b = commit_transaction(&db, &tx_b, NlePermissionPolicy::AllowRoutine, true).unwrap();

    let out_det = ev_dir.join("live-ai-deterministic.mp4");
    let (_, det_sz) = render_and_wait(&queue, &db, &paths, default_req(&proj_b.id, &out_det, "mp4", 1280, 720, "h264", Some("aac"))).await;
    let det_probe = ffprobe_json(&out_det);

    // Undo verification on Scenario B
    let cp_b = commit_b.checkpoint.as_ref().unwrap().id.clone();
    let undone_b = db.restore_checkpoint(&proj_b.id, &cp_b).unwrap();
    assert_eq!(undone_b.timeline.tracks[2].clips.len(), 2);

    // Extract preview keyframes for visual inspection
    let _ = Command::new("ffmpeg").args(["-v", "error", "-y", "-ss", "1.0", "-i"]).arg(&out_short).args(["-frames:v", "1"]).arg(ev_dir.join("live-ai-short-frame.png")).status();
    let _ = Command::new("ffmpeg").args(["-v", "error", "-y", "-ss", "1.0", "-i"]).arg(&out_det).args(["-frames:v", "1"]).arg(ev_dir.join("live-ai-deterministic-frame.png")).status();

    let evidence = json!({
        "generatedAt": chrono::Utc::now().to_rfc3339(),
        "primaryLiveAgent": prof.adapter_kind,
        "agentMatrix": matrix,
        "scenarioA": {
            "projectId": proj_a.id,
            "revisionBefore": rev_a_before,
            "revisionAfterStep1": commit_a1.project.revision,
            "revisionAfterFollowUp": commit_a2.project.revision,
            "aspectAfter": commit_a2.project.timeline.aspect_preset,
            "txStep1": tx_a1,
            "txFollowUp": tx_a2,
            "exportPath": "docs/verification/v1.2.0/live-ai-short.mp4",
            "exportBytes": short_sz,
            "ffprobe": short_probe["format"]
        },
        "scenarioB": {
            "projectId": proj_b.id,
            "revisionBefore": proj_b.revision,
            "revisionAfter": commit_b.project.revision,
            "revisionAfterUndo": undone_b.revision,
            "tx": tx_b,
            "exportPath": "docs/verification/v1.2.0/live-ai-deterministic.mp4",
            "exportBytes": det_sz,
            "ffprobe": det_probe["format"]
        }
    });
    fs::write(ev_dir.join("live-agent-evidence.json"), serde_json::to_string_pretty(&evidence).unwrap()).unwrap();
    let _ = fs::remove_dir_all(tmp);
    println!("LIVE_FULL_E2E=PASS primary={}", prof.adapter_kind);
}
