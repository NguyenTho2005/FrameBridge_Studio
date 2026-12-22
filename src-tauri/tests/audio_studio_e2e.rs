//! Integration & E2E verification for FrameBridge Studio v1.5.0 Audio Studio.
use framebridge_rust_studio_lib::audio_studio::agent_bridge::{
    audio_tool_definitions, invoke_audio_tool, AudioToolContext,
};
use framebridge_rust_studio_lib::audio_studio::custom_engines::{
    delete_custom_engine, import_custom_engine, list_custom_engines,
};
use framebridge_rust_studio_lib::audio_studio::editor::{
    analyze_audio_file, mix_audio_tracks, process_audio_edit, AudioEditRequest, AudioMixTrack,
};
use framebridge_rust_studio_lib::audio_studio::model_manager::{
    build_preflight, delete_model_from_disk, import_local_model, preview_delete_model,
    sha256_file, verify_installed_model,
};
use framebridge_rust_studio_lib::audio_studio::storage::{
    cleanup_audio_storage, dir_size_bytes, migrate_storage_location,
};
use framebridge_rust_studio_lib::audio_studio::AudioStudioManager;
use framebridge_rust_studio_lib::db::models::AudioModelRecord;
use framebridge_rust_studio_lib::db::Database;
use framebridge_rust_studio_lib::paths::{AppPaths, SecretStore};
use framebridge_rust_studio_lib::tts::TtsManager;
use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

fn make_sandbox(tag: &str) -> (PathBuf, Arc<AppPaths>, Arc<Database>, Arc<AudioStudioManager>) {
    let base = std::env::temp_dir().join(format!("fb_audio_e2e_{tag}_{}", uuid::Uuid::new_v4()));
    let paths = Arc::new(
        AppPaths::from_roots_with_cache(
            base.join("data"),
            base.join("config"),
            base.join("cache"),
        )
        .unwrap(),
    );
    let db = Arc::new(Database::open(&paths).unwrap());
    let audio = Arc::new(AudioStudioManager::new());
    (base, paths, db, audio)
}

#[tokio::test]
async fn model_lifecycle_delete_reclaim_refs_import_corrupt_cleanup_migrate() {
    let (base, paths, db, audio) = make_sandbox("lifecycle");

    // MODEL TEST 01: Clean XDG state has zero loaded workers
    let hw = audio.hardware_status(&paths, &db).await;
    assert!(hw.active_workers.is_empty());

    // Prepare user-generated audio & voice files that MUST survive all deletes/cleanups
    let gen_dir = paths.audio_data_dir.join("generated");
    fs::create_dir_all(&gen_dir).unwrap();
    let user_wav = gen_dir.join("user_narration.wav");
    fs::write(&user_wav, vec![42u8; 4096]).unwrap();

    // MODEL TEST 05 & 08: Managed model with real bytes + shared workspace refs
    let rev_dir = paths.audio_data_dir.join("models/test-model/rev1");
    fs::create_dir_all(&rev_dir).unwrap();
    let weight_file = rev_dir.join("model.bin");
    fs::write(&weight_file, vec![7u8; 2_000_000]).unwrap();
    let weight_sha = sha256_file(&weight_file).unwrap();
    let partial_dir = paths.audio_cache_dir.join("partial/test-model");
    fs::create_dir_all(&partial_dir).unwrap();
    fs::write(partial_dir.join("part.tmp"), vec![1u8; 100_000]).unwrap();

    db.upsert_audio_model(&AudioModelRecord {
        id: "test-model".into(),
        engine_id: "zerotts".into(),
        name: "Test Model".into(),
        version: "1.0".into(),
        revision: "rev1".into(),
        model_type: "tts".into(),
        source_kind: "managed".into(),
        install_path: rev_dir.to_string_lossy().into_owned(),
        canonical_path: fs::canonicalize(&rev_dir).unwrap().to_string_lossy().into_owned(),
        size_bytes: dir_size_bytes(&rev_dir),
        sha256_manifest_json: json!({ "model.bin": weight_sha }).to_string(),
        license: "MIT".into(),
        commercial_ok: Some(true),
        source_repo: None,
        status: "ready".into(),
        metadata_json: "{}".into(),
        installed_at: chrono::Utc::now().to_rfc3339(),
        last_used_at: None,
    })
    .unwrap();
    db.add_audio_model_ref("test-model", "audio-studio").unwrap();
    db.add_audio_model_ref("test-model", "video-studio").unwrap();

    // Verify clean checksum
    let v_ok = verify_installed_model(&db, "test-model").unwrap();
    assert_eq!(v_ok["ok"], true);

    // Unregister first workspace -> MUST keep weights and reclaim 0 bytes
    let prev_shared = preview_delete_model(&paths, &db, "test-model", Some("audio-studio"), false, 0).unwrap();
    assert!(prev_shared.shared_with_other_workspaces);
    assert_eq!(prev_shared.reclaimable_bytes, 0);
    let r1 = delete_model_from_disk(&paths, &db, "test-model", Some("audio-studio"), false).unwrap();
    assert!(!r1.deleted_files);
    assert_eq!(r1.reclaimed_bytes, 0);
    assert!(weight_file.is_file());

    // Delete last workspace ref -> MUST really delete weights + partial cache and reclaim ~2.1 MB
    let r2 = delete_model_from_disk(&paths, &db, "test-model", Some("video-studio"), false).unwrap();
    assert!(r2.deleted_files);
    assert!(r2.reclaimed_bytes >= 2_100_000, "reclaimed={}", r2.reclaimed_bytes);
    assert!(!weight_file.exists());
    assert!(!partial_dir.exists());
    assert!(db.get_audio_model("test-model").unwrap().is_none());
    // User generated audio MUST still exist!
    assert!(user_wav.is_file());

    // MODEL TEST 07: Local model import (link mode) preserves external file on unlink
    let ext_dir = base.join("external_user_model");
    fs::create_dir_all(&ext_dir).unwrap();
    let ext_bin = ext_dir.join("voice.onnx");
    fs::write(&ext_bin, vec![9u8; 65536]).unwrap();
    import_local_model(
        &paths,
        &db,
        &ext_dir,
        "ext-linked",
        "External Linked",
        "kokoro",
        "tts",
        false,
        "audio-studio",
    )
    .unwrap();
    let prev_ext = preview_delete_model(&paths, &db, "ext-linked", None, false, 0).unwrap();
    assert!(prev_ext.is_external_link);
    assert_eq!(prev_ext.reclaimable_bytes, 0);
    let unlink_res = delete_model_from_disk(&paths, &db, "ext-linked", None, false).unwrap();
    assert!(unlink_res.unlinked_only);
    assert!(ext_bin.is_file(), "external file must survive unlink!");

    // MODEL TEST 11: Corrupted model detection
    let corrupt_dir = paths.audio_data_dir.join("models/corrupt-m/r1");
    fs::create_dir_all(&corrupt_dir).unwrap();
    fs::write(corrupt_dir.join("model.bin"), b"tampered").unwrap();
    db.upsert_audio_model(&AudioModelRecord {
        id: "corrupt-m".into(),
        engine_id: "zerotts".into(),
        name: "Corrupt".into(),
        version: "1".into(),
        revision: "r1".into(),
        model_type: "tts".into(),
        source_kind: "managed".into(),
        install_path: corrupt_dir.to_string_lossy().into_owned(),
        canonical_path: fs::canonicalize(&corrupt_dir).unwrap().to_string_lossy().into_owned(),
        size_bytes: 8,
        sha256_manifest_json: json!({ "model.bin": "0000000000000000" }).to_string(),
        license: "MIT".into(),
        commercial_ok: Some(true),
        source_repo: None,
        status: "ready".into(),
        metadata_json: "{}".into(),
        installed_at: chrono::Utc::now().to_rfc3339(),
        last_used_at: None,
    })
    .unwrap();
    let v_bad = verify_installed_model(&db, "corrupt-m").unwrap();
    assert_eq!(v_bad["ok"], false);
    assert_eq!(v_bad["status"], "corrupted");

    // MODEL TEST 10: Low disk quota blocks preflight cleanly
    std::env::set_var("FRAMEBRIDGE_AUDIO_DISK_QUOTA_BYTES", "1024");
    let pf = build_preflight(&paths, &db, "zerotts-vi-onnx", true).unwrap();
    std::env::remove_var("FRAMEBRIDGE_AUDIO_DISK_QUOTA_BYTES");
    assert!(!pf.disk_ok);
    assert!(!pf.can_proceed);

    // MODEL TEST 14: Cleanup dry-run vs real apply preserves user generated audio
    let tmp_cache = paths.audio_cache_dir.join("temporary");
    fs::create_dir_all(&tmp_cache).unwrap();
    fs::write(tmp_cache.join("junk.wav"), vec![0u8; 50_000]).unwrap();
    let dry = cleanup_audio_storage(&paths, &db, &["temporary_audio".into()], true).unwrap();
    assert_eq!(dry.reclaimable_bytes, 50_000);
    assert!(tmp_cache.join("junk.wav").is_file());
    let applied = cleanup_audio_storage(&paths, &db, &["temporary_audio".into()], false).unwrap();
    assert_eq!(applied.reclaimed_bytes, 50_000);
    assert!(!tmp_cache.join("junk.wav").exists());
    assert!(user_wav.is_file());

    // MODEL TEST 12: Storage location migration
    let new_root = base.join("migrated_storage");
    let mig = migrate_storage_location(&paths, &db, &new_root).unwrap();
    assert_eq!(mig["migrated"], true);
    assert!(new_root.join("generated/user_narration.wav").is_file());

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn real_ffmpeg_audio_editor_ducking_and_custom_engines_and_bridge() {
    let (base, paths, db, audio) = make_sandbox("ffmpeg");
    let tone = base.join("tone.wav");
    let music = base.join("music.wav");
    let status = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "lavfi", "-i", "sine=frequency=440:duration=2.5", "-ar", "48000"])
        .arg(&tone)
        .status()
        .unwrap();
    assert!(status.success());
    let status2 = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "lavfi", "-i", "sine=frequency=220:duration=3.0", "-ar", "48000"])
        .arg(&music)
        .status()
        .unwrap();
    assert!(status2.success());

    let edited = base.join("edited.wav");
    let edit_res = process_audio_edit(&AudioEditRequest {
        source_path: tone.to_string_lossy().into_owned(),
        output_path: edited.to_string_lossy().into_owned(),
        trim_start_secs: Some(0.2),
        trim_end_secs: Some(1.7),
        fade_in_secs: Some(0.1),
        fade_out_secs: Some(0.1),
        gain_db: Some(-3.0),
        speed: Some(1.0),
        pan: None,
        normalize_lufs: Some(-16.0),
        trim_silence: None,
        noise_reduction: None,
        compressor: Some(true),
        limiter: Some(true),
        eq_low_db: None,
        eq_mid_db: None,
        eq_high_db: None,
        format: Some("wav".into()),
    })
    .unwrap();
    assert!((edit_res.duration_secs - 1.5).abs() < 0.25);

    // Non-destructive guard: refusing same input/output path
    assert!(process_audio_edit(&AudioEditRequest {
        source_path: tone.to_string_lossy().into_owned(),
        output_path: tone.to_string_lossy().into_owned(),
        trim_start_secs: None, trim_end_secs: None, fade_in_secs: None, fade_out_secs: None,
        gain_db: None, speed: None, pan: None, normalize_lufs: None, trim_silence: None,
        noise_reduction: None, compressor: None, limiter: None, eq_low_db: None, eq_mid_db: None,
        eq_high_db: None, format: None,
    }).is_err());

    let analysis = analyze_audio_file(&edited, 64).unwrap();
    assert!(!analysis.is_silent);
    assert_eq!(analysis.waveform_peaks.len(), 64);

    // Real sidechain ducking mix
    let mixed = base.join("mixed.wav");
    let mix_res = mix_audio_tracks(
        &[
            AudioMixTrack { path: tone.to_string_lossy().into_owned(), start_secs: 0.0, volume: 1.0, muted: false, is_narration: true },
            AudioMixTrack { path: music.to_string_lossy().into_owned(), start_secs: 0.0, volume: 0.6, muted: false, is_narration: false },
        ],
        &mixed,
        true,
        8.0,
    )
    .unwrap();
    assert!(mix_res.applied_filters.contains(&"sidechaincompress".to_string()));
    assert!(mix_res.size_bytes > 10_000);

    // Custom audio engine manifest import & rejection of bad manifests
    let ok_manifest = json!({
        "schemaVersion": "1.0",
        "id": "demo-custom",
        "name": "Demo Custom CLI",
        "version": "1.0",
        "engineKind": "tts",
        "transport": "cli",
        "executablePath": "/usr/bin/echo",
        "argsTemplate": ["{text}"]
    });
    import_custom_engine(&paths.config_dir, &ok_manifest.to_string()).unwrap();
    assert_eq!(list_custom_engines(&paths.config_dir).len(), 1);
    assert!(delete_custom_engine(&paths.config_dir, "demo-custom").unwrap());

    let bad_manifest = json!({
        "schemaVersion": "1.0",
        "id": "evil",
        "name": "Evil",
        "version": "1.0",
        "engineKind": "tts",
        "transport": "cli",
        "executablePath": "/bin/sh; rm -rf /"
    });
    assert!(import_custom_engine(&paths.config_dir, &bad_manifest.to_string()).is_err());

    // Agent bridge test
    let secrets = Arc::new(SecretStore::new(paths.secrets_path.clone()));
    let tts = Arc::new(TtsManager::new(&paths.data_dir));
    let ctx = AudioToolContext { db, paths, secrets, tts, audio };
    assert!(audio_tool_definitions().len() >= 29);
    let wf = invoke_audio_tool(&ctx, "audio.inspect_waveform", &json!({ "path": edited.to_string_lossy(), "peaks": 32 })).unwrap();
    assert_eq!(wf["peaks"].as_array().unwrap().len(), 32);

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn zero_config_audio_defaults_and_deleted_model_guard() {
    let (base, paths, db, audio) = make_sandbox("zeroconfig");
    let secrets = Arc::new(SecretStore::new(paths.secrets_path.clone()));
    let tts = Arc::new(TtsManager::new(&paths.data_dir));

    // Configure user defaults once
    db.set_audio_setting("default_tts_model", &json!("zerotts-vi-onnx")).unwrap();
    db.set_audio_setting("default_voice_id", &json!("maichi")).unwrap();

    // Register managed model files, then delete them via real delete helper
    let mdir = paths.audio_data_dir.join("models/zerotts-vi-onnx/main");
    fs::create_dir_all(&mdir).unwrap();
    fs::write(mdir.join("model.bin"), vec![1u8; 4096]).unwrap();
    db.upsert_audio_model(&AudioModelRecord {
        id: "zerotts-vi-onnx".into(),
        engine_id: "zerotts".into(),
        name: "ZeroTTS".into(),
        version: "1.0".into(),
        revision: "main".into(),
        model_type: "tts".into(),
        source_kind: "managed".into(),
        install_path: mdir.to_string_lossy().into_owned(),
        canonical_path: fs::canonicalize(&mdir).unwrap().to_string_lossy().into_owned(),
        size_bytes: 4096,
        sha256_manifest_json: "{}".into(),
        license: "MIT".into(),
        commercial_ok: Some(true),
        source_repo: None,
        status: "ready".into(),
        metadata_json: "{}".into(),
        installed_at: chrono::Utc::now().to_rfc3339(),
        last_used_at: None,
    })
    .unwrap();
    delete_model_from_disk(&paths, &db, "zerotts-vi-onnx", None, false).unwrap();
    assert!(!mdir.exists());

    // Zero-config call omitting model_id & voice_id must report missing model honestly and never re-download
    let ctx = AudioToolContext {
        db: Arc::clone(&db),
        paths: Arc::clone(&paths),
        secrets: Arc::clone(&secrets),
        tts: Arc::clone(&tts),
        audio,
    };
    let engines = invoke_audio_tool(&ctx, "audio.list_engines", &json!({})).unwrap();
    assert_eq!(engines["defaults"]["defaultTtsModel"], "zerotts-vi-onnx");
    assert_eq!(engines["defaults"]["defaultVoiceId"], "maichi");

    let err = invoke_audio_tool(&ctx, "audio.generate_speech", &json!({ "text": "Xin chào" })).unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("zerotts-vi-onnx"), "unexpected err: {msg}");
    assert!(msg.contains("deleted") || msg.contains("not installed"), "unexpected err: {msg}");
    assert!(!mdir.exists(), "must never auto-redownload deleted model");

    // Selective prompt hint stays None on unrelated chat, surfaces defaults on audio/narration prompt
    let unrelated = framebridge_rust_studio_lib::tts::tools::build_selective_tts_prompt_hint(
        &db, &paths, &secrets, "proj-1", "Make the title color blue", &[],
    );
    assert!(unrelated.is_none());
    let narration = framebridge_rust_studio_lib::tts::tools::build_selective_tts_prompt_hint(
        &db, &paths, &secrets, "proj-1", "Tạo video có giọng đọc tiếng Việt mặc định", &[],
    )
    .expect("audio hint expected");
    assert!(narration.contains("zerotts-vi-onnx"));
    assert!(narration.contains("maichi"));

    let _ = fs::remove_dir_all(&base);
}
