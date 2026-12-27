//! Verified official AI Audio Model Catalog.
//! Never fabricates capabilities, licenses, or commercial permissions.
//! Zero models are auto-downloaded; catalog merges live DB installation status & hardware compatibility.
use super::types::{AudioCatalogModel, AudioEngineCapabilities, HardwareStatus};
use crate::db::Database;
use crate::paths::resolve_executable;
use std::collections::HashMap;
use std::path::Path;

pub struct CatalogTemplate {
    pub id: &'static str,
    pub engine_id: &'static str,
    pub engine_name: &'static str,
    pub name: &'static str,
    pub version: &'static str,
    pub model_type: &'static str,
    pub description: &'static str,
    pub supported_languages: &'static [&'static str],
    pub download_size_bytes: u64,
    pub temp_disk_required_bytes: u64,
    pub runtime_dep_size_bytes: u64,
    pub estimated_ram_mb: Option<u64>,
    pub estimated_vram_mb: Option<u64>,
    pub min_vram_mb: Option<u64>,
    pub cpu_compatible: bool,
    pub license: &'static str,
    pub commercial_ok: Option<bool>,
    pub source_repo: &'static str,
    pub model_source: &'static str,
    pub hf_repo_id: Option<&'static str>,
    pub hf_files: &'static [&'static str],
    pub direct_urls: &'static [&'static str],
    pub required_runtime: Option<&'static str>,
    pub caps: AudioEngineCapabilities,
}

fn base_caps() -> AudioEngineCapabilities {
    AudioEngineCapabilities {
        tts: false,
        stt: false,
        voice_cloning: false,
        voice_design: false,
        voice_conversion: false,
        forced_alignment: false,
        audio_enhancement: false,
        dubbing: false,
        music_generation: false,
        vietnamese_tts: false,
        english_tts: false,
        multi_speaker: false,
        timestamps: false,
        streaming: false,
        speed_control: false,
        pitch_control: false,
        emotion_control: false,
        offline: true,
        cpu: true,
        cuda: false,
        vulkan: false,
        rocm: false,
    }
}

pub fn catalog_templates() -> Vec<CatalogTemplate> {
    vec![
        CatalogTemplate {
            id: "zerotts-vi-onnx",
            engine_id: "zerotts",
            engine_name: "ZeroTTS",
            name: "ZeroTTS",
            version: "1.0",
            model_type: "tts",
            description: "Vietnamese Text-to-Speech & Zero-Shot Voice Cloning · ONNX Runtime",
            supported_languages: &["vi-VN", "en-US"],
            download_size_bytes: 940_000_000,
            temp_disk_required_bytes: 300_000_000,
            runtime_dep_size_bytes: 190_000_000,
            estimated_ram_mb: Some(1200),
            estimated_vram_mb: None,
            min_vram_mb: None,
            cpu_compatible: true,
            license: "MIT",
            commercial_ok: Some(true),
            source_repo: "https://github.com/zeroweight-ai/ZeroTTS",
            model_source: "huggingface",
            hf_repo_id: Some("zeroweight-ai/ZeroTTS"),
            hf_files: &[],
            direct_urls: &[],
            required_runtime: Some("zerotts"),
            caps: AudioEngineCapabilities {
                tts: true,
                voice_cloning: true,
                vietnamese_tts: true,
                english_tts: true,
                multi_speaker: true,
                streaming: true,
                speed_control: true,
                offline: true,
                cpu: true,
                cuda: true,
                ..base_caps()
            },
        },
        CatalogTemplate {
            id: "edge-tts-online",
            engine_id: "edge_tts",
            engine_name: "Edge TTS",
            name: "Edge TTS (Online)",
            version: "7.x",
            model_type: "tts",
            description: "Microsoft Neural Voices (vi-VN-HoaiMyNeural, vi-VN-NamMinhNeural, EN) · No weight download",
            supported_languages: &["vi-VN", "en-US", "multilingual"],
            download_size_bytes: 0,
            temp_disk_required_bytes: 0,
            runtime_dep_size_bytes: 0,
            estimated_ram_mb: Some(40),
            estimated_vram_mb: None,
            min_vram_mb: None,
            cpu_compatible: true,
            license: "LGPL-3.0 (CLI) / Microsoft Online Terms",
            commercial_ok: None,
            source_repo: "https://github.com/rany2/edge-tts",
            model_source: "online_cli",
            hf_repo_id: None,
            hf_files: &[],
            direct_urls: &[],
            required_runtime: Some("edge_tts"),
            caps: AudioEngineCapabilities {
                tts: true,
                vietnamese_tts: true,
                english_tts: true,
                timestamps: true,
                speed_control: true,
                pitch_control: true,
                offline: false,
                cpu: true,
                ..base_caps()
            },
        },
        CatalogTemplate {
            id: "whisper-tiny-ct2",
            engine_id: "faster_whisper",
            engine_name: "Whisper (Faster-Whisper)",
            name: "Whisper Tiny",
            version: "ct2-v1",
            model_type: "stt",
            description: "Speech Recognition, Word Timestamps & Subtitles · CTranslate2 (Fastest)",
            supported_languages: &["vi", "en", "multilingual"],
            download_size_bytes: 78_000_000,
            temp_disk_required_bytes: 40_000_000,
            runtime_dep_size_bytes: 160_000_000,
            estimated_ram_mb: Some(450),
            estimated_vram_mb: Some(500),
            min_vram_mb: Some(1024),
            cpu_compatible: true,
            license: "MIT",
            commercial_ok: Some(true),
            source_repo: "https://github.com/SYSTRAN/faster-whisper",
            model_source: "huggingface",
            hf_repo_id: Some("Systran/faster-whisper-tiny"),
            hf_files: &["config.json", "model.bin", "tokenizer.json", "vocabulary.txt"],
            direct_urls: &[],
            required_runtime: Some("faster_whisper"),
            caps: AudioEngineCapabilities {
                stt: true,
                forced_alignment: true,
                timestamps: true,
                offline: true,
                cpu: true,
                cuda: true,
                ..base_caps()
            },
        },
        CatalogTemplate {
            id: "whisper-base-ct2",
            engine_id: "faster_whisper",
            engine_name: "Whisper (Faster-Whisper)",
            name: "Whisper Base",
            version: "ct2-v1",
            model_type: "stt",
            description: "Speech Recognition & Vietnamese Subtitles · Higher accuracy CTranslate2",
            supported_languages: &["vi", "en", "multilingual"],
            download_size_bytes: 148_000_000,
            temp_disk_required_bytes: 60_000_000,
            runtime_dep_size_bytes: 160_000_000,
            estimated_ram_mb: Some(700),
            estimated_vram_mb: Some(800),
            min_vram_mb: Some(1536),
            cpu_compatible: true,
            license: "MIT",
            commercial_ok: Some(true),
            source_repo: "https://github.com/SYSTRAN/faster-whisper",
            model_source: "huggingface",
            hf_repo_id: Some("Systran/faster-whisper-base"),
            hf_files: &["config.json", "model.bin", "tokenizer.json", "vocabulary.txt"],
            direct_urls: &[],
            required_runtime: Some("faster_whisper"),
            caps: AudioEngineCapabilities {
                stt: true,
                forced_alignment: true,
                timestamps: true,
                offline: true,
                cpu: true,
                cuda: true,
                ..base_caps()
            },
        },
        CatalogTemplate {
            id: "whisper-tiny-ggml",
            engine_id: "whisper_cpp",
            engine_name: "whisper.cpp",
            name: "Whisper Tiny GGML",
            version: "ggml-v1",
            model_type: "stt",
            description: "Lightweight GGML model for whisper.cpp CLI (requires whisper-cli on host)",
            supported_languages: &["vi", "en", "multilingual"],
            download_size_bytes: 77_700_000,
            temp_disk_required_bytes: 20_000_000,
            runtime_dep_size_bytes: 0,
            estimated_ram_mb: Some(300),
            estimated_vram_mb: None,
            min_vram_mb: None,
            cpu_compatible: true,
            license: "MIT",
            commercial_ok: Some(true),
            source_repo: "https://github.com/ggml-org/whisper.cpp",
            model_source: "direct",
            hf_repo_id: None,
            hf_files: &[],
            direct_urls: &["https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.bin"],
            required_runtime: Some("whisper_cpp"),
            caps: AudioEngineCapabilities {
                stt: true,
                timestamps: true,
                offline: true,
                cpu: true,
                vulkan: true,
                ..base_caps()
            },
        },
        CatalogTemplate {
            id: "omnivoice-base",
            engine_id: "omnivoice",
            engine_name: "OmniVoice",
            name: "OmniVoice",
            version: "0.1",
            model_type: "voice_cloning",
            description: "Multilingual Voice Cloning (600+ languages) · Requires PyTorch runtime",
            supported_languages: &["vi", "en", "multilingual"],
            download_size_bytes: 2_400_000_000,
            temp_disk_required_bytes: 800_000_000,
            runtime_dep_size_bytes: 2_500_000_000,
            estimated_ram_mb: Some(4500),
            estimated_vram_mb: Some(4500),
            min_vram_mb: Some(6144),
            cpu_compatible: false,
            license: "Apache-2.0",
            commercial_ok: Some(true),
            source_repo: "https://github.com/k2-fsa/OmniVoice",
            model_source: "huggingface",
            hf_repo_id: Some("k2-fsa/OmniVoice"),
            hf_files: &[],
            direct_urls: &[],
            required_runtime: Some("pytorch"),
            caps: AudioEngineCapabilities {
                tts: true,
                voice_cloning: true,
                vietnamese_tts: true,
                english_tts: true,
                offline: true,
                cpu: false,
                cuda: true,
                ..base_caps()
            },
        },
        CatalogTemplate {
            id: "qwen3-tts-1.7b-voicedesign",
            engine_id: "qwen3_tts",
            engine_name: "Qwen3-TTS",
            name: "Qwen3-TTS",
            version: "12Hz-1.7B",
            model_type: "voice_design",
            description: "Voice Design & Generation from natural language · Requires PyTorch & ≥6 GB VRAM",
            supported_languages: &["en", "zh", "ja", "ko", "multilingual"],
            download_size_bytes: 3_600_000_000,
            temp_disk_required_bytes: 1_200_000_000,
            runtime_dep_size_bytes: 2_500_000_000,
            estimated_ram_mb: Some(6500),
            estimated_vram_mb: Some(6000),
            min_vram_mb: Some(6144),
            cpu_compatible: false,
            license: "Apache-2.0",
            commercial_ok: Some(true),
            source_repo: "https://github.com/QwenLM/Qwen3-TTS",
            model_source: "huggingface",
            hf_repo_id: Some("Qwen/Qwen3-TTS-12Hz-1.7B-VoiceDesign"),
            hf_files: &[],
            direct_urls: &[],
            required_runtime: Some("pytorch"),
            caps: AudioEngineCapabilities {
                tts: true,
                voice_design: true,
                english_tts: true,
                emotion_control: true,
                offline: true,
                cpu: false,
                cuda: true,
                ..base_caps()
            },
        },
        CatalogTemplate {
            id: "fun-cosyvoice3-0.5b",
            engine_id: "cosyvoice",
            engine_name: "CosyVoice",
            name: "CosyVoice",
            version: "3-0.5B",
            model_type: "tts",
            description: "Expressive Speech Synthesis & Zero-Shot Cloning · Requires PyTorch runtime",
            supported_languages: &["en", "zh", "ja", "ko", "multilingual"],
            download_size_bytes: 1_500_000_000,
            temp_disk_required_bytes: 600_000_000,
            runtime_dep_size_bytes: 2_500_000_000,
            estimated_ram_mb: Some(3500),
            estimated_vram_mb: Some(3000),
            min_vram_mb: Some(4096),
            cpu_compatible: true,
            license: "Apache-2.0",
            commercial_ok: Some(true),
            source_repo: "https://github.com/FunAudioLLM/CosyVoice",
            model_source: "huggingface",
            hf_repo_id: Some("FunAudioLLM/Fun-CosyVoice3-0.5B-2512"),
            hf_files: &[],
            direct_urls: &[],
            required_runtime: Some("pytorch"),
            caps: AudioEngineCapabilities {
                tts: true,
                voice_cloning: true,
                english_tts: true,
                emotion_control: true,
                streaming: true,
                offline: true,
                cpu: true,
                cuda: true,
                ..base_caps()
            },
        },
        CatalogTemplate {
            id: "kokoro-82m-onnx",
            engine_id: "kokoro",
            engine_name: "Kokoro",
            name: "Kokoro 82M ONNX",
            version: "v1.0",
            model_type: "tts",
            description: "Fast lightweight English/CJK ONNX TTS · Vietnamese NOT supported",
            supported_languages: &["en-US", "en-GB", "ja", "zh"],
            download_size_bytes: 326_000_000,
            temp_disk_required_bytes: 120_000_000,
            runtime_dep_size_bytes: 150_000_000,
            estimated_ram_mb: Some(600),
            estimated_vram_mb: None,
            min_vram_mb: None,
            cpu_compatible: true,
            license: "Apache-2.0",
            commercial_ok: Some(true),
            source_repo: "https://github.com/hexgrad/kokoro",
            model_source: "huggingface",
            hf_repo_id: Some("onnx-community/Kokoro-82M-v1.0-ONNX"),
            hf_files: &[],
            direct_urls: &[],
            required_runtime: Some("kokoro"),
            caps: AudioEngineCapabilities {
                tts: true,
                english_tts: true,
                vietnamese_tts: false,
                speed_control: true,
                offline: true,
                cpu: true,
                cuda: true,
                ..base_caps()
            },
        },
    ]
}

pub fn find_template(model_id: &str) -> Option<CatalogTemplate> {
    catalog_templates().into_iter().find(|t| t.id == model_id)
}

pub fn runtime_is_installed(storage_root: &Path, runtime_name: &str) -> bool {
    match runtime_name {
        "edge_tts" => resolve_executable("edge-tts").is_some(),
        "whisper_cpp" => {
            resolve_executable("whisper-cli").is_some()
                || resolve_executable("whisper-cpp").is_some()
                || resolve_executable("main").is_some()
        }
        other => {
            let py = crate::platform::venv_python_path(&storage_root.join("runtimes").join(other));
            py.is_file()
        }
    }
}

pub fn build_merged_catalog(
    db: &Database,
    storage_root: &Path,
    hw: &HardwareStatus,
    loaded_models: &HashMap<String, String>,
    download_states: &HashMap<String, (String, Option<String>)>,
) -> Vec<AudioCatalogModel> {
    let installed_rows = db.list_audio_models().unwrap_or_default();
    let default_tts = db
        .get_audio_setting("default_tts_model")
        .ok()
        .flatten()
        .and_then(|v| v.as_str().map(String::from));
    let default_stt = db
        .get_audio_setting("default_stt_model")
        .ok()
        .flatten()
        .and_then(|v| v.as_str().map(String::from));

    let mut installed_map: HashMap<String, _> = installed_rows
        .into_iter()
        .map(|r| (r.id.clone(), r))
        .collect();

    let mut out = Vec::new();
    for tpl in catalog_templates() {
        let rt_ok = tpl
            .required_runtime
            .is_none_or(|r| runtime_is_installed(storage_root, r));
        let vram_total = hw.vram_total_mb.unwrap_or(0);
        let gpu_compatible = tpl.caps.cuda
            && hw.cuda_detected
            && tpl.min_vram_mb.is_none_or(|min| vram_total >= min);

        let compat_note = if tpl.model_source == "online_cli" {
            if rt_ok {
                "Online CLI ready (requires internet).".into()
            } else {
                "edge-tts CLI not found on PATH.".into()
            }
        } else if !tpl.cpu_compatible && !gpu_compatible {
            format!(
                "UNSUPPORTED on this host: requires CUDA GPU with ≥{} MB VRAM (detected {} MB).",
                tpl.min_vram_mb.unwrap_or(0),
                vram_total
            )
        } else if tpl.required_runtime == Some("pytorch") {
            "Requires optional PyTorch runtime (not bundled).".into()
        } else if tpl.required_runtime == Some("whisper_cpp") && !rt_ok {
            "Model downloadable, but whisper-cli executable not found on host.".into()
        } else if tpl.caps.cuda && hw.cuda_detected && !gpu_compatible {
            format!(
                "CPU supported; GPU VRAM ({vram_total} MB) below recommended {} MB.",
                tpl.min_vram_mb.unwrap_or(0)
            )
        } else if tpl.cpu_compatible {
            "CPU Ready (optional GPU if runtime supports CUDA).".into()
        } else {
            "Requires compatible GPU.".into()
        };

        let db_row = installed_map.remove(tpl.id);
        let (status, installed_size, revision, last_used, storage_loc, source_kind, err_msg) =
            if let Some((dl_status, dl_err)) = download_states.get(tpl.id) {
                (
                    dl_status.clone(),
                    db_row.as_ref().map(|r| r.size_bytes).unwrap_or(0),
                    db_row.as_ref().map(|r| r.revision.clone()).unwrap_or_else(|| "main".into()),
                    db_row.as_ref().and_then(|r| r.last_used_at.clone()),
                    db_row.as_ref().map(|r| r.install_path.clone()),
                    db_row.as_ref().map(|r| r.source_kind.clone()),
                    dl_err.clone(),
                )
            } else if let Some(loaded_state) = loaded_models.get(tpl.id) {
                let s = if loaded_state == "running" {
                    "active"
                } else {
                    loaded_state.as_str()
                };
                (
                    s.to_string(),
                    db_row.as_ref().map(|r| r.size_bytes).unwrap_or(0),
                    db_row.as_ref().map(|r| r.revision.clone()).unwrap_or_else(|| "main".into()),
                    db_row.as_ref().and_then(|r| r.last_used_at.clone()),
                    db_row.as_ref().map(|r| r.install_path.clone()),
                    db_row.as_ref().map(|r| r.source_kind.clone()),
                    None,
                )
            } else if let Some(row) = db_row {
                let exists = Path::new(&row.install_path).exists();
                let st = if !exists {
                    "missing_files".to_string()
                } else {
                    row.status
                };
                (
                    st,
                    row.size_bytes,
                    row.revision,
                    row.last_used_at,
                    Some(row.install_path),
                    Some(row.source_kind),
                    None,
                )
            } else if tpl.model_source == "online_cli" {
                (
                    if rt_ok { "ready" } else { "not_installed" }.into(),
                    0,
                    "online".into(),
                    None,
                    resolve_executable("edge-tts").map(|p| p.to_string_lossy().into_owned()),
                    Some("online".into()),
                    None,
                )
            } else if !tpl.cpu_compatible && !gpu_compatible {
                ("unsupported".into(), 0, "main".into(), None, None, None, None)
            } else {
                ("not_installed".into(), 0, "main".into(), None, None, None, None)
            };

        let refs = db.list_audio_model_refs(tpl.id).unwrap_or_default();
        let is_default = default_tts.as_deref() == Some(tpl.id)
            || default_stt.as_deref() == Some(tpl.id);

        out.push(AudioCatalogModel {
            id: tpl.id.into(),
            engine_id: tpl.engine_id.into(),
            engine_name: tpl.engine_name.into(),
            name: tpl.name.into(),
            version: tpl.version.into(),
            revision,
            model_type: tpl.model_type.into(),
            description: tpl.description.into(),
            supported_languages: tpl.supported_languages.iter().map(|s| (*s).into()).collect(),
            capabilities: tpl.caps,
            download_size_bytes: tpl.download_size_bytes,
            installed_size_bytes: installed_size,
            temp_disk_required_bytes: tpl.temp_disk_required_bytes,
            runtime_dep_size_bytes: tpl.runtime_dep_size_bytes,
            estimated_ram_mb: tpl.estimated_ram_mb,
            estimated_vram_mb: tpl.estimated_vram_mb,
            min_vram_mb: tpl.min_vram_mb,
            cpu_compatible: tpl.cpu_compatible,
            gpu_compatible,
            compatibility_note: compat_note,
            license: tpl.license.into(),
            commercial_ok: tpl.commercial_ok,
            source_repo: tpl.source_repo.into(),
            model_source: tpl.model_source.into(),
            hf_repo_id: tpl.hf_repo_id.map(String::from),
            hf_files: tpl.hf_files.iter().map(|s| (*s).into()).collect(),
            direct_urls: tpl.direct_urls.iter().map(|s| (*s).into()).collect(),
            required_runtime: tpl.required_runtime.map(String::from),
            status,
            available_update_version: None,
            last_used_at: last_used,
            storage_location: storage_loc,
            source_kind,
            workspace_refs: refs,
            is_default,
            runtime_installed: rt_ok,
            error_message: err_msg,
        });
    }

    // Include any locally imported custom models not in the built-in catalog
    for (_, row) in installed_map {
        let refs = db.list_audio_model_refs(&row.id).unwrap_or_default();
        let st = if !Path::new(&row.install_path).exists() {
            "missing_files".into()
        } else if let Some(ls) = loaded_models.get(&row.id) {
            ls.clone()
        } else {
            row.status
        };
        out.push(AudioCatalogModel {
            id: row.id.clone(),
            engine_id: row.engine_id.clone(),
            engine_name: row.engine_id,
            name: row.name,
            version: row.version,
            revision: row.revision,
            model_type: row.model_type,
            description: "Locally imported model".into(),
            supported_languages: vec![],
            capabilities: base_caps(),
            download_size_bytes: 0,
            installed_size_bytes: row.size_bytes,
            temp_disk_required_bytes: 0,
            runtime_dep_size_bytes: 0,
            estimated_ram_mb: None,
            estimated_vram_mb: None,
            min_vram_mb: None,
            cpu_compatible: true,
            gpu_compatible: hw.cuda_detected,
            compatibility_note: "Imported local model".into(),
            license: if row.license.is_empty() { "User-provided".into() } else { row.license },
            commercial_ok: row.commercial_ok,
            source_repo: row.source_repo.unwrap_or_default(),
            model_source: "local".into(),
            hf_repo_id: None,
            hf_files: vec![],
            direct_urls: vec![],
            required_runtime: None,
            status: st,
            available_update_version: None,
            last_used_at: row.last_used_at,
            storage_location: Some(row.install_path),
            source_kind: Some(row.source_kind),
            workspace_refs: refs,
            is_default: default_tts.as_deref() == Some(row.id.as_str())
                || default_stt.as_deref() == Some(row.id.as_str()),
            runtime_installed: true,
            error_message: None,
        });
    }

    out
}
