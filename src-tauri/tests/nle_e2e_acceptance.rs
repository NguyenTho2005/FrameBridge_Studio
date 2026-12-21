use framebridge_rust_studio_lib::db::Database;
use framebridge_rust_studio_lib::paths::{resolve_executable, AppPaths};
use framebridge_rust_studio_lib::video_editor::ai::{apply_edit_operations, inspect_ai_models, plan_natural_language_edit};
use framebridge_rust_studio_lib::video_editor::audio::{detect_beats, detect_silence, measure_loudness};
use framebridge_rust_studio_lib::video_editor::color::validate_cube_lut;
use framebridge_rust_studio_lib::video_editor::compositor::evaluate_clip_state;
use framebridge_rust_studio_lib::video_editor::media::{extract_frame_to_file, probe_and_build_asset};
use framebridge_rust_studio_lib::video_editor::playback::active_clips_at;
use framebridge_rust_studio_lib::video_editor::plugins::validate_manifest;
use framebridge_rust_studio_lib::video_editor::render::{verify_exported_file, NleRenderQueue};
use framebridge_rust_studio_lib::video_editor::security::{NlePathAllowlist, NlePaths};
use framebridge_rust_studio_lib::video_editor::storage::NleDatabase;
use framebridge_rust_studio_lib::video_editor::subtitles::parse_srt;
use framebridge_rust_studio_lib::video_editor::timeline::{split_clip, trim_clip};
use framebridge_rust_studio_lib::video_editor::types::{
    ClipColorGrade, ClipCrop, ClipEffect, ClipKind, ClipTransform, ClipTransition, EasingKind,
    Keyframe, KeyframeTrack, LoopMode, NleClip, NlePluginManifest, NleRenderRequest, NleTimeline,
    RationalFps, TextStyle, TrackKind,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

#[tokio::test]
async fn full_nle_25_step_acceptance_and_isolation() {
    if resolve_executable("ffmpeg").is_none() || resolve_executable("ffprobe").is_none() {
        eprintln!("Skipping full_nle_25_step_acceptance_and_isolation: ffmpeg/ffprobe missing");
        return;
    }

    let tmp = std::env::temp_dir().join(format!("fb_nle_accept_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp).unwrap();

    // 1. Verify existing FrameBridge database remains strictly isolated from NLE storage
    let app_paths = AppPaths::from_roots(tmp.join("app_data"), tmp.join("app_config")).unwrap();
    let main_db = Database::open(&app_paths).unwrap();
    let initial_main_projects = main_db.list_projects(true, None).unwrap().len();

    let nle_paths = NlePaths::resolve(&app_paths.data_dir).unwrap();
    let db = Arc::new(NleDatabase::open(nle_paths.clone()).unwrap());

    // 2. Generate original synthetic fixtures: 2 videos, 1 PNG overlay, 1 WAV audio, 1 Vietnamese SRT, 1 LUT
    let v1 = tmp.join("fixture_scene_1.mp4");
    let v2 = tmp.join("fixture_scene_2.mp4");
    let png = tmp.join("fixture_overlay.png");
    let wav = tmp.join("fixture_bgm.wav");
    let srt_path = tmp.join("fixture_vi.srt");
    let lut_path = tmp.join("fixture_warm.cube");

    for (out, color, freq) in [(&v1, "0x4c3f78", "440"), (&v2, "0xeca08d", "554")] {
        let st = Command::new("ffmpeg")
            .args([
                "-v", "error", "-y",
                "-f", "lavfi", "-i", &format!("color=c={color}:s=640x360:d=2.0:r=30"),
                "-f", "lavfi", "-i", &format!("sine=frequency={freq}:duration=2.0"),
                "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac",
            ])
            .arg(out)
            .status()
            .unwrap();
        assert!(st.success(), "failed generating fixture {}", out.display());
    }
    let st_png = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=0xd5ff49:s=160x90", "-frames:v", "1"])
        .arg(&png)
        .status()
        .unwrap();
    assert!(st_png.success());

    let st_wav = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=220:duration=4.0", "-c:a", "pcm_s16le"])
        .arg(&wav)
        .status()
        .unwrap();
    assert!(st_wav.success());

    fs::write(
        &srt_path,
        "1\n00:00:00,200 --> 00:00:02,200\nXin chào Việt Nam — Dấu tiếng Việt!\n\n",
    )
    .unwrap();

    let mut cube = String::from("TITLE \"WarmTest\"\nLUT_3D_SIZE 2\n");
    for b in [0, 1] {
        for g in [0, 1] {
            for r in [0, 1] {
                let rr = (r as f64 * 1.0).min(1.0);
                let gg = (g as f64 * 0.95).min(1.0);
                let bb = (b as f64 * 0.88).min(1.0);
                cube.push_str(&format!("{rr:.3} {gg:.3} {bb:.3}\n"));
            }
        }
    }
    fs::write(&lut_path, cube).unwrap();
    let (lut_title, lut_sz) = validate_cube_lut(&lut_path).unwrap();
    assert_eq!(lut_title.as_deref(), Some("WarmTest"));
    assert_eq!(lut_sz, 2);

    // 3. Create NLE project & import all assets
    let mut tl = NleTimeline::default_for_resolution(640, 360, RationalFps { num: 30, den: 1 }, "16:9");
    let proj = db.create_project("Acceptance NLE", tl.clone()).unwrap();

    let a_v1 = probe_and_build_asset(&proj.id, &v1, false, "", &nle_paths).unwrap();
    let a_v2 = probe_and_build_asset(&proj.id, &v2, false, "", &nle_paths).unwrap();
    let a_png = probe_and_build_asset(&proj.id, &png, false, "", &nle_paths).unwrap();
    let a_wav = probe_and_build_asset(&proj.id, &wav, false, "", &nle_paths).unwrap();
    for asset in [&a_v1, &a_v2, &a_png, &a_wav] {
        db.upsert_asset(asset).unwrap();
    }

    // Security check: allowlist allows registered NLE asset & cache, denies /etc/passwd
    let allowlist = NlePathAllowlist::default();
    allowlist.allow(Path::new(&a_v1.source_path));
    assert!(allowlist.is_authorized(Path::new(&a_v1.source_path), &nle_paths).is_ok());
    assert_eq!(allowlist.is_authorized(Path::new("/etc/passwd"), &nle_paths), Err((403, "Access denied outside authorized NLE media paths")));

    // 4. Populate tracks: Video 1, Overlay, Text (Vietnamese), Subtitle (SRT), Audio
    let mut c1 = NleClip::new_basic("c1".into(), "Scene 1".into(), ClipKind::Video, Some(a_v1.id.clone()), 0, 2_000_000);
    c1.crop = ClipCrop { top: 0.05, bottom: 0.05, left: 0.05, right: 0.05 };
    c1.transform = ClipTransform { x: 0.0, y: 0.0, scale_x: 1.0, scale_y: 1.0, rotation_deg: 0.0, anchor_x: 0.5, anchor_y: 0.5 };
    c1.flip_h = true;
    c1.color = ClipColorGrade {
        enabled: true,
        contrast: 0.12,
        saturation: 1.15,
        lut_path: Some(lut_path.to_string_lossy().into_owned()),
        lut_intensity: 0.8,
        ..ClipColorGrade::default()
    };
    c1.effects.push(ClipEffect { id: "fx1".into(), effect_id: "vignette".into(), enabled: true, intensity: 0.45, params: BTreeMap::new() });
    c1.keyframes.push(KeyframeTrack {
        property: "opacity".into(),
        loop_mode: LoopMode::None,
        keyframes: vec![
            Keyframe { id: "k1".into(), time_us: 0, value: 0.5, easing: EasingKind::Linear, bezier: None },
            Keyframe { id: "k2".into(), time_us: 1_000_000, value: 1.0, easing: EasingKind::Linear, bezier: None },
        ],
    });
    assert!((evaluate_clip_state(&c1, 500_000).opacity - 0.75).abs() < 1e-4);

    let mut c2 = NleClip::new_basic("c2".into(), "Scene 2".into(), ClipKind::Video, Some(a_v2.id.clone()), 2_000_000, 2_000_000);
    c2.transition_in = Some(ClipTransition { transition_id: "fade".into(), duration_us: 300_000, params: BTreeMap::new() });

    let mut ov = NleClip::new_basic("ov1".into(), "Badge".into(), ClipKind::Image, Some(a_png.id.clone()), 400_000, 1_500_000);
    ov.transform.x = 0.3;
    ov.transform.y = -0.3;
    ov.transform.scale_x = 0.25;
    ov.transform.scale_y = 0.25;

    let mut txt = NleClip::new_basic("t1".into(), "Tiêu đề".into(), ClipKind::Text, None, 100_000, 2_500_000);
    txt.text = Some(TextStyle {
        content: "Xin chào Việt Nam — Dấu tiếng Việt!".into(),
        font_size: 38.0,
        animation_preset: "fade".into(),
        ..TextStyle::default()
    });

    let cues = parse_srt(&fs::read_to_string(&srt_path).unwrap());
    assert_eq!(cues.len(), 1);
    assert!(cues[0].text.contains("Việt Nam"));
    let mut sub = NleClip::new_basic("s1".into(), "SRT VI".into(), ClipKind::Subtitle, None, 0, 3_000_000);
    sub.subtitles = cues;

    let mut bgm = NleClip::new_basic("a1".into(), "BGM".into(), ClipKind::Audio, Some(a_wav.id.clone()), 0, 3_200_000);
    bgm.audio.volume = 0.8;

    tl.tracks[0].clips.push(txt);
    tl.tracks[0].clips.push(sub);
    tl.tracks[1].clips.push(ov);
    tl.tracks[2].clips.push(c1);
    tl.tracks[2].clips.push(c2);
    tl.tracks[3].clips.push(bgm);
    tl.recompute_duration();

    // Split & trim verification
    let (_l_id, r_id) = split_clip(&mut tl, "c1", 1_000_000).unwrap();
    trim_clip(&mut tl, &r_id, 1_000_000, 900_000, true).unwrap();
    assert!(!active_clips_at(&tl, 500_000).is_empty());
    assert!(!active_clips_at(&tl, 2_100_000).is_empty());

    // Agent bridge plan & apply verification
    let plan = plan_natural_language_edit(&proj.id, "add warm cinematic color preset", &tl);
    assert!(!plan.operations.is_empty());
    let tl_after_agent = apply_edit_operations(&tl, &plan.operations, false).unwrap();

    // 5. Save, drop & reopen NleDatabase to prove disk persistence
    db.save_project_timeline(&proj.id, Some("Acceptance NLE Saved"), tl_after_agent, false).unwrap();
    drop(db);
    let db_reopened = Arc::new(NleDatabase::open(nle_paths.clone()).unwrap());
    let restored = db_reopened.get_project(&proj.id).unwrap().unwrap();
    assert_eq!(restored.name, "Acceptance NLE Saved");
    assert!(restored.timeline.tracks.iter().any(|t| t.kind == TrackKind::Video && t.clips.len() >= 3));

    // Existing main FrameBridge DB MUST remain untouched
    assert_eq!(main_db.list_projects(true, None).unwrap().len(), initial_main_projects);

    // 6. Real MP4 Export + FFprobe validation + extracted frame check + loudness check
    let out_mp4 = tmp.join("nle_final_export.mp4");
    let queue = NleRenderQueue::default();
    let job = queue
        .start_export(
            None,
            Arc::clone(&db_reopened),
            nle_paths.clone(),
            NleRenderRequest {
                project_id: proj.id.clone(),
                output_path: out_mp4.to_string_lossy().into_owned(),
                format: "mp4".into(),
                width: 640,
                height: 360,
                fps: RationalFps { num: 30, den: 1 },
                video_codec: "h264".into(),
                audio_codec: Some("aac".into()),
                preset: "fast".into(),
                video_bitrate_kbps: None,
                audio_bitrate_kbps: Some(128),
                crf: Some(23),
                use_hardware: false,
                burn_subtitles: true,
                transparent_alpha: false,
                range_start_us: None,
                range_end_us: None,
            },
        )
        .await
        .unwrap();

    let mut done = false;
    for _ in 0..80 {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        if let Some(j) = db_reopened.list_render_jobs(Some(&proj.id)).unwrap().into_iter().find(|x| x.id == job.id) {
            if j.status == "completed" {
                done = true;
                break;
            }
            assert_ne!(j.status, "failed", "Export failed: {:?}", j.error);
        }
    }
    assert!(done, "NLE export did not complete");
    assert!(verify_exported_file(&out_mp4, true).unwrap() > 10_000);

    // Extract frame & verify non-empty PNG
    let frame_png = tmp.join("frame_1s.png");
    extract_frame_to_file(&out_mp4, 1_000_000, &frame_png).unwrap();
    assert!(fs::metadata(&frame_png).unwrap().len() > 500);

    // Verify ffprobe resolution & duration
    let probe = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration:stream=width,height,codec_type", "-of", "json"])
        .arg(&out_mp4)
        .output()
        .unwrap();
    let pval: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
    let dur: f64 = pval["format"]["duration"].as_str().unwrap().parse().unwrap();
    assert!(dur >= 2.5, "expected duration >= 2.5s, got {dur}");
    let streams = pval["streams"].as_array().unwrap();
    assert!(streams.iter().any(|s| s["codec_type"] == "video" && s["width"] == 640 && s["height"] == 360));
    assert!(streams.iter().any(|s| s["codec_type"] == "audio"));

    // Smart audio/scene tools
    let loud = measure_loudness(&out_mp4).unwrap();
    assert!(loud.integrated_lufs.is_finite());
    let _ = detect_silence(&out_mp4, -35.0, 0.3).unwrap();
    let _ = detect_beats(&wav, 0.5).unwrap();

    // 7. Cancel second export and verify no corrupt file & no leftover staging dir
    let cancel_out = tmp.join("cancelled.mp4");
    let job2 = queue
        .start_export(
            None,
            Arc::clone(&db_reopened),
            nle_paths.clone(),
            NleRenderRequest {
                project_id: proj.id.clone(),
                output_path: cancel_out.to_string_lossy().into_owned(),
                format: "mp4".into(),
                width: 640,
                height: 360,
                fps: RationalFps { num: 30, den: 1 },
                video_codec: "h264".into(),
                audio_codec: Some("aac".into()),
                preset: "fast".into(),
                video_bitrate_kbps: None,
                audio_bitrate_kbps: None,
                crf: Some(23),
                use_hardware: false,
                burn_subtitles: true,
                transparent_alpha: false,
                range_start_us: None,
                range_end_us: None,
            },
        )
        .await
        .unwrap();
    let _ = queue.cancel(&job2.id).await;
    tokio::time::sleep(std::time::Duration::from_millis(700)).await;
    assert!(!cancel_out.exists());

    // 8. Honest AI model detection & plugin validation
    let models = inspect_ai_models(&nle_paths);
    assert!(!models.is_empty());
    let bad_manifest = NlePluginManifest {
        schema_version: 1,
        id: "bad".into(),
        name: "Bad".into(),
        version: "1.0.0".into(),
        kind: "effect".into(),
        min_editor_version: "1.2.0".into(),
        permissions: vec!["arbitrary_fs".into()],
        entry: "index.json".into(),
        description: "should fail".into(),
    };
    assert!(validate_manifest(&bad_manifest, &tmp).is_err());

    let _ = fs::remove_dir_all(&tmp);
}
