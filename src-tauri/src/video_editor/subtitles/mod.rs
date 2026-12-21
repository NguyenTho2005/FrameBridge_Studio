use crate::video_editor::types::{ClipKind, NleTimeline, SubtitleCue, TextStyle, TimeUs};
use std::fmt::Write;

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
    let (secs_s, frac_s) = s_part.split_once('.').unwrap_or((s_part, "0"));
    let secs = secs_s.parse::<i64>().ok()?;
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

pub fn parse_srt(input: &str) -> Vec<SubtitleCue> {
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    let mut cues = Vec::new();
    for block in normalized.split("\n\n") {
        let lines: Vec<&str> = block.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        if lines.len() < 2 {
            continue;
        }
        let arrow_idx = lines.iter().position(|l| l.contains("-->"));
        let Some(idx) = arrow_idx else { continue };
        let Some((a, b)) = lines[idx].split_once("-->") else { continue };
        let b_clean = b.split_whitespace().next().unwrap_or(b);
        let (Some(start_us), Some(end_us)) = (parse_timestamp_us(a), parse_timestamp_us(b_clean)) else {
            continue;
        };
        let text = lines[idx + 1..].join("\n");
        if text.is_empty() {
            continue;
        }
        cues.push(SubtitleCue {
            id: uuid::Uuid::new_v4().to_string(),
            start_us,
            end_us: end_us.max(start_us + 100_000),
            text,
            speaker: None,
            words: Vec::new(),
        });
    }
    cues
}

pub fn parse_vtt(input: &str) -> Vec<SubtitleCue> {
    let stripped = input.strip_prefix('\u{feff}').unwrap_or(input);
    let body = stripped
        .lines()
        .skip_while(|l| l.trim().is_empty() || l.trim().starts_with("WEBVTT") || l.trim().starts_with("NOTE"))
        .collect::<Vec<_>>()
        .join("\n");
    parse_srt(&body)
}

pub fn parse_ass(input: &str) -> Vec<SubtitleCue> {
    let mut cues = Vec::new();
    for line in input.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("Dialogue:") else { continue };
        let parts: Vec<&str> = rest.splitn(10, ',').collect();
        if parts.len() < 10 {
            continue;
        }
        let (Some(start_us), Some(end_us)) = (parse_timestamp_us(parts[1]), parse_timestamp_us(parts[2])) else {
            continue;
        };
        // Strip inline ASS override tags `{...}` for plain cue editing while preserving Vietnamese UTF-8
        let mut clean = String::new();
        let mut in_brace = false;
        for ch in parts[9].chars() {
            match ch {
                '{' => in_brace = true,
                '}' => in_brace = false,
                _ if !in_brace => clean.push(ch),
                _ => {}
            }
        }
        let text = clean.replace("\\N", "\n").replace("\\n", "\n").trim().to_string();
        if !text.is_empty() {
            cues.push(SubtitleCue {
                id: uuid::Uuid::new_v4().to_string(),
                start_us,
                end_us: end_us.max(start_us + 100_000),
                text,
                speaker: (!parts[4].trim().is_empty()).then(|| parts[4].trim().to_string()),
                words: Vec::new(),
            });
        }
    }
    cues
}

pub fn export_srt(cues: &[SubtitleCue]) -> String {
    let mut out = String::new();
    for (i, cue) in cues.iter().enumerate() {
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
/// Ensures Vietnamese UTF-8 diacritics render crisply via Noto Sans / DejaVu fallback.
pub fn compile_timeline_ass(timeline: &NleTimeline, burn_subtitles: bool) -> Option<String> {
    let mut styles = String::new();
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
                    "Style: {style_name},{font},{:.1},{primary},&H0000FFFF,{outline},{back},{bold},0,0,0,100,100,{:.1},0,{border_style},{:.1},{:.1},{align},36,36,{margin_v},1",
                    ts.font_size, ts.letter_spacing, ts.stroke_width.max(1.5), ts.shadow_blur.clamp(0.0, 4.0)
                );

                for cue in &clip.subtitles {
                    let abs_start = clip.start_us + cue.start_us;
                    let abs_end = clip.start_us + cue.end_us;
                    if abs_end <= abs_start {
                        continue;
                    }
                    let txt = if !cue.words.is_empty() && ts.animation_preset == "karaoke" {
                        let mut k = String::new();
                        for w in &cue.words {
                            let dur_cs = ((w.end_us - w.start_us).max(10_000) / 10_000) as i64;
                            let _ = write!(k, "{{\\k{dur_cs}}}{} ", escape_ass_text(&w.text));
                        }
                        k.trim().to_string()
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

    Some(format!(
        "[Script Info]\nScriptType: v4.00+\nWrapStyle: 0\nPlayResX: {}\nPlayResY: {}\nScaledBorderAndShadow: yes\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n{styles}\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n{events}",
        timeline.width, timeline.height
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
}
