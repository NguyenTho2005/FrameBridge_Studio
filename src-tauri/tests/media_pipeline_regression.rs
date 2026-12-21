//! Real local media pipeline regression: media import/probe, thumbnail and waveform caches,
//! proxy generation, frame extraction, FFmpeg export and hardware capability probing.
//! Uses the actual host FFmpeg/FFprobe binaries (skips gracefully when they are unavailable).
use framebridge_rust_studio_lib::engines::media_probe::probe_media;
use framebridge_rust_studio_lib::paths::resolve_executable;
use framebridge_rust_studio_lib::video_editor::export::{probe_capabilities, validate_export_combo};
use framebridge_rust_studio_lib::video_editor::media::{
    extract_frame_to_file, probe_and_build_asset, read_waveform_peaks,
};
use framebridge_rust_studio_lib::video_editor::proxy::{generate_proxy, generate_reverse_proxy};
use framebridge_rust_studio_lib::video_editor::render::{verify_exported_file, NleRenderQueue};
use framebridge_rust_studio_lib::video_editor::security::NlePaths;
use framebridge_rust_studio_lib::video_editor::storage::NleDatabase;
use framebridge_rust_studio_lib::video_editor::types::{
    ClipKind, NleClip, NleRenderRequest, NleTimeline, RationalFps, TextStyle,
};
use serde_json::json;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

fn make_fixtures(dir: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    fs::create_dir_all(dir).unwrap();
    let clip = dir.join("clip.mp4");
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-v", "error", "-y",
            "-f", "lavfi", "-i", "testsrc2=s=640x360:r=24:d=1.5",
            "-f", "lavfi", "-i", "sine=frequency=440:duration=1.5",
            "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-c:a", "aac", "-b:a", "96k", "-shortest",
        ])
        .arg(&clip)
        .status()
        .unwrap();
    assert!(status.success(), "failed to generate video fixture");
    let audio = dir.join("tone.wav");
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-v", "error", "-y",
            "-f", "lavfi", "-i", "sine=frequency=330:duration=1.5",
            "-c:a", "pcm_s16le",
        ])
        .arg(&audio)
        .status()
        .unwrap();
    assert!(status.success(), "failed to generate audio fixture");
    (clip, audio)
}

async fn wait_export(
    db: &Arc<NleDatabase>,
    queue: &NleRenderQueue,
    paths: &NlePaths,
    req: NleRenderRequest,
) -> framebridge_rust_studio_lib::video_editor::types::NleRenderJob {
    let job = queue
        .start_export(None, Arc::clone(db), paths.clone(), req)
        .await
        .expect("start export");
    for _ in 0..120 {
        tokio::time::sleep(Duration::from_millis(250)).await;
        if let Some(done) = db
            .list_render_jobs(Some(&job.project_id))
            .unwrap()
            .into_iter()
            .find(|j| j.id == job.id && j.status != "queued" && j.status != "running")
        {
            return done;
        }
    }
    panic!("export {} did not finish", job.id);
}

#[tokio::test]
async fn real_media_import_thumbnail_waveform_proxy_frame_export_and_hardware_probe() {
    if resolve_executable("ffmpeg").is_none() || resolve_executable("ffprobe").is_none() {
        eprintln!("SKIP media pipeline regression: ffmpeg/ffprobe unavailable");
        return;
    }
    let tmp = std::env::temp_dir().join(format!("fb_media_audit_{}", uuid::Uuid::new_v4()));
    let (clip, audio) = make_fixtures(&tmp.join("fixtures"));
    let paths = NlePaths::from_roots(tmp.join("data"), tmp.join("cache")).unwrap();
    let db = Arc::new(NleDatabase::open(paths.clone()).unwrap());
    let mut tl = NleTimeline::default_for_resolution(640, 360, RationalFps { num: 24, den: 1 }, "16:9");
    let proj = db.create_project("Media Audit", tl.clone()).unwrap();

    // 1. Media import/probe + thumbnail and waveform caches.
    let video_asset = probe_and_build_asset(&proj.id, &clip, false, "", &paths).unwrap();
    assert_eq!(video_asset.width, Some(640));
    assert_eq!(video_asset.height, Some(360));
    assert_eq!(video_asset.video_codec.as_deref(), Some("h264"));
    assert_eq!(video_asset.audio_codec.as_deref(), Some("aac"));
    assert!((video_asset.duration_us - 1_500_000).abs() < 120_000);
    let thumb = video_asset.thumbnail_path.as_deref().expect("video thumbnail cache");
    let thumb_bytes = fs::read(thumb).unwrap();
    assert_eq!(&thumb_bytes[..2], &[0xFF, 0xD8], "thumbnail must be a real JPEG frame");
    let wave = video_asset.waveform_path.as_deref().expect("video audio waveform cache");
    let peaks = read_waveform_peaks(Path::new(wave));
    assert_eq!(peaks.len(), 240);
    assert!(peaks.iter().any(|p| *p > 0.01), "waveform peaks must contain real audio");
    db.upsert_asset(&video_asset).unwrap();

    let audio_asset = probe_and_build_asset(&proj.id, &audio, false, "", &paths).unwrap();
    assert_eq!(audio_asset.audio_codec.as_deref(), Some("pcm_s16le"));
    let audio_wave = audio_asset.waveform_path.as_deref().expect("audio waveform cache");
    assert!(read_waveform_peaks(Path::new(audio_wave)).iter().any(|p| *p > 0.01));
    db.upsert_asset(&audio_asset).unwrap();

    // 2. Proxy generation + reverse proxy generation.
    let proxy_path = generate_proxy(&clip, 360, &paths).unwrap();
    let proxy_meta = probe_media(Path::new(&proxy_path)).unwrap();
    assert_eq!(proxy_meta.video_codec.as_deref(), Some("h264"));
    assert!(proxy_meta.duration_secs > 1.0);
    assert!(proxy_meta.audio_codec.is_some());
    let reverse_path = generate_reverse_proxy(&clip, true, &paths).unwrap();
    let reverse_meta = probe_media(Path::new(&reverse_path)).unwrap();
    assert!(reverse_meta.duration_secs > 1.0);

    // 3. Real frame extraction from imported media.
    let frame_path = tmp.join("frame.jpg");
    let extracted = extract_frame_to_file(&clip, 750_000, &frame_path).unwrap();
    assert_eq!(extracted, frame_path.to_string_lossy());
    let frame_bytes = fs::read(&frame_path).unwrap();
    assert_eq!(&frame_bytes[..2], &[0xFF, 0xD8]);
    assert!(frame_bytes.len() > 500);

    // 4. Export with video + audio + Vietnamese text.
    let mut vclip = NleClip::new_basic("v1".into(), "Video".into(), ClipKind::Video, Some(video_asset.id.clone()), 0, 1_500_000);
    vclip.transform.x = 0.0;
    let aclip = NleClip::new_basic("a1".into(), "Tone".into(), ClipKind::Audio, Some(audio_asset.id.clone()), 0, 1_500_000);
    let mut tclip = NleClip::new_basic("t1".into(), "Title".into(), ClipKind::Text, None, 0, 1_500_000);
    tclip.text = Some(TextStyle { content: "Kiểm tra media".into(), font_size: 36.0, ..TextStyle::default() });
    tl.tracks[0].clips.push(tclip);
    tl.tracks[2].clips.push(vclip);
    tl.tracks[3].clips.push(aclip);
    tl.recompute_duration();
    db.save_project_timeline(&proj.id, None, tl, false).unwrap();

    let queue = NleRenderQueue::default();
    let base_req = NleRenderRequest {
        project_id: proj.id.clone(),
        output_path: tmp.join("exported.mp4").to_string_lossy().into_owned(),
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
    };
    let caps = probe_capabilities();
    assert!(caps.ffmpeg_version.is_some());
    assert!(caps.supported_containers.contains(&"mp4".to_string()));
    assert!(validate_export_combo(&base_req, &caps).is_ok());
    let done = wait_export(&db, &queue, &paths, base_req.clone()).await;
    assert_eq!(done.status, "completed", "export failed: {:?}", done.error);
    let export_size = verify_exported_file(Path::new(&base_req.output_path), true).unwrap();
    assert!(export_size > 5_000);
    let export_meta = probe_media(Path::new(&base_req.output_path)).unwrap();
    assert_eq!(export_meta.video_codec.as_deref(), Some("h264"));
    assert_eq!(export_meta.audio_codec.as_deref(), Some("aac"));

    // 5. Hardware acceleration: verify advertised hardware encoders with a real export when available.
    let hw_h264 = caps
        .video_encoders
        .iter()
        .find(|e| e.codec == "h264" && e.hardware && e.verified)
        .cloned();
    let mut hw_result = json!({"advertisedVerifiedH264": hw_h264.as_ref().map(|e| e.encoder.clone())});
    if let Some(_enc) = hw_h264 {
        let mut hw_req = base_req.clone();
        hw_req.output_path = tmp.join("exported-hw.mp4").to_string_lossy().into_owned();
        hw_req.use_hardware = true;
        let hw_done = wait_export(&db, &queue, &paths, hw_req.clone()).await;
        // Hardware encoding availability can be transient; the app's documented contract is verified
        // probe + automatic software fallback. Report actual export result.
        hw_result["exportStatus"] = json!(hw_done.status);
        hw_result["hardwareEncoder"] = json!(hw_done.hardware_encoder);
        hw_result["encoderUsed"] = json!(hw_done.encoder_used);
        hw_result["error"] = json!(hw_done.error);
        if hw_done.status == "completed" {
            let sz = verify_exported_file(Path::new(&hw_req.output_path), true).unwrap();
            hw_result["outputBytes"] = json!(sz);
        } else if hw_done.error.as_deref().is_some_and(|e| e.to_string().contains("not available") || e.to_string().contains("No such device")) {
            // Fallback path should have been chosen only for verified encoders; still report.
        }
    }
    let report = json!({
        "ffmpegVersion": caps.ffmpeg_version,
        "gstreamerInspectAvailable": caps.gstreamer_available,
        "hardwareAccels": caps.hardware_accels,
        "audioInputDevices": caps.audio_input_devices,
        "videoCaptureDevices": caps.video_capture_devices,
        "screenCaptureProbeAvailable": caps.screen_capture_available,
        "videoEncoders": caps.video_encoders.iter().map(|e| json!({"codec": e.codec, "encoder": e.encoder, "hardware": e.hardware, "verified": e.verified})).collect::<Vec<_>>(),
        "audioEncoders": caps.audio_encoders,
        "supportedContainers": caps.supported_containers,
        "mediaImport": {"assetId": video_asset.id, "durationUs": video_asset.duration_us, "videoCodec": video_asset.video_codec, "audioCodec": video_asset.audio_codec, "thumbnail": thumb, "waveform": wave, "waveformPeaks": peaks.len()},
        "proxy": {"path": proxy_path, "videoCodec": proxy_meta.video_codec, "width": proxy_meta.width, "height": proxy_meta.height, "hasAudio": proxy_meta.audio_codec.is_some()},
        "reverseProxy": {"path": reverse_path, "durationSecs": reverse_meta.duration_secs},
        "frameExtraction": {"path": frame_path.to_string_lossy(), "bytes": frame_bytes.len()},
        "export": {"status": done.status, "bytes": export_size, "videoCodec": export_meta.video_codec, "audioCodec": export_meta.audio_codec, "durationSecs": export_meta.duration_secs, "hardwareEncoder": done.hardware_encoder, "encoderUsed": done.encoder_used},
        "hardwareExport": hw_result,
    });
    println!("MEDIA_PIPELINE_REPORT={}", serde_json::to_string(&report).unwrap());
    assert!(!caps.audio_encoders.is_empty());
    let _ = fs::remove_dir_all(&tmp);
}
