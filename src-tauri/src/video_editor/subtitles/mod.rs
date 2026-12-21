//! Subtitle parser, validator, ASS fidelity preserver, spoken-text extractor, and libass compiler.
//! Preserves Vietnamese UTF-8 diacritics, original ASS Script Info / Styles / layers / override tags,
//! and cleanly separates spoken narration text from visual formatting commands.
use crate::error::{AppError, AppResult};
use crate::paths::resolve_executable;
use crate::video_editor::types::{
    AssDocumentMeta, ClipKind, NleTimeline, SubtitleCue, SubtitleWord, TextStyle, TimeUs,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleParseReport {
    pub format: String, // "srt" | "vtt" | "ass" | "ssa"
    pub encoding: String,
    pub cues: Vec<SubtitleCue>,
    pub ass_meta: Option<AssDocumentMeta>,
    pub event_count: usize,
    pub total_duration_us: TimeUs,
    pub overlapping_count: usize,
    pub drawing_count: usize,
    pub duplicate_layer_count: usize,
    pub karaoke_count: usize,
    pub warnings: Vec<String>,
}

pub fn parse_timestamp_us(raw: &str) -> Option<TimeUs> {
    let cleaned = raw.trim().replace(',', ".");
    let parts: Vec<&str> = cleaned.split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    let (h, m, s_part) = if parts.len() == 3 {
        (parts[0].parse::<i64>().ok()?, parts[1].parse::<i64>().ok()?, parts[2])
    } else {
        (0, parts[0].parse::<i64>().ok()?, parts[1])
    };
    if h < 0 || !(0..60).contains(&m) {
        return None;
    }
    let (secs_s, frac_s) = s_part.split_once('.').unwrap_or((s_part, "0"));
    let secs = secs_s.parse::<i64>().ok()?;
    if !(0..60).contains(&secs) {
        return None;
    }
    if !frac_s.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut frac = frac_s.chars().take(6).collect::<String>();
    while frac.len() < 6 {
        frac.push('0');
    }
    let micros = frac.parse::<i64>().ok()?;
    Some((h * 3600 + m * 60 + secs) * 1_000_000 + micros)
}

pub fn format_srt_time(us: TimeUs) -> String {
    let c = us.max(0);
    let ms_total = c / 1000;
    let h = ms_total / 3_600_000;
    let m = (ms_total % 3_600_000) / 60_000;
    let s = (ms_total % 60_000) / 1000;
    let ms = ms_total % 1000;
    format!("{h:02}:{m:02}:{s:02},{ms:03}")
}

pub fn format_vtt_time(us: TimeUs) -> String {
    format_srt_time(us).replace(',', ".")
}

pub fn format_ass_time(us: TimeUs) -> String {
    let c = us.max(0);
    let cs_total = c / 10_000;
    let h = cs_total / 360_000;
    let m = (cs_total % 360_000) / 6000;
    let s = (cs_total % 6000) / 100;
    let cs = cs_total % 100;
    format!("{h}:{m:02}:{s:02}.{cs:02}")
}

/// Decodes UTF-8, UTF-8 BOM, UTF-16LE, or UTF-16BE subtitle bytes faithfully.
pub fn decode_subtitle_bytes(bytes: &[u8]) -> AppResult<(String, String)> {
    if bytes.is_empty() {
        return Err(AppError::Validation("Subtitle file is empty.".into()));
    }
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        let s = std::str::from_utf8(&bytes[3..])
            .map_err(|e| AppError::Validation(format!("Invalid UTF-8 BOM subtitle text: {e}")))?;
        return Ok((s.to_string(), "utf-8-bom".into()));
    }
    if bytes.starts_with(&[0xFF, 0xFE]) && bytes.len() % 2 == 0 {
        let u16s: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let s = String::from_utf16(&u16s)
            .map_err(|e| AppError::Validation(format!("Invalid UTF-16LE subtitle text: {e}")))?;
        return Ok((s, "utf-16le".into()));
    }
    if bytes.starts_with(&[0xFE, 0xFF]) && bytes.len() % 2 == 0 {
        let u16s: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        let s = String::from_utf16(&u16s)
            .map_err(|e| AppError::Validation(format!("Invalid UTF-16BE subtitle text: {e}")))?;
        return Ok((s, "utf-16be".into()));
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => Ok((s.to_string(), "utf-8".into())),
        Err(e) => Err(AppError::Validation(format!(
            "Unsupported or corrupted subtitle encoding (expected UTF-8 / UTF-16): {e}"
        ))),
    }
}

/// Detects format from actual content first (never trusts extension alone).
pub fn detect_subtitle_format(text: &str, filename_hint: Option<&str>) -> &'static str {
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    let lower_head: String = trimmed.chars().take(512).collect::<String>().to_ascii_lowercase();
    if lower_head.contains("[script info]")
        || lower_head.contains("[v4+ styles]")
        || lower_head.contains("[v4 styles]")
        || lower_head.contains("\ndialogue:")
        || lower_head.starts_with("dialogue:")
    {
        if lower_head.contains("[v4 styles]") && !lower_head.contains("[v4+ styles]") {
            return "ssa";
        }
        return "ass";
    }
    if lower_head.starts_with("webvtt") {
        return "vtt";
    }
    if trimmed.contains("-->") {
        if let Some(ext) = filename_hint
            .and_then(|n| std::path::Path::new(n).extension())
            .and_then(|e| e.to_str())
        {
            if ext.eq_ignore_ascii_case("vtt") {
                return "vtt";
            }
        }
        return "srt";
    }
    match filename_hint
        .and_then(|n| std::path::Path::new(n).extension())
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("ass") => "ass",
        Some("ssa") => "ssa",
        Some("vtt") => "vtt",
        _ => "srt",
    }
}

/// Full content-validated parser returning cues, ASS preservation metadata, overlap/duplicate diagnostics,
/// drawing detection, missing font warnings, and line-level error messages.
pub fn parse_subtitle_content(bytes: &[u8], filename_hint: Option<&str>) -> AppResult<SubtitleParseReport> {
    let (decoded, encoding) = decode_subtitle_bytes(bytes)?;
    parse_subtitle_text_with_encoding(&decoded, &encoding, filename_hint)
}

pub fn parse_subtitle_text(text: &str, filename_hint: Option<&str>) -> AppResult<SubtitleParseReport> {
    let (clean, enc) = if let Some(rest) = text.strip_prefix('\u{feff}') {
        (rest, "utf-8-bom")
    } else {
        (text, "utf-8")
    };
    parse_subtitle_text_with_encoding(clean, enc, filename_hint)
}

fn parse_subtitle_text_with_encoding(
    raw: &str,
    encoding: &str,
    filename_hint: Option<&str>,
) -> AppResult<SubtitleParseReport> {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    if normalized.trim().is_empty() {
        return Err(AppError::Validation("Subtitle content is empty.".into()));
    }
    let fmt = detect_subtitle_format(&normalized, filename_hint);
    let mut warnings = Vec::new();

    let (mut cues, ass_meta) = match fmt {
        "ass" | "ssa" => {
            let (c, meta, w) = parse_ass_detailed(&normalized, fmt);
            warnings.extend(w);
            (c, Some(meta))
        }
        "vtt" => {
            let (c, w) = parse_srt_like_detailed(&normalized, true);
            warnings.extend(w);
            (c, None)
        }
        _ => {
            let (c, w) = parse_srt_like_detailed(&normalized, false);
            warnings.extend(w);
            (c, None)
        }
    };

    if cues.is_empty() {
        let extra = if warnings.is_empty() {
            String::new()
        } else {
            format!(" Details: {}", warnings.join(" | "))
        };
        return Err(AppError::Validation(format!(
            "No valid {fmt} subtitle cues found.{extra}"
        )));
    }

    // Sort deterministically by start time, then layer
    cues.sort_by_key(|c| (c.start_us, c.layer));

    // Mark duplicate overlapping narration layers (e.g., ASS shadow/outline/karaoke highlight copies)
    let mut duplicate_layer_count = 0usize;
    let mut overlapping_count = 0usize;
    let mut drawing_count = 0usize;
    let mut karaoke_count = 0usize;

    let mut seen_spoken: Vec<(TimeUs, TimeUs, String)> = Vec::new();
    let mut max_end: TimeUs = 0;

    for cue in &mut cues {
        max_end = max_end.max(cue.end_us);
        if cue.is_drawing {
            drawing_count += 1;
            continue;
        }
        if cue.has_karaoke_tags {
            karaoke_count += 1;
        }
        let spoken_norm = cue
            .spoken_text
            .as_deref()
            .unwrap_or(&cue.text)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();

        let overlaps_prev = seen_spoken
            .iter()
            .any(|(s, e, _)| cue.start_us < *e && cue.end_us > *s);
        if overlaps_prev {
            overlapping_count += 1;
        }
        let dup_match = !spoken_norm.is_empty()
            && seen_spoken.iter().any(|(s, e, t)| {
                *t == spoken_norm && cue.start_us < *e + 50_000 && cue.end_us + 50_000 > *s
            });
        if dup_match {
            cue.is_duplicate_layer = true;
            duplicate_layer_count += 1;
        } else if !spoken_norm.is_empty() {
            seen_spoken.push((cue.start_us, cue.end_us, spoken_norm));
        }
    }

    if duplicate_layer_count > 0 {
        warnings.push(format!(
            "Detected {duplicate_layer_count} duplicate overlapping subtitle layer(s); excluded from narration by default."
        ));
    }
    if drawing_count > 0 {
        warnings.push(format!(
            "Detected {drawing_count} ASS vector drawing event(s); excluded from speech synthesis."
        ));
    }
    if let Some(ref meta) = ass_meta {
        if !meta.missing_fonts.is_empty() {
            warnings.push(format!(
                "Missing font(s) on host: {}. Using fallback '{}'.",
                meta.missing_fonts.join(", "),
                meta.fallback_font
            ));
        }
    }

    let event_count = cues.len();
    Ok(SubtitleParseReport {
        format: fmt.into(),
        encoding: encoding.into(),
        cues,
        ass_meta,
        event_count,
        total_duration_us: max_end,
        overlapping_count,
        drawing_count,
        duplicate_layer_count,
        karaoke_count,
        warnings,
    })
}

pub fn make_cue(start_us: TimeUs, end_us: TimeUs, text: String) -> SubtitleCue {
    let spoken = extract_spoken_text(&text);
    SubtitleCue {
        id: uuid::Uuid::new_v4().to_string(),
        start_us,
        end_us: end_us.max(start_us + 100_000),
        text,
        speaker: None,
        words: Vec::new(),
        layer: 0,
        style_name: None,
        raw_ass_text: None,
        ass_override_prefix: None,
        margin_l: 0,
        margin_r: 0,
        margin_v: 0,
        effect: None,
        is_drawing: false,
        is_duplicate_layer: false,
        spoken_text: Some(spoken),
        timing_source: None,
        has_karaoke_tags: false,
    }
}

pub fn parse_srt(input: &str) -> Vec<SubtitleCue> {
    parse_srt_like_detailed(&input.replace("\r\n", "\n").replace('\r', "\n"), false).0
}

pub fn parse_vtt(input: &str) -> Vec<SubtitleCue> {
    let stripped = input.strip_prefix('\u{feff}').unwrap_or(input);
    parse_srt_like_detailed(&stripped.replace("\r\n", "\n").replace('\r', "\n"), true).0
}

fn parse_srt_like_detailed(normalized: &str, is_vtt: bool) -> (Vec<SubtitleCue>, Vec<String>) {
    let mut cues = Vec::new();
    let mut warnings = Vec::new();
    let mut line_cursor = 1usize;

    for raw_block in normalized.split("\n\n") {
        let block_start_line = line_cursor;
        line_cursor += raw_block.lines().count() + 1;
        let lines: Vec<&str> = raw_block.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        if lines.is_empty() {
            continue;
        }
        if is_vtt && (lines[0].starts_with("WEBVTT") || lines[0].starts_with("NOTE") || lines[0].starts_with("STYLE")) {
            continue;
        }
        let Some(arrow_idx) = lines.iter().position(|l| l.contains("-->")) else {
            if lines.len() >= 2 {
                warnings.push(format!("Line {block_start_line}: block missing '-->' timestamp line."));
            }
            continue;
        };
        let Some((a, b)) = lines[arrow_idx].split_once("-->") else { continue };
        let b_clean = b.split_whitespace().next().unwrap_or(b);
        let (Some(start_us), Some(end_us)) = (parse_timestamp_us(a), parse_timestamp_us(b_clean)) else {
            warnings.push(format!(
                "Line {}: invalid timestamp '{}'.",
                block_start_line + arrow_idx,
                lines[arrow_idx]
            ));
            continue;
        };
        if end_us <= start_us {
            warnings.push(format!(
                "Line {}: end timestamp <= start timestamp; adjusted by +100ms.",
                block_start_line + arrow_idx
            ));
        }
        let text = lines[arrow_idx + 1..].join("\n");
        if text.is_empty() {
            continue;
        }
        let mut cue = make_cue(start_us, end_us, text);
        // Strip basic HTML inline tags (<i>, <b>, <font>) for spoken text only
        cue.spoken_text = Some(extract_spoken_text(&cue.text));
        cues.push(cue);
    }
    (cues, warnings)
}

pub fn parse_ass(input: &str) -> Vec<SubtitleCue> {
    parse_ass_detailed(&input.replace("\r\n", "\n").replace('\r', "\n"), "ass").0
}

fn parse_ass_detailed(normalized: &str, fmt: &str) -> (Vec<SubtitleCue>, AssDocumentMeta, Vec<String>) {
    let mut cues = Vec::new();
    let mut warnings = Vec::new();
    let mut section = String::new();
    let mut script_info_lines = Vec::new();
    let mut style_lines = Vec::new();
    let mut style_names = Vec::new();
    let mut font_names = HashSet::new();
    let mut play_res_x = None;
    let mut play_res_y = None;

    for (line_idx, raw_line) in normalized.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed.to_ascii_lowercase();
            continue;
        }
        if section == "[script info]" {
            script_info_lines.push(raw_line.to_string());
            if let Some(v) = trimmed.strip_prefix("PlayResX:") {
                play_res_x = v.trim().parse::<u32>().ok();
            } else if let Some(v) = trimmed.strip_prefix("PlayResY:") {
                play_res_y = v.trim().parse::<u32>().ok();
            }
            continue;
        }
        if section == "[v4+ styles]" || section == "[v4 styles]" {
            style_lines.push(raw_line.to_string());
            if let Some(rest) = trimmed.strip_prefix("Style:") {
                let cols: Vec<&str> = rest.split(',').collect();
                if let Some(name) = cols.first().map(|s| s.trim()) {
                    if !name.is_empty() {
                        style_names.push(name.to_string());
                    }
                }
                if let Some(font) = cols.get(1).map(|s| s.trim().trim_start_matches('@')) {
                    if !font.is_empty() {
                        font_names.insert(font.to_string());
                    }
                }
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("Dialogue:") {
            let parts: Vec<&str> = rest.splitn(10, ',').collect();
            if parts.len() < 10 {
                warnings.push(format!("Line {}: malformed ASS Dialogue event (< 10 fields).", line_idx + 1));
                continue;
            }
            let layer = parts[0].trim().parse::<i32>().unwrap_or(0);
            let (Some(start_us), Some(end_us)) = (parse_timestamp_us(parts[1]), parse_timestamp_us(parts[2])) else {
                warnings.push(format!("Line {}: invalid ASS timestamps '{}' -> '{}'.", line_idx + 1, parts[1], parts[2]));
                continue;
            };
            let style_name = parts[3].trim();
            let actor = parts[4].trim();
            let margin_l = parts[5].trim().parse::<i32>().unwrap_or(0);
            let margin_r = parts[6].trim().parse::<i32>().unwrap_or(0);
            let margin_v = parts[7].trim().parse::<i32>().unwrap_or(0);
            let effect = parts[8].trim();
            let raw_ass_text = parts[9];

            if raw_ass_text.matches('{').count() != raw_ass_text.matches('}').count() {
                warnings.push(format!("Line {}: unbalanced ASS override braces.", line_idx + 1));
            }

            let is_drawing = is_ass_drawing(raw_ass_text);
            let has_karaoke_tags = has_ass_karaoke_tags(raw_ass_text);
            let prefix = extract_leading_override_prefix(raw_ass_text);
            let spoken = extract_ass_spoken_text(raw_ass_text);
            let display_text = spoken.clone();

            if !is_drawing && display_text.is_empty() {
                continue;
            }

            // Capture inline \fn font overrides for missing-font diagnostics
            for fn_name in extract_inline_fonts(raw_ass_text) {
                font_names.insert(fn_name);
            }

            cues.push(SubtitleCue {
                id: uuid::Uuid::new_v4().to_string(),
                start_us,
                end_us: end_us.max(start_us + 100_000),
                text: display_text,
                speaker: (!actor.is_empty()).then(|| actor.to_string()),
                words: Vec::new(),
                layer,
                style_name: (!style_name.is_empty()).then(|| style_name.to_string()),
                raw_ass_text: Some(raw_ass_text.to_string()),
                ass_override_prefix: prefix,
                margin_l,
                margin_r,
                margin_v,
                effect: (!effect.is_empty()).then(|| effect.to_string()),
                is_drawing,
                is_duplicate_layer: false,
                spoken_text: Some(spoken),
                timing_source: has_karaoke_tags.then(|| "ass_original_karaoke".into()),
                has_karaoke_tags,
            });
        }
    }

    let (missing_fonts, fallback_font) = detect_missing_fonts(&font_names);
    let meta = AssDocumentMeta {
        source_format: fmt.into(),
        script_info_raw: script_info_lines.join("\n"),
        play_res_x,
        play_res_y,
        styles_raw: style_lines.join("\n"),
        style_names,
        raw_ass_source: Some(normalized.to_string()),
        missing_fonts,
        fallback_font,
    };
    (cues, meta, warnings)
}

/// Strips ALL ASS override tags `{...}`, vector drawing blocks (`\p1...\p0`),
/// and converts line breaks `\N`, `\n`, `\h` into clean spoken text WITHOUT mutating `raw_ass_text`.
pub fn extract_ass_spoken_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    let mut in_brace = false;
    let mut tag_buf = String::new();
    let mut drawing_level: i32 = 0;

    while let Some(ch) = chars.next() {
        if in_brace {
            if ch == '}' {
                in_brace = false;
                if let Some(level) = parse_p_tag_level(&tag_buf) {
                    drawing_level = level;
                }
                tag_buf.clear();
            } else {
                tag_buf.push(ch);
            }
            continue;
        }
        if ch == '{' {
            in_brace = true;
            tag_buf.clear();
            continue;
        }
        if drawing_level > 0 {
            continue;
        }
        if ch == '\\' {
            if let Some(&next) = chars.peek() {
                match next {
                    'N' | 'n' | 'h' => {
                        chars.next();
                        out.push(' ');
                        continue;
                    }
                    _ => {}
                }
            }
        }
        out.push(ch);
    }

    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Strips ASS tags, HTML inline tags (<i>, <b>, <font...>), and normalizes whitespace for TTS synthesis.
pub fn extract_spoken_text(raw: &str) -> String {
    let no_ass = extract_ass_spoken_text(raw);
    let mut out = String::with_capacity(no_ass.len());
    let mut in_html = false;
    for ch in no_ass.chars() {
        match ch {
            '<' => in_html = true,
            '>' => in_html = false,
            _ if !in_html => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_p_tag_level(tag_block: &str) -> Option<i32> {
    let mut result = None;
    for part in tag_block.split('\\') {
        if let Some(rest) = part.strip_prefix('p') {
            if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                result = rest.parse::<i32>().ok();
            }
        }
    }
    result
}

pub fn is_ass_drawing(raw: &str) -> bool {
    let mut in_brace = false;
    let mut tag = String::new();
    for ch in raw.chars() {
        match ch {
            '{' => {
                in_brace = true;
                tag.clear();
            }
            '}' => {
                in_brace = false;
                if parse_p_tag_level(&tag).is_some_and(|lvl| lvl > 0) {
                    return true;
                }
            }
            _ if in_brace => tag.push(ch),
            _ => {}
        }
    }
    false
}

pub fn has_ass_karaoke_tags(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    for marker in ["\\kf", "\\ko", "\\k"] {
        for (idx, _) in lower.match_indices(marker) {
            let after = &lower[idx + marker.len()..];
            if after.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                return true;
            }
        }
    }
    false
}

fn extract_leading_override_prefix(raw: &str) -> Option<String> {
    let trimmed = raw.trim_start();
    if trimmed.starts_with('{') {
        if let Some(end) = trimmed.find('}') {
            let block = &trimmed[..=end];
            if !has_ass_karaoke_tags(block) {
                return Some(block.to_string());
            }
        }
    }
    None
}

fn extract_inline_fonts(raw: &str) -> Vec<String> {
    let mut fonts = Vec::new();
    let mut in_brace = false;
    let mut tag = String::new();
    for ch in raw.chars() {
        match ch {
            '{' => {
                in_brace = true;
                tag.clear();
            }
            '}' => {
                in_brace = false;
                for part in tag.split('\\') {
                    if let Some(rest) = part.strip_prefix("fn") {
                        let name = rest.trim().trim_start_matches('@');
                        if !name.is_empty() {
                            fonts.push(name.to_string());
                        }
                    }
                }
            }
            _ if in_brace => tag.push(ch),
            _ => {}
        }
    }
    fonts
}

fn detect_missing_fonts(requested: &HashSet<String>) -> (Vec<String>, String) {
    let fallback = "Noto Sans".to_string();
    if requested.is_empty() {
        return (vec![], fallback);
    }
    let Some(fc_list) = resolve_executable("fc-list") else {
        return (vec![], fallback);
    };
    let Ok(out) = Command::new(fc_list)
        .args([":", "family"])
        .stdin(Stdio::null())
        .output()
    else {
        return (vec![], fallback);
    };
    if !out.status.success() {
        return (vec![], fallback);
    }
    let installed: HashSet<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .flat_map(|l| l.split(','))
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let mut missing: Vec<String> = requested
        .iter()
        .filter(|f| !installed.contains(&f.to_ascii_lowercase()))
        .cloned()
        .collect();
    missing.sort();
    (missing, fallback)
}

pub fn export_srt(cues: &[SubtitleCue]) -> String {
    let mut out = String::new();
    for (i, cue) in cues.iter().enumerate() {
        if cue.is_drawing {
            continue;
        }
        let _ = writeln!(
            out,
            "{}\n{} --> {}\n{}\n",
            i + 1,
            format_srt_time(cue.start_us),
            format_srt_time(cue.end_us),
            cue.text
        );
    }
    out
}

pub fn export_vtt(cues: &[SubtitleCue]) -> String {
    let mut out = String::from("WEBVTT\n\n");
    for cue in cues {
        if cue.is_drawing {
            continue;
        }
        let _ = writeln!(
            out,
            "{} --> {}\n{}\n",
            format_vtt_time(cue.start_us),
            format_vtt_time(cue.end_us),
            cue.text
        );
    }
    out
}

/// Exports faithful ASS v4+ script preserving Script Info, PlayRes, V4+ Styles, layers,
/// margins, and override tags (`\pos`, `\move`, `\fad`, `\t`, `\frz`, `\k`, etc.).
/// When `cue.words` holds REAL verified word timestamps, regenerates `\kf` karaoke tags.
pub fn export_ass(
    cues: &[SubtitleCue],
    ass_meta: Option<&AssDocumentMeta>,
    width: u32,
    height: u32,
    use_verified_karaoke: bool,
) -> String {
    let script_info = ass_meta
        .filter(|m| !m.script_info_raw.trim().is_empty())
        .map(|m| m.script_info_raw.clone())
        .unwrap_or_else(|| {
            format!(
                "ScriptType: v4.00+\nWrapStyle: 0\nPlayResX: {width}\nPlayResY: {height}\nScaledBorderAndShadow: yes"
            )
        });
    let styles = ass_meta
        .filter(|m| !m.styles_raw.trim().is_empty())
        .map(|m| m.styles_raw.clone())
        .unwrap_or_else(|| {
            format!(
                "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Noto Sans,{:.1},&H00FFFFFF,&H0049FFD5,&H00171717,&H99000000,-1,0,0,0,100,100,0,0,1,2.5,1.5,2,36,36,{},1",
                (height as f64 * 0.048).clamp(24.0, 64.0),
                (height as f64 * 0.07).round() as i32
            )
        });

    let mut events = String::new();
    for cue in cues {
        if cue.end_us <= cue.start_us {
            continue;
        }
        let style = cue.style_name.as_deref().unwrap_or("Default");
        let name = cue.speaker.as_deref().unwrap_or("");
        let effect = cue.effect.as_deref().unwrap_or("");
        let body = if use_verified_karaoke && !cue.words.is_empty() {
            let prefix = cue.ass_override_prefix.as_deref().unwrap_or("");
            format!("{prefix}{}", build_karaoke_tags(&cue.words))
        } else if let Some(ref raw) = cue.raw_ass_text {
            // Preserve original ASS overrides/karaoke/drawing tags when unmodified!
            if cue.is_drawing || extract_ass_spoken_text(raw) == extract_spoken_text(&cue.text) {
                raw.clone()
            } else {
                let prefix = cue.ass_override_prefix.as_deref().unwrap_or("");
                format!("{prefix}{}", escape_ass_text(&cue.text))
            }
        } else {
            let prefix = cue.ass_override_prefix.as_deref().unwrap_or("");
            format!("{prefix}{}", escape_ass_text(&cue.text))
        };
        let _ = writeln!(
            events,
            "Dialogue: {},{},{},{style},{name},{},{},{},{effect},{body}",
            cue.layer,
            format_ass_time(cue.start_us),
            format_ass_time(cue.end_us),
            cue.margin_l,
            cue.margin_r,
            cue.margin_v
        );
    }

    format!(
        "[Script Info]\n{script_info}\n\n[V4+ Styles]\n{styles}\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n{events}"
    )
}

pub fn build_karaoke_tags(words: &[SubtitleWord]) -> String {
    let mut k = String::new();
    for w in words {
        let dur_cs = ((w.end_us - w.start_us).max(10_000) / 10_000) as i64;
        let _ = write!(k, "{{\\kf{dur_cs}}}{} ", escape_ass_text(&w.text));
    }
    k.trim().to_string()
}

fn hex_to_ass_color(hex: &str, alpha: f64) -> String {
    let clean = hex.trim().trim_start_matches('#');
    let (r, g, b) = if clean.len() == 6 {
        (
            u8::from_str_radix(&clean[0..2], 16).unwrap_or(255),
            u8::from_str_radix(&clean[2..4], 16).unwrap_or(255),
            u8::from_str_radix(&clean[4..6], 16).unwrap_or(255),
        )
    } else {
        (255, 255, 255)
    };
    let a = ((1.0 - alpha.clamp(0.0, 1.0)) * 255.0).round() as u8;
    format!("&H{a:02X}{b:02X}{g:02X}{r:02X}")
}

fn escape_ass_text(text: &str) -> String {
    text.replace('\r', "")
        .replace('\n', "\\N")
        .replace('{', "(")
        .replace('}', ")")
}

/// Compiles all visible text clips and subtitle tracks into an ASS v4+ script for `libass` burn-in.
/// Preserves original imported ASS `[Script Info]`, `[V4+ Styles]`, layers, margins, and overrides!
pub fn compile_timeline_ass(timeline: &NleTimeline, burn_subtitles: bool) -> Option<String> {
    let mut script_info_override: Option<String> = None;
    let mut styles = String::from(
        "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n",
    );
    let mut seen_styles = HashSet::new();
    let mut events = String::new();
    let mut style_idx = 0usize;

    for track in &timeline.tracks {
        if !track.visible {
            continue;
        }
        for clip in &track.clips {
            if !clip.enabled {
                continue;
            }
            if clip.kind == ClipKind::Text {
                if let Some(ref ts) = clip.text {
                    if ts.content.trim().is_empty() {
                        continue;
                    }
                    let style_name = format!("Txt{style_idx}");
                    style_idx += 1;
                    push_text_style_and_event(
                        &mut styles,
                        &mut events,
                        &style_name,
                        ts,
                        timeline.width,
                        timeline.height,
                        clip.start_us,
                        clip.end_us(),
                        clip.transform.x,
                        clip.transform.y,
                        clip.opacity,
                    );
                }
            } else if clip.kind == ClipKind::Subtitle && burn_subtitles {
                // Preserve full ASS metadata when present (never flatten advanced ASS to generic style!)
                if let Some(ref meta) = clip.ass_meta {
                    if !meta.script_info_raw.trim().is_empty() && script_info_override.is_none() {
                        script_info_override = Some(meta.script_info_raw.clone());
                    }
                    for line in meta.styles_raw.lines() {
                        let trimmed = line.trim();
                        if trimmed.starts_with("Style:") {
                            let name = trimmed
                                .strip_prefix("Style:")
                                .and_then(|s| s.split(',').next())
                                .map(str::trim)
                                .unwrap_or("");
                            if seen_styles.insert(name.to_string()) {
                                let _ = writeln!(styles, "{trimmed}");
                            }
                        }
                    }
                    let style_map: HashMap<&str, &str> = HashMap::new();
                    let _ = style_map;
                    for cue in &clip.subtitles {
                        let abs_start = clip.start_us + cue.start_us;
                        let abs_end = clip.start_us + cue.end_us;
                        if abs_end <= abs_start {
                            continue;
                        }
                        let st = cue.style_name.as_deref().unwrap_or("Default");
                        let name = cue.speaker.as_deref().unwrap_or("");
                        let eff = cue.effect.as_deref().unwrap_or("");
                        let use_karaoke = clip
                            .text
                            .as_ref()
                            .is_some_and(|ts| ts.animation_preset == "karaoke")
                            && !cue.words.is_empty();
                        let txt = if use_karaoke {
                            let prefix = cue.ass_override_prefix.as_deref().unwrap_or("");
                            format!("{prefix}{}", build_karaoke_tags(&cue.words))
                        } else if let Some(ref raw) = cue.raw_ass_text {
                            if cue.is_drawing || extract_ass_spoken_text(raw) == extract_spoken_text(&cue.text) {
                                raw.clone()
                            } else {
                                let prefix = cue.ass_override_prefix.as_deref().unwrap_or("");
                                format!("{prefix}{}", escape_ass_text(&cue.text))
                            }
                        } else {
                            let prefix = cue.ass_override_prefix.as_deref().unwrap_or("");
                            format!("{prefix}{}", escape_ass_text(&cue.text))
                        };
                        let _ = writeln!(
                            events,
                            "Dialogue: {},{},{},{st},{name},{},{},{},{eff},{txt}",
                            cue.layer,
                            format_ass_time(abs_start),
                            format_ass_time(abs_end),
                            cue.margin_l,
                            cue.margin_r,
                            cue.margin_v
                        );
                    }
                    continue;
                }

                let ts = clip.text.clone().unwrap_or_else(|| TextStyle {
                    font_size: (timeline.height as f64 * 0.048).clamp(24.0, 64.0),
                    background_color: Some("#000000".into()),
                    background_opacity: 0.65,
                    ..TextStyle::default()
                });
                let style_name = format!("Sub{style_idx}");
                style_idx += 1;
                let align = 2; // bottom center
                let primary = hex_to_ass_color(&ts.color, 1.0);
                let outline = hex_to_ass_color(&ts.stroke_color, 1.0);
                let back = hex_to_ass_color(
                    ts.background_color.as_deref().unwrap_or("#000000"),
                    ts.background_opacity,
                );
                let border_style = if ts.background_color.is_some() { 3 } else { 1 };
                let bold = if ts.font_weight >= 600 { -1 } else { 0 };
                let font = if ts.font_family.trim().is_empty() {
                    "Noto Sans"
                } else {
                    ts.font_family.trim()
                };
                let margin_v = (timeline.height as f64 * 0.07).round() as i32;
                let _ = writeln!(
                    styles,
                    "Style: {style_name},{font},{:.1},{primary},&H0049FFD5,{outline},{back},{bold},0,0,0,100,100,{:.1},0,{border_style},{:.1},{:.1},{align},36,36,{margin_v},1",
                    ts.font_size, ts.letter_spacing, ts.stroke_width.max(1.5), ts.shadow_blur.clamp(0.0, 4.0)
                );

                for cue in &clip.subtitles {
                    if cue.is_drawing {
                        continue;
                    }
                    let abs_start = clip.start_us + cue.start_us;
                    let abs_end = clip.start_us + cue.end_us;
                    if abs_end <= abs_start {
                        continue;
                    }
                    let txt = if !cue.words.is_empty() && ts.animation_preset == "karaoke" {
                        build_karaoke_tags(&cue.words)
                    } else {
                        escape_ass_text(&cue.text)
                    };
                    let _ = writeln!(
                        events,
                        "Dialogue: 1,{},{},{style_name},,0,0,0,,{txt}",
                        format_ass_time(abs_start),
                        format_ass_time(abs_end)
                    );
                }
            }
        }
    }

    if events.is_empty() {
        return None;
    }

    let script_info = script_info_override.unwrap_or_else(|| {
        format!(
            "ScriptType: v4.00+\nWrapStyle: 0\nPlayResX: {}\nPlayResY: {}\nScaledBorderAndShadow: yes",
            timeline.width, timeline.height
        )
    });

    Some(format!(
        "[Script Info]\n{script_info}\n\n[V4+ Styles]\n{styles}\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n{events}"
    ))
}

#[allow(clippy::too_many_arguments)]
fn push_text_style_and_event(
    styles: &mut String,
    events: &mut String,
    style_name: &str,
    ts: &TextStyle,
    canvas_w: u32,
    canvas_h: u32,
    start_us: TimeUs,
    end_us: TimeUs,
    tx: f64,
    ty: f64,
    opacity: f64,
) {
    let primary = hex_to_ass_color(&ts.color, opacity);
    let outline = hex_to_ass_color(&ts.stroke_color, opacity);
    let back = hex_to_ass_color(
        ts.background_color.as_deref().unwrap_or(&ts.shadow_color),
        if ts.background_color.is_some() { ts.background_opacity * opacity } else { 0.65 * opacity },
    );
    let border_style = if ts.background_color.is_some() { 3 } else { 1 };
    let bold = if ts.font_weight >= 600 { -1 } else { 0 };
    let font = if ts.font_family.trim().is_empty() { "Noto Sans" } else { ts.font_family.trim() };
    let align = match ts.align.as_str() {
        "left" => 4,
        "right" => 6,
        _ => 5,
    };
    let _ = writeln!(
        styles,
        "Style: {style_name},{font},{:.1},{primary},&H0000FFFF,{outline},{back},{bold},0,0,0,100,100,{:.1},0,{border_style},{:.1},{:.1},{align},24,24,24,1",
        ts.font_size, ts.letter_spacing, ts.stroke_width.clamp(0.0, 12.0), ts.shadow_blur.clamp(0.0, 6.0)
    );

    let px = (canvas_w as f64 * (0.5 + tx)).round() as i32;
    let py = (canvas_h as f64 * (0.5 + ty)).round() as i32;
    let anim_tag = match ts.animation_preset.as_str() {
        "fade" => "\\fad(300,300)".to_string(),
        "pop" => "\\fscx60\\fscy60\\t(0,220,\\fscx100\\fscy100)".to_string(),
        "bounce" => "\\fscx85\\fscy85\\t(0,180,\\fscx110\\fscy110)\\t(180,320,\\fscx100\\fscy100)".to_string(),
        "slide" => format!("\\move({px},{},{px},{py},0,300)", py + 60),
        _ => String::new(),
    };
    let pos_tag = if ts.animation_preset == "slide" {
        anim_tag
    } else {
        format!("\\pos({px},{py}){anim_tag}")
    };
    let _ = writeln!(
        events,
        "Dialogue: 2,{},{},{style_name},,0,0,0,,{{{pos_tag}}}{}",
        format_ass_time(start_us),
        format_ass_time(end_us),
        escape_ass_text(&ts.content)
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video_editor::types::{NleClip, RationalFps};

    #[test]
    fn round_trips_vietnamese_srt_vtt_and_compiles_ass() {
        let srt = "1\n00:00:00,500 --> 00:00:02,750\nXin chào Việt Nam — Dấu tiếng Việt!\n\n";
        let cues = parse_srt(srt);
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].start_us, 500_000);
        assert_eq!(cues[0].end_us, 2_750_000);
        assert!(cues[0].text.contains("Việt Nam"));

        let vtt = export_vtt(&cues);
        assert!(vtt.starts_with("WEBVTT"));
        assert_eq!(parse_vtt(&vtt)[0].text, cues[0].text);

        let mut tl = NleTimeline::default_for_resolution(1280, 720, RationalFps::default(), "16:9");
        let mut txt = NleClip::new_basic("t1".into(), "Tiêu đề".into(), ClipKind::Text, None, 0, 2_000_000);
        txt.text = Some(TextStyle { content: "Xin chào Việt Nam".into(), animation_preset: "fade".into(), ..TextStyle::default() });
        tl.tracks[0].clips.push(txt);
        let ass = compile_timeline_ass(&tl, true).unwrap();
        assert!(ass.contains("Xin chào Việt Nam"));
        assert!(ass.contains("Noto Sans"));
        assert!(ass.contains("\\fad(300,300)"));
        assert_eq!(parse_ass(&ass).len(), 1);
    }

    #[test]
    fn parses_advanced_ass_strips_spoken_tags_detects_duplicates_and_preserves_styles() {
        let ass = "\u{feff}[Script Info]\r\nScriptType: v4.00+\r\nPlayResX: 1080\r\nPlayResY: 1920\r\n\r\n[V4+ Styles]\r\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\r\nStyle: Hero,Noto Sans,64,&H00FFFFFF,&H0049FFD5,&H00171717,&H80000000,-1,0,0,0,100,100,0,0,1,4,2,2,40,40,120,1\r\nStyle: Glow,NonExistentFontXYZ,64,&H0000FFFF,&H0049FFD5,&H00171717,&H80000000,-1,0,0,0,100,100,0,0,1,4,2,2,40,40,120,1\r\n\r\n[Events]\r\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\r\nDialogue: 0,0:00:00.00,0:00:03.00,Hero,Narrator,0,0,0,,{\\pos(540,1500)\\fad(200,200)\\kf50}Chào {\\kf50}mừng\\Nbạn {\\c&H00FFFF&}đến!\r\nDialogue: 1,0:00:00.00,0:00:03.00,Hero,Dup,0,0,0,,Chào mừng bạn đến!\r\nDialogue: 2,0:00:00.50,0:00:02.00,Glow,Shape,0,0,0,,{\\p1}m 0 0 l 100 0 100 100 0 100{\\p0}\r\n";

        let rep = parse_subtitle_content(ass.as_bytes(), Some("wrong.txt")).unwrap();
        assert_eq!(rep.format, "ass");
        assert_eq!(rep.encoding, "utf-8-bom");
        assert_eq!(rep.event_count, 3);
        assert_eq!(rep.duplicate_layer_count, 1);
        assert_eq!(rep.drawing_count, 1);
        assert_eq!(rep.karaoke_count, 1);
        assert_eq!(rep.cues[0].spoken_text.as_deref(), Some("Chào mừng bạn đến!"));
        assert!(!rep.cues[0].spoken_text.as_deref().unwrap().contains("\\pos"));
        assert!(!rep.cues[0].spoken_text.as_deref().unwrap().contains("\\kf"));
        assert!(rep.cues[0].raw_ass_text.as_deref().unwrap().contains("\\pos(540,1500)"));

        let exported = export_ass(&rep.cues, rep.ass_meta.as_ref(), 1080, 1920, false);
        assert!(exported.contains("PlayResX: 1080"));
        assert!(exported.contains("Style: Hero,Noto Sans,64"));
        assert!(exported.contains("\\pos(540,1500)\\fad(200,200)\\kf50"));
        assert!(exported.contains("{\\p1}m 0 0 l 100 0 100 100 0 100{\\p0}"));

        // Compile timeline preserves original ASS verbatim
        let mut tl = NleTimeline::default_for_resolution(1080, 1920, RationalFps::default(), "9:16");
        let mut sub = NleClip::new_basic("s1".into(), "ASS".into(), ClipKind::Subtitle, None, 0, 4_000_000);
        sub.subtitles = rep.cues;
        sub.ass_meta = rep.ass_meta;
        tl.tracks[0].clips.push(sub);
        let compiled = compile_timeline_ass(&tl, true).unwrap();
        assert!(compiled.contains("Style: Hero,Noto Sans,64"));
        assert!(compiled.contains("\\pos(540,1500)"));
    }

    #[test]
    fn rejects_empty_and_malformed_subtitles_with_clear_errors() {
        assert!(parse_subtitle_content(b"", Some("a.srt")).is_err());
        assert!(parse_subtitle_text("1\n00:00:99,000 --> bad\nBroken", Some("a.srt")).is_err());
        assert!(parse_subtitle_content(&[0xFF, 0xFE, 0x00], Some("bad.srt")).is_err());
    }
}
