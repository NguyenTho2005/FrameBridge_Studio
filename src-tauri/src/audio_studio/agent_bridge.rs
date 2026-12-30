//! Universal AI Agent Audio Bridge (`audio.*` schema 1.0).
//! Enforces approval policy for destructive/costly/network actions.
//! Zero tokens added to non-audio chat sessions.
use super::editor::{analyze_audio_file, mix_audio_tracks, process_audio_edit, AudioEditRequest, AudioMixTrack};
use super::stt::export_stt_subtitles;
use super::AudioStudioManager;
use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::paths::{AppPaths, SecretStore};
use crate::tts::TtsManager;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const AUDIO_TOOL_API_VERSION: &str = "1.0";

#[derive(Clone)]
pub struct AudioToolContext {
    pub db: Arc<Database>,
    pub paths: Arc<AppPaths>,
    pub secrets: Arc<SecretStore>,
    pub tts: Arc<TtsManager>,
    pub audio: Arc<AudioStudioManager>,
}

pub fn audio_tool_definitions() -> Vec<Value> {
    let tool = |name: &str, perm: &str, approval: bool, desc: &str, required: Vec<&str>, props: Value| {
        json!({
            "name": name,
            "version": AUDIO_TOOL_API_VERSION,
            "category": "audio",
            "permission": perm,
            "requiresUserApproval": approval,
            "description": desc,
            "inputSchema": { "type": "object", "required": required, "properties": props }
        })
    };
    vec![
        tool("audio.list_engines", "read", false, "List built-in and custom audio engines with verified capabilities", vec![], json!({})),
        tool("audio.list_models", "read", false, "List AI audio models with install status, license, hardware compatibility, and disk sizes", vec![], json!({})),
        tool("audio.get_model_status", "read", false, "Get detailed lifecycle, RAM/VRAM, and disk status of a model", vec!["model_id"], json!({ "model_id": { "type": "string" } })),
        tool("audio.list_voices", "read", false, "List Voice Library profiles", vec![], json!({ "engine_id": { "type": "string" } })),
        tool("audio.get_voice", "read", false, "Get metadata for a single Voice Library profile", vec!["voice_id"], json!({ "voice_id": { "type": "string" } })),
        tool("audio.generate_speech", "write", false, "Generate speech audio from text using an installed local/configured engine", vec!["text"], json!({ "text": { "type": "string" }, "model_id": { "type": "string" }, "provider_id": { "type": "string" }, "voice_id": { "type": "string" }, "language": { "type": "string" }, "speed": { "type": "number" }, "output_path": { "type": "string" }, "format": { "type": "string" } })),
        tool("audio.generate_batch", "write", false, "Batch generate speech segments into individual verified audio files", vec!["segments"], json!({ "segments": { "type": "array" }, "model_id": { "type": "string" }, "voice_id": { "type": "string" }, "output_dir": { "type": "string" } })),
        tool("audio.clone_voice", "write", true, "Zero-shot voice clone synthesis using a user-consented reference clip", vec!["text", "reference_audio"], json!({ "text": { "type": "string" }, "reference_audio": { "type": "string" }, "model_id": { "type": "string" }, "consent_confirmed": { "type": "boolean" }, "output_path": { "type": "string" } })),
        tool("audio.design_voice", "write", true, "Voice design from natural language description (reports UNSUPPORTED if no local engine supports it)", vec!["description"], json!({ "description": { "type": "string" }, "language": { "type": "string" } })),
        tool("audio.transcribe", "write", false, "Transcribe audio/video with an installed Whisper model (returns real word/segment timestamps)", vec!["path"], json!({ "path": { "type": "string" }, "model_id": { "type": "string" }, "language": { "type": "string" }, "word_timestamps": { "type": "boolean" } })),
        tool("audio.generate_subtitles", "write", false, "Export SRT/ASS/VTT/TXT subtitles from transcription segments", vec!["transcription", "format"], json!({ "transcription": { "type": "object" }, "format": { "type": "string" }, "dest_path": { "type": "string" }, "width": { "type": "integer" }, "height": { "type": "integer" } })),
        tool("audio.subtitle_to_voice", "write", false, "Generate synchronized voiceover from parsed subtitle cues", vec!["provider_id", "output_dir", "cues"], json!({ "provider_id": { "type": "string" }, "voice_id": { "type": "string" }, "output_dir": { "type": "string" }, "cues": { "type": "array" }, "timing_mode": { "type": "string" } })),
        tool("audio.align_subtitles", "read", false, "Report real forced-alignment availability (never fabricates fake word timings)", vec!["audio_path", "transcript"], json!({ "audio_path": { "type": "string" }, "transcript": { "type": "string" } })),
        tool("audio.inspect_waveform", "read", false, "Return downsampled waveform peaks for an audio file", vec!["path"], json!({ "path": { "type": "string" }, "peaks": { "type": "integer" } })),
        tool("audio.analyze_audio", "read", false, "Measure duration, codec, sample rate, LUFS, true peak, silence spans, clipping, and issues", vec!["path"], json!({ "path": { "type": "string" } })),
        tool("audio.trim", "write", false, "Non-destructively trim an audio file", vec!["source_path", "output_path"], json!({ "source_path": { "type": "string" }, "output_path": { "type": "string" }, "start_secs": { "type": "number" }, "end_secs": { "type": "number" } })),
        tool("audio.split", "write", false, "Non-destructively split an audio file at a timestamp into two output files", vec!["source_path", "split_secs", "output_dir"], json!({ "source_path": { "type": "string" }, "split_secs": { "type": "number" }, "output_dir": { "type": "string" } })),
        tool("audio.normalize", "write", false, "Loudness normalize audio using FFmpeg EBU R128 loudnorm", vec!["source_path", "output_path"], json!({ "source_path": { "type": "string" }, "output_path": { "type": "string" }, "target_lufs": { "type": "number" } })),
        tool("audio.mix", "write", false, "Mix multiple audio tracks non-destructively", vec!["tracks", "output_path"], json!({ "tracks": { "type": "array" }, "output_path": { "type": "string" } })),
        tool("audio.duck_music", "write", false, "Mix narration + background music with real FFmpeg sidechain compression ducking", vec!["narration_path", "music_path", "output_path"], json!({ "narration_path": { "type": "string" }, "music_path": { "type": "string" }, "output_path": { "type": "string" }, "ratio": { "type": "number" } })),
        tool("audio.regenerate_segment", "write", false, "Regenerate a single speech segment bypassing cache", vec!["text"], json!({ "text": { "type": "string" }, "provider_id": { "type": "string" }, "voice_id": { "type": "string" }, "output_path": { "type": "string" } })),
        tool("audio.insert_into_timeline", "write", false, "Copy/register audio asset into a Studio project assets/audio/ folder", vec!["project_id", "source_path"], json!({ "project_id": { "type": "string" }, "source_path": { "type": "string" } })),
        tool("audio.export", "write", false, "Export audio to WAV/MP3/FLAC/AAC", vec!["source_path", "output_path", "format"], json!({ "source_path": { "type": "string" }, "output_path": { "type": "string" }, "format": { "type": "string" } })),
        tool("audio.get_job_status", "read", false, "Check status of an audio/TTS job", vec!["job_id"], json!({ "job_id": { "type": "string" } })),
        tool("audio.cancel_job", "write", false, "Cancel a running audio/TTS job", vec!["job_id"], json!({ "job_id": { "type": "string" } })),
        // Approval-gated destructive / network actions (explicitly refused without UI user approval)
        tool("audio.download_model", "admin", true, "Request model download (requires explicit user confirmation in FrameBridge UI)", vec!["model_id"], json!({ "model_id": { "type": "string" } })),
        tool("audio.delete_model", "admin", true, "Request model deletion from disk (requires explicit user confirmation in FrameBridge UI)", vec!["model_id"], json!({ "model_id": { "type": "string" } })),
        tool("audio.delete_voice", "admin", true, "Request voice profile deletion (requires explicit user confirmation in FrameBridge UI)", vec!["voice_id"], json!({ "voice_id": { "type": "string" } })),
        tool("audio.migrate_storage", "admin", true, "Request storage migration (requires explicit user confirmation in FrameBridge UI)", vec!["target_dir"], json!({ "target_dir": { "type": "string" } })),
    ]
}

fn block_on<F: std::future::Future>(fut: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("audio tool runtime")
        .block_on(fut)
}

fn approval_required(action: &str, reason: &str) -> Value {
    json!({
        "status": "approval_required",
        "action": action,
        "requiresUserApproval": true,
        "reason": reason,
    })
}

pub fn invoke_audio_tool(ctx: &AudioToolContext, name: &str, args: &Value) -> AppResult<Value> {
    // Enforce Agent Approval Policy unconditionally
    match name {
        "audio.download_model" => {
            return Ok(approval_required(
                name,
                "AI Agents cannot automatically download GB-scale models or install dependencies. Confirm in Audio Studio → Model Manager.",
            ));
        }
        "audio.delete_model" => {
            return Ok(approval_required(
                name,
                "AI Agents cannot delete model weights from disk without explicit user confirmation in Audio Studio → Model Manager.",
            ));
        }
        "audio.delete_voice" => {
            return Ok(approval_required(
                name,
                "AI Agents cannot delete Voice Library profiles without explicit user confirmation.",
            ));
        }
        "audio.migrate_storage" => {
            return Ok(approval_required(
                name,
                "AI Agents cannot relocate managed audio storage without explicit user confirmation.",
            ));
        }
        _ => {}
    }

    match name {
        "audio.list_engines" => {
            let custom = super::custom_engines::list_custom_engines(&ctx.paths.config_dir);
            let tts_disc = ctx.tts.discover(&ctx.paths.config_dir);
            let settings = ctx.db.list_audio_settings().unwrap_or_default();
            Ok(json!({
                "version": AUDIO_TOOL_API_VERSION,
                "builtin": tts_disc,
                "customAudioEngines": custom,
                "defaults": {
                    "defaultTtsModel": settings.get("default_tts_model"),
                    "defaultSttModel": settings.get("default_stt_model"),
                    "defaultVoiceId": settings.get("default_voice_id"),
                    "defaultDevice": settings.get("default_device"),
                    "memoryPolicy": settings.get("memory_policy"),
                },
            }))
        }
        "audio.list_models" => {
            let models = block_on(ctx.audio.list_catalog(&ctx.paths, &ctx.db));
            Ok(serde_json::to_value(models)?)
        }
        "audio.get_model_status" => {
            let mid = args.get("model_id").and_then(|v| v.as_str()).unwrap_or("");
            let models = block_on(ctx.audio.list_catalog(&ctx.paths, &ctx.db));
            let found = models
                .into_iter()
                .find(|m| m.id == mid)
                .ok_or_else(|| AppError::NotFound(format!("Model '{mid}' not found")))?;
            Ok(serde_json::to_value(found)?)
        }
        "audio.list_voices" => {
            let eng = args.get("engine_id").and_then(|v| v.as_str());
            let mut voices = super::storage::list_merged_audio_voices(&ctx.db)?;
            if let Some(e) = eng.filter(|s| !s.is_empty()) {
                voices.retain(|v| v.engine_id == e);
            }
            Ok(serde_json::to_value(voices)?)
        }
        "audio.get_voice" => {
            let vid = args.get("voice_id").and_then(|v| v.as_str()).unwrap_or("");
            let v = ctx
                .db
                .get_audio_voice(vid)?
                .ok_or_else(|| AppError::NotFound(format!("Voice '{vid}' not found")))?;
            Ok(serde_json::to_value(v)?)
        }
        "audio.generate_speech" | "audio.regenerate_segment" => {
            let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("").trim();
            if text.is_empty() {
                return Err(AppError::Validation("text cannot be empty".into()));
            }
            let settings = ctx.db.list_audio_settings().unwrap_or_default();
            let default_model = settings.get("default_tts_model").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
            let default_voice = settings.get("default_voice_id").and_then(|v| v.as_str()).filter(|s| !s.is_empty());

            let requested_model = args.get("model_id").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
            let requested_provider = args.get("provider_id").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
            let model_id = requested_model.or_else(|| if requested_provider.is_none() { default_model } else { None });
            let raw_voice = args.get("voice_id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).or(default_voice);
            // Resolve saved Voice Library profile ID to its voice name if applicable
            let resolved_voice = raw_voice.map(|vid| {
                if let Ok(Some(v)) = ctx.db.get_audio_voice(vid) {
                    v.name
                } else {
                    vid.to_string()
                }
            });

            // Zero-config managed local TTS model routing (never auto-downloads or silently falls back to cloud)
            if let Some(mid) = model_id.filter(|s| s != &"edge-tts-online" && !s.starts_with("builtin-")) {
                let rec = ctx.db.get_audio_model(mid)?;
                let installed_ok = rec.as_ref().is_some_and(|r| {
                    let p = Path::new(&r.install_path);
                    p.exists() && r.status != "corrupted" && r.status != "missing_files"
                });
                if !installed_ok {
                    return Err(AppError::Unavailable(format!(
                        "Default/requested TTS model '{mid}' is not installed or was deleted from disk. Download it in Audio Studio -> Model Manager. Automatic download and silent cloud fallback are disabled."
                    )));
                }
                if mid.starts_with("zerotts") {
                    let out_path = args
                        .get("output_path")
                        .and_then(|v| v.as_str())
                        .map(PathBuf::from)
                        .unwrap_or_else(|| {
                            let dir = super::storage::resolve_audio_storage_root(&ctx.paths, &ctx.db).join("generated");
                            let _ = std::fs::create_dir_all(&dir);
                            dir.join(format!("zerotts_{}.wav", uuid::Uuid::new_v4()))
                        });
                    let voice = resolved_voice.as_deref().unwrap_or("maichi");
                    let speed = args.get("speed").and_then(|v| v.as_f64()).unwrap_or(1.0);
                    let res = block_on(async {
                        ctx.audio.load_model(&ctx.paths, &ctx.db, mid, None).await?;
                        ctx.audio
                            .workers
                            .call_model(
                                mid,
                                json!({
                                    "cmd": "synthesize",
                                    "text": text,
                                    "voice": voice,
                                    "speed": speed,
                                    "output_path": out_path.to_string_lossy(),
                                }),
                            )
                            .await
                    })?;
                    let analysis = analyze_audio_file(&out_path, 96)?;
                    return Ok(json!({
                        "modelId": mid,
                        "voiceId": voice,
                        "audioPath": out_path.to_string_lossy(),
                        "durationSecs": analysis.duration_secs,
                        "isSilent": analysis.is_silent,
                        "worker": res,
                    }));
                }
            }

            // Delegate to Universal TTS Manager (Edge TTS / Piper / custom HTTP/CLI)
            let pid = requested_provider.unwrap_or("builtin-edge-tts");
            let tctx = crate::tts::tools::TtsToolContext {
                db: Arc::clone(&ctx.db),
                paths: Arc::clone(&ctx.paths),
                secrets: Arc::clone(&ctx.secrets),
                tts: Arc::clone(&ctx.tts),
            };
            let tool_name = if name == "audio.regenerate_segment" {
                "tts.regenerate_segment"
            } else {
                "tts.generate_audio"
            };
            crate::tts::tools::invoke_tts_or_subtitle_tool(
                &tctx,
                tool_name,
                &json!({
                    "provider_id": pid,
                    "text": text,
                    "voice_id": resolved_voice.as_deref(),
                    "language": args.get("language"),
                    "speed": args.get("speed"),
                    "output_format": args.get("format"),
                    "output_path": args.get("output_path"),
                }),
            )
        }
        "audio.generate_batch" => {
            let tctx = crate::tts::tools::TtsToolContext {
                db: Arc::clone(&ctx.db),
                paths: Arc::clone(&ctx.paths),
                secrets: Arc::clone(&ctx.secrets),
                tts: Arc::clone(&ctx.tts),
            };
            let mut forwarded = args.clone();
            if forwarded.get("provider_id").is_none() {
                forwarded["provider_id"] = json!("builtin-edge-tts");
            }
            crate::tts::tools::invoke_tts_or_subtitle_tool(&tctx, "tts.generate_segments", &forwarded)
        }
        "audio.clone_voice" => {
            if args.get("consent_confirmed").and_then(|v| v.as_bool()) != Some(true) {
                return Ok(approval_required(
                    name,
                    "Voice cloning requires explicit user consent confirming rights to use the reference voice.",
                ));
            }
            let mid = args.get("model_id").and_then(|v| v.as_str()).unwrap_or("zerotts-vi-onnx");
            let ref_audio = args.get("reference_audio").and_then(|v| v.as_str()).unwrap_or("");
            let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("");
            let out_path = args
                .get("output_path")
                .and_then(|v| v.as_str())
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    let dir = super::storage::resolve_audio_storage_root(&ctx.paths, &ctx.db).join("generated");
                    let _ = std::fs::create_dir_all(&dir);
                    dir.join(format!("clone_{}.wav", uuid::Uuid::new_v4()))
                });
            let res = block_on(async {
                ctx.audio.load_model(&ctx.paths, &ctx.db, mid, None).await?;
                ctx.audio
                    .workers
                    .call_model(
                        mid,
                        json!({
                            "cmd": "clone_synthesize",
                            "text": text,
                            "reference_audio": ref_audio,
                            "output_path": out_path.to_string_lossy(),
                        }),
                    )
                    .await
            })?;
            Ok(json!({ "audioPath": out_path.to_string_lossy(), "worker": res }))
        }
        "audio.design_voice" => Err(AppError::Unavailable(
            "Voice Design requires an installed compatible local model (e.g. Qwen3-TTS VoiceDesign with PyTorch & >=6 GB VRAM). Cloud fallback is never performed silently.".into(),
        )),
        "audio.transcribe" => {
            let src = Path::new(args.get("path").and_then(|v| v.as_str()).unwrap_or(""));
            let mid = args.get("model_id").and_then(|v| v.as_str()).unwrap_or("whisper-tiny-ct2");
            let lang = args.get("language").and_then(|v| v.as_str());
            let word_ts = args.get("word_timestamps").and_then(|v| v.as_bool()).unwrap_or(true);
            let tmp_wav = ctx
                .paths
                .audio_cache_dir
                .join("temporary")
                .join(format!("stt_{}.wav", uuid::Uuid::new_v4()));
            super::editor::extract_audio_from_media(src, &tmp_wav, 16000, 1)?;
            let resp = block_on(async {
                ctx.audio.load_model(&ctx.paths, &ctx.db, mid, None).await?;
                ctx.audio
                    .workers
                    .call_model(
                        mid,
                        json!({
                            "cmd": "transcribe",
                            "audio_path": tmp_wav.to_string_lossy(),
                            "language": lang,
                            "word_timestamps": word_ts,
                        }),
                    )
                    .await
            });
            let _ = std::fs::remove_file(&tmp_wav);
            let parsed = super::stt::parse_whisper_json(&src.to_string_lossy(), mid, &resp?);
            Ok(serde_json::to_value(parsed)?)
        }
        "audio.generate_subtitles" => {
            let tr: super::types::SttTranscriptionResult =
                serde_json::from_value(args.get("transcription").cloned().unwrap_or(json!({})))
                    .map_err(|e| AppError::Validation(format!("Invalid transcription object: {e}")))?;
            let fmt = args.get("format").and_then(|v| v.as_str()).unwrap_or("srt");
            let dest = args.get("dest_path").and_then(|v| v.as_str()).map(Path::new);
            let w = args.get("width").and_then(|v| v.as_u64()).unwrap_or(1920) as u32;
            let h = args.get("height").and_then(|v| v.as_u64()).unwrap_or(1080) as u32;
            let text = export_stt_subtitles(&tr, fmt, dest, w, h)?;
            Ok(json!({ "format": fmt, "content": text }))
        }
        "audio.subtitle_to_voice" => {
            let tctx = crate::tts::tools::TtsToolContext {
                db: Arc::clone(&ctx.db),
                paths: Arc::clone(&ctx.paths),
                secrets: Arc::clone(&ctx.secrets),
                tts: Arc::clone(&ctx.tts),
            };
            crate::tts::tools::invoke_tts_or_subtitle_tool(&tctx, "tts.generate_from_subtitles", args)
        }
        "audio.align_subtitles" => {
            let tctx = crate::tts::tools::TtsToolContext {
                db: Arc::clone(&ctx.db),
                paths: Arc::clone(&ctx.paths),
                secrets: Arc::clone(&ctx.secrets),
                tts: Arc::clone(&ctx.tts),
            };
            crate::tts::tools::invoke_tts_or_subtitle_tool(&tctx, "tts.align_transcript", args)
        }
        "audio.inspect_waveform" => {
            let p = Path::new(args.get("path").and_then(|v| v.as_str()).unwrap_or(""));
            let peaks = args.get("peaks").and_then(|v| v.as_u64()).unwrap_or(160) as usize;
            let wf = crate::engines::media_probe::extract_waveform_peaks(p, peaks.clamp(16, 1024))?;
            Ok(serde_json::to_value(wf)?)
        }
        "audio.analyze_audio" => {
            let p = Path::new(args.get("path").and_then(|v| v.as_str()).unwrap_or(""));
            Ok(serde_json::to_value(analyze_audio_file(p, 160)?)?)
        }
        "audio.trim" => {
            let res = process_audio_edit(&AudioEditRequest {
                source_path: args.get("source_path").and_then(|v| v.as_str()).unwrap_or("").into(),
                output_path: args.get("output_path").and_then(|v| v.as_str()).unwrap_or("").into(),
                trim_start_secs: args.get("start_secs").and_then(|v| v.as_f64()),
                trim_end_secs: args.get("end_secs").and_then(|v| v.as_f64()),
                fade_in_secs: None,
                fade_out_secs: None,
                gain_db: None,
                speed: None,
                pan: None,
                normalize_lufs: None,
                trim_silence: None,
                noise_reduction: None,
                compressor: None,
                limiter: None,
                eq_low_db: None,
                eq_mid_db: None,
                eq_high_db: None,
                format: None,
            })?;
            Ok(serde_json::to_value(res)?)
        }
        "audio.split" => {
            let src = args.get("source_path").and_then(|v| v.as_str()).unwrap_or("");
            let split = args.get("split_secs").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let out_dir = PathBuf::from(args.get("output_dir").and_then(|v| v.as_str()).unwrap_or(""));
            let p1 = out_dir.join("part_1.wav");
            let p2 = out_dir.join("part_2.wav");
            let r1 = process_audio_edit(&AudioEditRequest {
                source_path: src.into(),
                output_path: p1.to_string_lossy().into_owned(),
                trim_start_secs: Some(0.0),
                trim_end_secs: Some(split),
                fade_in_secs: None, fade_out_secs: None, gain_db: None, speed: None, pan: None,
                normalize_lufs: None, trim_silence: None, noise_reduction: None, compressor: None,
                limiter: None, eq_low_db: None, eq_mid_db: None, eq_high_db: None, format: Some("wav".into()),
            })?;
            let r2 = process_audio_edit(&AudioEditRequest {
                source_path: src.into(),
                output_path: p2.to_string_lossy().into_owned(),
                trim_start_secs: Some(split),
                trim_end_secs: None,
                fade_in_secs: None, fade_out_secs: None, gain_db: None, speed: None, pan: None,
                normalize_lufs: None, trim_silence: None, noise_reduction: None, compressor: None,
                limiter: None, eq_low_db: None, eq_mid_db: None, eq_high_db: None, format: Some("wav".into()),
            })?;
            Ok(json!({ "part1": r1, "part2": r2 }))
        }
        "audio.normalize" => {
            let lufs = args.get("target_lufs").and_then(|v| v.as_f64()).unwrap_or(-16.0);
            let res = process_audio_edit(&AudioEditRequest {
                source_path: args.get("source_path").and_then(|v| v.as_str()).unwrap_or("").into(),
                output_path: args.get("output_path").and_then(|v| v.as_str()).unwrap_or("").into(),
                trim_start_secs: None, trim_end_secs: None, fade_in_secs: None, fade_out_secs: None,
                gain_db: None, speed: None, pan: None, normalize_lufs: Some(lufs),
                trim_silence: None, noise_reduction: None, compressor: None, limiter: Some(true),
                eq_low_db: None, eq_mid_db: None, eq_high_db: None, format: None,
            })?;
            Ok(serde_json::to_value(res)?)
        }
        "audio.mix" => {
            let tracks: Vec<AudioMixTrack> =
                serde_json::from_value(args.get("tracks").cloned().unwrap_or(json!([])))?;
            let out = Path::new(args.get("output_path").and_then(|v| v.as_str()).unwrap_or(""));
            Ok(serde_json::to_value(mix_audio_tracks(&tracks, out, false, 6.0)?)?)
        }
        "audio.duck_music" => {
            let narr = args.get("narration_path").and_then(|v| v.as_str()).unwrap_or("");
            let music = args.get("music_path").and_then(|v| v.as_str()).unwrap_or("");
            let out = Path::new(args.get("output_path").and_then(|v| v.as_str()).unwrap_or(""));
            let ratio = args.get("ratio").and_then(|v| v.as_f64()).unwrap_or(8.0);
            let tracks = vec![
                AudioMixTrack { path: narr.into(), start_secs: 0.0, volume: 1.0, muted: false, is_narration: true },
                AudioMixTrack { path: music.into(), start_secs: 0.0, volume: 0.55, muted: false, is_narration: false },
            ];
            Ok(serde_json::to_value(mix_audio_tracks(&tracks, out, true, ratio)?)?)
        }
        "audio.insert_into_timeline" => {
            let project_id = args.get("project_id").and_then(|v| v.as_str()).unwrap_or("");
            let src = Path::new(args.get("source_path").and_then(|v| v.as_str()).unwrap_or(""));
            if !src.is_file() {
                return Err(AppError::NotFound(format!("Audio file not found: {}", src.display())));
            }
            let proj = ctx
                .db
                .get_project(project_id)?
                .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
            let dst_dir = Path::new(&proj.root_path).join("assets/audio");
            std::fs::create_dir_all(&dst_dir)?;
            let fname = src.file_name().and_then(|n| n.to_str()).unwrap_or("audio.wav");
            let dst = dst_dir.join(fname);
            if src != dst {
                std::fs::copy(src, &dst)?;
            }
            Ok(json!({
                "projectId": project_id,
                "assetPath": dst.to_string_lossy(),
                "relPath": format!("assets/audio/{fname}"),
            }))
        }
        "audio.export" => {
            let fmt = args.get("format").and_then(|v| v.as_str()).unwrap_or("wav");
            let res = process_audio_edit(&AudioEditRequest {
                source_path: args.get("source_path").and_then(|v| v.as_str()).unwrap_or("").into(),
                output_path: args.get("output_path").and_then(|v| v.as_str()).unwrap_or("").into(),
                trim_start_secs: None, trim_end_secs: None, fade_in_secs: None, fade_out_secs: None,
                gain_db: None, speed: None, pan: None, normalize_lufs: None,
                trim_silence: None, noise_reduction: None, compressor: None, limiter: None,
                eq_low_db: None, eq_mid_db: None, eq_high_db: None, format: Some(fmt.into()),
            })?;
            Ok(serde_json::to_value(res)?)
        }
        "audio.get_job_status" => {
            let jid = args.get("job_id").and_then(|v| v.as_str()).unwrap_or("");
            Ok(serde_json::to_value(block_on(ctx.tts.get_job_status(jid)))?)
        }
        "audio.cancel_job" => {
            let jid = args.get("job_id").and_then(|v| v.as_str()).unwrap_or("");
            Ok(json!({ "cancelled": block_on(ctx.tts.cancel_job(jid)) }))
        }
        _ => Err(AppError::NotFound(format!("Unknown audio tool: {name}"))),
    }
}

pub fn generate_audio_skill_markdown(ctx: &AudioToolContext) -> String {
    let models = block_on(ctx.audio.list_catalog(&ctx.paths, &ctx.db));
    let installed: Vec<String> = models
        .iter()
        .filter(|m| m.status == "ready" || m.status == "active" || m.status == "idle")
        .map(|m| format!("{} ({})", m.id, m.model_type))
        .collect();
    let mut md = format!("# FrameBridge Universal AI Audio Studio Skill (schema {AUDIO_TOOL_API_VERSION})\n\n");
    md.push_str(&format!(
        "Installed/ready models: {}\n\n",
        if installed.is_empty() { "none yet".into() } else { installed.join(", ") }
    ));
    md.push_str("Rules:\n");
    md.push_str("- Never auto-download models, install runtimes, delete model weights, delete voices, or relocate storage without explicit user approval in the UI.\n");
    md.push_str("- Always inspect generated audio with `audio.analyze_audio` before declaring success.\n");
    md.push_str("- Never claim you listened to audio if your model is text-only; rely on objective measurements & STT transcription.\n");
    md.push_str("- Use `framebridge-rust-studio --audio-exec <tool> '<json>'` (or MCP `tools/call`).\n\n## Tools\n");
    for t in audio_tool_definitions() {
        md.push_str(&format!(
            "- `{}` [{}{}]: {}\n",
            t["name"].as_str().unwrap_or(""),
            t["permission"].as_str().unwrap_or("read"),
            if t["requiresUserApproval"].as_bool() == Some(true) { " | approval required" } else { "" },
            t["description"].as_str().unwrap_or("")
        ));
    }
    md
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_tools_enforce_approval_policy() {
        let base = std::env::temp_dir().join(format!("fb_audio_bridge_{}", uuid::Uuid::new_v4()));
        let paths = Arc::new(AppPaths::from_roots(base.join("data"), base.join("config")).unwrap());
        let db = Arc::new(Database::open(&paths).unwrap());
        let secrets = Arc::new(SecretStore::new(paths.secrets_path.clone()));
        let tts = Arc::new(TtsManager::new(&paths.data_dir));
        let audio = Arc::new(AudioStudioManager::new());
        let ctx = AudioToolContext { db, paths, secrets, tts, audio };

        assert!(audio_tool_definitions().len() >= 25);
        for gated in [
            "audio.download_model",
            "audio.delete_model",
            "audio.delete_voice",
            "audio.migrate_storage",
        ] {
            let res = invoke_audio_tool(&ctx, gated, &json!({ "model_id": "zerotts-vi-onnx" })).unwrap();
            assert_eq!(res["status"], "approval_required");
            assert_eq!(res["requiresUserApproval"], true);
        }
        let clone_refused = invoke_audio_tool(
            &ctx,
            "audio.clone_voice",
            &json!({ "text": "hello", "reference_audio": "/tmp/a.wav", "consent_confirmed": false }),
        )
        .unwrap();
        assert_eq!(clone_refused["status"], "approval_required");

        let design = invoke_audio_tool(&ctx, "audio.design_voice", &json!({ "description": "young female" }));
        assert!(design.is_err());

        let _ = std::fs::remove_dir_all(&base);
    }
}
