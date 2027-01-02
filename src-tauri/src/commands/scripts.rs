use crate::audio_studio::{stt::stt_segments_to_cues, types::{SttSegment, SttWord}};
use crate::db::models::{ScriptDoc, ScriptProduction, ScriptScene, ScriptVersion, ScriptVoice, StoryboardCard};
use crate::error::{AppError, AppResult};
use crate::paths::{slugify_name, validate_existing_dir};
use crate::state::AppState;
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Component, Path};
use tauri::State;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveScriptDocInput {
    pub project_id: String,
    pub title: String,
    pub language: String,
    pub idea: String,
    pub script_text: String,
    pub scenes: Vec<ScriptScene>,
    pub storyboard: Vec<StoryboardCard>,
    pub notes: String,
    #[serde(default)]
    pub production: ScriptProduction,
    pub expected_revision: Option<String>,
    pub snapshot_label: Option<String>,
}

#[tauri::command]
pub fn get_script_doc(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<Option<ScriptDoc>> {
    state.db.get_script_doc(&project_id)
}

#[tauri::command]
pub fn save_script_doc(
    state: State<'_, AppState>,
    input: SaveScriptDocInput,
) -> AppResult<ScriptDoc> {
    validate_document(&input)?;
    let doc = ScriptDoc {
        id: uuid::Uuid::new_v4().to_string(),
        project_id: input.project_id,
        title: input.title,
        language: input.language,
        idea: input.idea,
        script_text: input.script_text,
        scenes: input.scenes,
        storyboard: input.storyboard,
        notes: input.notes,
        production: input.production,
        updated_at: Utc::now().to_rfc3339(),
    };
    state.db.save_script_revision(doc, input.expected_revision.as_deref(), input.snapshot_label.as_deref())
}

fn validate_document(input: &SaveScriptDocInput) -> AppResult<()> {
    let scene_ids: HashSet<_> = input.scenes.iter().map(|scene| scene.id.as_str()).collect();
    let source_ids: HashSet<_> = input.production.sources.iter().map(|source| source.id.as_str()).collect();
    if input.script_text.len() > 1_000_000
        || serde_json::to_vec(&input.production)?.len() > 1_000_000
        || input.scenes.len() > 500
        || input.storyboard.len() > 1000
        || input.production.sources.len() > 100
        || scene_ids.len() != input.scenes.len()
        || source_ids.len() != input.production.sources.len()
        || input.scenes.iter().any(|scene| scene.id.is_empty() || !(0.1..=86_400.0).contains(&scene.duration_secs))
        || input.storyboard.iter().any(|card| !scene_ids.contains(card.scene_id.as_str()))
        || input.production.scene_plans.keys().any(|id| !scene_ids.contains(id.as_str()))
        || input.production.scene_plans.values().any(|plan| plan.source_ids.iter().any(|id| !source_ids.contains(id.as_str())))
        || input.production.target_seconds.is_some_and(|seconds| !(1.0..=86_400.0).contains(&seconds))
    {
        return Err(AppError::Validation("Invalid script, scene duration or production reference".into()));
    }
    for source in &input.production.sources {
        let url = reqwest::Url::parse(&source.url)
            .map_err(|_| AppError::Validation("Enter a public HTTP(S) source URL".into()))?;
        if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some() {
            return Err(AppError::Validation("Use a public HTTP(S) URL without credentials".into()));
        }
    }
    Ok(())
}

#[tauri::command]
pub fn list_script_versions(state: State<'_, AppState>, project_id: String, offset: u32) -> AppResult<Vec<ScriptVersion>> {
    state.db.list_script_versions(&project_id, offset)
}

#[tauri::command]
pub fn get_script_version(state: State<'_, AppState>, project_id: String, version_id: String) -> AppResult<ScriptDoc> {
    state.db.get_script_version(&project_id, &version_id)
}

const AUDIO_EXTENSIONS: &[&str] = &["wav", "mp3", "flac", "aac", "m4a", "ogg", "opus", "aiff"];
const MEDIA_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "gif", "svg", "avif", "mp4", "mov", "mkv", "webm", "m4v",
];

fn reference(root: &Path, raw: &str, extensions: &[&str]) -> Option<Value> {
    let path = Path::new(raw);
    if !path.components().all(|part| matches!(part, Component::Normal(_))) {
        return None;
    }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !extensions.contains(&ext.as_str()) { return None; }
    let canonical = root.join(path).canonicalize().ok()?;
    if !canonical.starts_with(root) || !canonical.is_file() {
        return None;
    }
    let target_ext = canonical.extension()?.to_str()?.to_ascii_lowercase();
    if !extensions.contains(&target_ext.as_str()) { return None; }
    Some(json!({"path": raw, "bytes": canonical.metadata().ok()?.len()}))
}

fn write_package_file(path: &Path, bytes: &[u8]) -> AppResult<()> {
    let temp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| -> std::io::Result<()> {
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    Ok(result?)
}

fn script_output_dir(root: &Path) -> AppResult<std::path::PathBuf> {
    let scripts = root.join("scripts");
    fs::create_dir_all(&scripts)?;
    let scripts = scripts.canonicalize()?;
    if !scripts.starts_with(root) || scripts == root {
        return Err(AppError::PermissionDenied("Production output must stay inside the project scripts directory".into()));
    }
    Ok(scripts)
}

fn scene_caption_segments(voice: &ScriptVoice, narration: &str) -> (Vec<SttSegment>, bool) {
    let words: Vec<_> = voice.words.iter()
        .filter(|word| matches!(word.timing_source.as_str(), "tts_native" | "forced_alignment" | "asr_alignment"))
        .collect();
    let measured = !words.is_empty() && words.len() == voice.words.len()
        && words.iter().all(|word| word.start_ms >= 0 && word.end_ms > word.start_ms && word.end_ms as u64 <= voice.duration_ms)
        && words.windows(2).all(|pair| pair[0].end_ms <= pair[1].start_ms);
    let duration = voice.duration_ms as f64 / 1000.0;
    if measured {
        let segments = words.chunks(6).enumerate().map(|(id, chunk)| {
            let words: Vec<_> = chunk.iter().map(|word| SttWord {
                word: word.word.clone(), start_secs: word.start_ms as f64 / 1000.0,
                end_secs: word.end_ms as f64 / 1000.0, probability: None,
            }).collect();
            SttSegment {
                id, start_secs: words[0].start_secs, end_secs: words[words.len() - 1].end_secs,
                text: words.iter().map(|word| word.word.as_str()).collect::<Vec<_>>().join(" "), words,
            }
        }).collect();
        return (segments, true);
    }
    let words: Vec<_> = narration.split_whitespace().collect();
    let step = duration / words.len().max(1) as f64;
    let segments = words.chunks(6).enumerate().map(|(id, chunk)| SttSegment {
        id, start_secs: (id * 6) as f64 * step, end_secs: (id * 6 + chunk.len()) as f64 * step,
        text: chunk.join(" "), words: vec![],
    }).collect();
    (segments, false)
}

#[tauri::command]
pub fn prepare_script_scene_subtitles(
    state: State<'_, AppState>, project_id: String, scene_id: String, format: String,
) -> AppResult<Value> {
    use crate::video_editor::subtitles::{export_ass, export_srt};
    let project = state.db.get_project(&project_id)?.ok_or_else(|| AppError::NotFound("Project not found".into()))?;
    let doc = state.db.get_script_doc(&project_id)?.ok_or_else(|| AppError::NotFound("Script not found".into()))?;
    let scene = doc.scenes.iter().find(|scene| scene.id == scene_id)
        .ok_or_else(|| AppError::NotFound("Scene not found".into()))?;
    let voice = doc.production.scene_plans.get(&scene_id).and_then(|plan| plan.voice.as_ref())
        .ok_or_else(|| AppError::Validation("Generate voice for this scene first".into()))?;
    let root = validate_existing_dir(Path::new(&project.root_path))?;
    if voice.duration_ms == 0 || scene.narration.trim().is_empty() || voice.source_text.trim() != scene.narration.trim()
        || reference(&root, &voice.path, AUDIO_EXTENSIONS).is_none()
    {
        return Err(AppError::Validation("Scene voice is missing or out of date".into()));
    }
    let (segments, measured) = scene_caption_segments(voice, &scene.narration);
    let timing = if measured { "voice_word_timestamps" } else { "estimated" };
    let cues = stt_segments_to_cues(&segments, timing);
    let content = match format.as_str() {
        "srt" => export_srt(&cues),
        "ass" => {
            let dimensions = match doc.production.aspect_ratio.as_str() {
                "9:16" => (1080, 1920), "1:1" => (1080, 1080), "4:5" => (1080, 1350), _ => (1920, 1080),
            };
            export_ass(&cues, None, dimensions.0, dimensions.1, measured)
        }
        _ => return Err(AppError::Validation("Use SRT or ASS".into())),
    };
    let name = format!("scene-{}-{}.{}", scene.index, uuid::Uuid::new_v4(), format);
    write_package_file(&script_output_dir(&root)?.join(&name), content.as_bytes())?;
    Ok(json!({"path":format!("scripts/{name}"), "timing":timing}))
}

#[tauri::command]
pub fn export_production_package(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<String> {
    let proj = state
        .db
        .get_project(&project_id)?
        .ok_or_else(|| AppError::NotFound(format!("Project '{project_id}' not found")))?;
    let doc = state
        .db
        .get_script_doc(&project_id)?
        .ok_or_else(|| AppError::NotFound("No script document saved for this project".into()))?;
    let root = validate_existing_dir(Path::new(&proj.root_path))?;
    let scripts_dir = script_output_dir(&root)?;

    let slug = slugify_name(if doc.title.trim().is_empty() {
        &proj.name
    } else {
        &doc.title
    });
    let md_path = scripts_dir.join(format!("{slug}_production_package.md"));
    let json_path = scripts_dir.join(format!("{slug}_production_package.json"));

    let mut md = format!(
        "# Production Package: {}\n\n- Language: `{}`\n- Engine: `{}`\n- Updated: `{}`\n\n## Idea\n{}\n\n## Script\n{}\n\n## Structured Scenes\n",
        doc.title, doc.language, proj.engine_id, doc.updated_at, doc.idea, doc.script_text
    );
    for s in &doc.scenes {
        md.push_str(&format!(
            "\n### Scene {}: {} ({:.1}s)\n- Visual Cue: {}\n- Camera/Motion: {}\n- Narration: {}\n",
            s.index, s.title, s.duration_secs, s.visual_cue, s.camera_motion, s.narration
        ));
    }
    if !doc.notes.trim().is_empty() {
        md.push_str(&format!("\n## Production Notes\n{}\n", doc.notes));
    }

    let registered = state.db.list_project_media_assets(&project_id)?;
    let mut start = 0.0;
    let scenes: Vec<Value> = doc.scenes.iter().map(|scene| {
        let end = start + scene.duration_secs;
        let plan = doc.production.scene_plans.get(&scene.id).cloned().unwrap_or_default();
        let assets: Vec<Value> = plan.asset_paths.iter().map(|path| {
            let Some(mut asset) = reference(&root, path, MEDIA_EXTENSIONS)
                .or_else(|| reference(&root, path, AUDIO_EXTENSIONS)) else {
                return json!({"available": false});
            };
            if let Some(record) = registered.iter().find(|record| record.relative_path == *path) {
                asset["license"] = json!(record.license);
                asset["licenseVerified"] = json!(record.license_verified);
                asset["attribution"] = json!(record.attribution);
                asset["storedContentHash"] = json!(record.content_hash);
            }
            asset["available"] = json!(true);
            asset
        }).collect();
        let subtitles = reference(&root, &plan.subtitle_path, &["srt", "ass"]).map(|file| json!({
            "file": file, "timing": plan.subtitle_timing,
            "offsetSeconds": start,
            "outdated": !plan.subtitle_voice_path.is_empty() && plan.voice.as_ref().is_none_or(|voice|
                voice.path != plan.subtitle_voice_path || voice.source_text.trim() != scene.narration.trim()),
        }));
        let voice = plan.voice.as_ref().and_then(|voice| {
            let file = reference(&root, &voice.path, AUDIO_EXTENSIONS)?;
            Some(json!({"file":file, "durationMs":voice.duration_ms, "outdated":voice.source_text.trim() != scene.narration.trim()}))
        });
        let entry = json!({
            "id": scene.id, "title": scene.title, "startSeconds": start, "endSeconds": end,
            "durationSeconds": scene.duration_secs, "narration": scene.narration,
            "visual": scene.visual_cue, "motion": scene.camera_motion, "transition": plan.transition,
            "onScreenText": plan.on_screen_text, "notes": plan.notes, "approved": plan.approved,
            "locked": plan.locked, "assets": assets, "sourceIds": plan.source_ids,
            "subtitles": subtitles, "voice": voice,
        });
        start = end;
        entry
    }).collect();
    let mut brief = doc.production.clone();
    brief.scene_plans.clear();
    let voice = brief.voice.take().and_then(|voice| {
        let file = reference(&root, &voice.path, AUDIO_EXTENSIONS)?;
        let text = if doc.script_text.trim().is_empty() {
            doc.scenes.iter().map(|scene| scene.narration.as_str()).filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n")
        } else {
            doc.script_text.clone()
        };
        Some(json!({"file":file, "durationMs":voice.duration_ms, "outdated":voice.source_text.trim() != text.trim()}))
    });
    // Source links are references to public pages. Credentials and signed query strings are not exported.
    for source in &mut brief.sources {
        if let Ok(mut url) = reqwest::Url::parse(&source.url) {
            url.set_query(None);
            url.set_fragment(None);
            source.url = url.into();
        }
    }
    let composition = state.engines.get(&proj.engine_id)
        .and_then(|engine| engine.inspect_composition(&root).ok());
    let manifest = json!({
        "manifestVersion": 1, "revision": doc.updated_at,
        "project": {"id": project_id, "name":proj.name, "engine":proj.engine_id},
        "title": doc.title, "idea": doc.idea, "language": doc.language,
        "composition": composition.map(|current| json!({
            "width":current.width, "height":current.height, "fps":current.fps,
            "durationSeconds":current.duration_secs
        })),
        "brief": brief, "script":doc.script_text, "notes":doc.notes, "scheduledSeconds":start,
        "scenes":scenes, "storyboard":doc.storyboard, "voice":voice,
    });
    write_package_file(&md_path, md.as_bytes())?;
    write_package_file(&scripts_dir.join(format!("{slug}_script.txt")), doc.script_text.as_bytes())?;
    write_package_file(&json_path, &serde_json::to_vec_pretty(&manifest)?)?;
    Ok(json_path.strip_prefix(&root).map_err(|_| AppError::Internal("Manifest path outside project".into()))?
        .components().map(|part| part.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tts::types::TtsWordTiming;

    #[test]
    fn captions_use_measured_words_or_explicit_estimates() {
        let mut voice = ScriptVoice {
            path: "audio.wav".into(),
            duration_ms: 1000,
            source_text: "Chào bạn".into(),
            words: vec![TtsWordTiming {
                word: "Chào".into(), start_ms: 100, end_ms: 400, timing_source: "tts_native".into(),
            }, TtsWordTiming {
                word: "bạn".into(), start_ms: 450, end_ms: 900, timing_source: "tts_native".into(),
            }],
        };
        let (captions, measured) = scene_caption_segments(&voice, "Chào bạn");
        assert!(measured);
        assert_eq!(captions[0].start_secs, 0.1);
        assert_eq!(captions[0].words.len(), 2);
        voice.words[1].end_ms = 2000;
        let (captions, measured) = scene_caption_segments(&voice, "Chào bạn");
        assert!(!measured);
        assert_eq!(captions[0].end_secs, 1.0);
        assert!(captions[0].words.is_empty());
    }

    #[test]
    fn script_package_references_only_project_media() {
        let path = std::env::temp_dir().join(format!("fb-script-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&path).unwrap();
        let path = path.canonicalize().unwrap();
        fs::write(path.join("media.wav"), b"fixture").unwrap();
        fs::write(path.join(".env"), b"fixture").unwrap();
        assert!(reference(&path, "media.wav", AUDIO_EXTENSIONS).is_some());
        assert!(reference(&path, ".env", AUDIO_EXTENSIONS).is_none());
        assert!(reference(&path, "../media.wav", AUDIO_EXTENSIONS).is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(".env", path.join("linked.wav")).unwrap();
            assert!(reference(&path, "linked.wav", AUDIO_EXTENSIONS).is_none());
        }
        fs::remove_dir_all(path).unwrap();
    }
}
