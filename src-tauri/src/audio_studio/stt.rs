//! Speech-to-Text subtitle export helpers (reusing `video_editor::subtitles` without fabricating timings).
use super::types::{SttSegment, SttTranscriptionResult};
use crate::error::AppResult;
use crate::video_editor::subtitles::{export_ass, export_srt};
use crate::video_editor::types::{SubtitleCue, SubtitleWord};
use std::fs;
use std::path::Path;

pub fn stt_segments_to_cues(segments: &[SttSegment], timing_source: &str) -> Vec<SubtitleCue> {
    segments
        .iter()
        .map(|s| {
            let words: Vec<SubtitleWord> = s
                .words
                .iter()
                .map(|w| SubtitleWord {
                    text: w.word.clone(),
                    start_us: (w.start_secs * 1_000_000.0).round() as i64,
                    end_us: (w.end_secs * 1_000_000.0).round() as i64,
                })
                .collect();
            SubtitleCue {
                id: format!("stt-{}", s.id),
                start_us: (s.start_secs * 1_000_000.0).round() as i64,
                end_us: (s.end_secs * 1_000_000.0).round() as i64,
                text: s.text.clone(),
                speaker: None,
                words,
                layer: 0,
                style_name: Some("Default".into()),
                raw_ass_text: None,
                ass_override_prefix: None,
                margin_l: 0,
                margin_r: 0,
                margin_v: 0,
                effect: None,
                is_drawing: false,
                is_duplicate_layer: false,
                spoken_text: Some(s.text.clone()),
                timing_source: Some(timing_source.to_string()),
                has_karaoke_tags: false,
            }
        })
        .collect()
}

pub fn export_stt_subtitles(
    result: &SttTranscriptionResult,
    format: &str,
    dest_path: Option<&Path>,
    width: u32,
    height: u32,
) -> AppResult<String> {
    let cues = stt_segments_to_cues(&result.segments, &result.timing_source);
    let content = match format.trim().to_ascii_lowercase().as_str() {
        "txt" => result
            .segments
            .iter()
            .map(|s| s.text.trim())
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        "ass" | "ssa" => {
            let has_real_words = result.timing_source == "asr_alignment"
                && cues.iter().any(|c| !c.words.is_empty());
            export_ass(&cues, None, width, height, has_real_words)
        }
        "vtt" => {
            let mut out = String::from("WEBVTT\n\n");
            for c in &cues {
                out.push_str(&format!(
                    "{} --> {}\n{}\n\n",
                    format_vtt_ts(c.start_us),
                    format_vtt_ts(c.end_us),
                    c.text.trim()
                ));
            }
            out
        }
        _ => export_srt(&cues),
    };
    if let Some(p) = dest_path {
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(p, &content)?;
    }
    Ok(content)
}

fn format_vtt_ts(us: i64) -> String {
    let ms = (us.max(0) / 1000) as u64;
    let h = ms / 3_600_000;
    let m = (ms % 3_600_000) / 60_000;
    let s = (ms % 60_000) / 1000;
    let rem = ms % 1000;
    format!("{h:02}:{m:02}:{s:02}.{rem:03}")
}

pub fn parse_whisper_json(
    source_path: &str,
    model_id: &str,
    resp: &serde_json::Value,
) -> SttTranscriptionResult {
    let segments: Vec<SttSegment> = resp
        .get("segments")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    SttTranscriptionResult {
        source_path: source_path.into(),
        model_id: model_id.into(),
        language: resp.get("language").and_then(|v| v.as_str()).unwrap_or("unknown").into(),
        duration_secs: resp.get("durationSecs").and_then(|v| v.as_f64()).unwrap_or(0.0),
        elapsed_ms: resp.get("elapsedMs").and_then(|v| v.as_u64()).unwrap_or(0),
        timing_source: resp.get("timingSource").and_then(|v| v.as_str()).unwrap_or("segment_only").into(),
        full_text: resp.get("fullText").and_then(|v| v.as_str()).unwrap_or("").into(),
        segments,
    }
}
