use super::{
    find_latest_rendered_video, validation_details, CompositionInfo, EngineStatus,
    ValidationReport, VideoEngineAdapter,
};
use crate::agents::discovery::{probe_version, run_quick_in};
use crate::engines::media_probe::probe_media;
use crate::error::{AppError, AppResult};
use crate::paths::resolve_executable;
use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

pub struct RaeaAdapter;

impl RaeaAdapter {
    pub(crate) fn detect_cli() -> Option<PathBuf> {
        if let Some(p) = resolve_executable("raea") {
            return Some(p);
        }
        if let Some(home) = dirs::home_dir() {
            let mut rels = vec![".local/bin/raea", ".raea/bin/raea"];
            if cfg!(windows) {
                rels.extend([
                    r".local\bin\raea.exe",
                    r".raea\bin\raea.exe",
                    r".local\bin\raea.cmd",
                ]);
            }
            for rel in rels {
                let cand = home.join(rel);
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
        None
    }

    pub(crate) fn find_entry_tsx(project_dir: &Path) -> Option<PathBuf> {
        for rel in [
            "compositions/main.tsx",
            "compositions/index.tsx",
            "src/index.tsx",
            "main.tsx",
            "index.tsx",
        ] {
            let p = project_dir.join(rel);
            if p.is_file() {
                return Some(p);
            }
        }
        if let Ok(entries) = fs::read_dir(project_dir.join("compositions")) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) == Some("tsx") {
                    return Some(p);
                }
            }
        }
        None
    }
}

impl VideoEngineAdapter for RaeaAdapter {
    fn id(&self) -> &str {
        "raea"
    }

    fn display_name(&self) -> &str {
        "RAEA"
    }

    fn detect(&self) -> EngineStatus {
        let cli = Self::detect_cli();
        let version = cli.as_deref().and_then(probe_version);
        let notes = if cli.is_some() {
            "RAEA CLI detected. Uses headless `raea check` and `raea render` without launching the external RAEA app.".into()
        } else {
            "RAEA CLI not detected in enriched PATH or ~/.local/bin/raea.".into()
        };

        let cli_installed = cli.is_some();
        let ffmpeg = resolve_executable("ffmpeg");
        EngineStatus {
            id: self.id().into(),
            display_name: self.display_name().into(),
            installed: cli_installed,
            cli_path: cli.map(|p| p.to_string_lossy().into_owned()),
            version,
            studio_gui_path: None,
            notes,
            platform_supported: true,
            platform_status: if cli_installed {
                "ready".into()
            } else {
                "missing_runtime".into()
            },
            supported_platforms: vec!["linux".into(), "windows".into(), "macos".into()],
            managed_size_bytes: None,
            license: Some("See RAEA distribution terms".into()),
            dependencies: vec![super::EngineDependency {
                name: "FFmpeg".into(),
                installed: ffmpeg.is_some(),
                path: ffmpeg.map(|p| p.to_string_lossy().into_owned()),
            }],
        }
    }

    fn init_project(&self, project_dir: &Path, template_id: &str) -> AppResult<()> {
        for sub in ["compositions", "components", "assets", "artifacts", "out"] {
            fs::create_dir_all(project_dir.join(sub))?;
        }

        let (width, height, frames) = match template_id {
            "mech-pixel-short" | "vertical-short-raea" => (1080, 1920, 180),
            _ => (1920, 1080, 150),
        };

        let brief_path = project_dir.join("brief.ts");
        if !brief_path.exists() {
            fs::write(
                &brief_path,
                r#"export default {
  title: "FrameBridge RAEA Project",
  mode: "explain",
  believe: "Code-driven video compositions render predictably.",
  deliverables: [{ name: "main", composition: "compositions/main.tsx" }],
};
"#,
            )?;
        }

        let comp_path = project_dir.join("compositions/main.tsx");
        if !comp_path.exists() {
            let tsx = format!(
                r##"import {{ AbsoluteFill, Composition, Sequence, interpolate, registerRoot, useCurrentFrame }} from "raea";

function IntroCard() {{
  const f = useCurrentFrame();
  const opacity = interpolate(f, [0, 15], [0, 1], {{ extrapolateLeft: "clamp", extrapolateRight: "clamp" }});
  return (
    <AbsoluteFill style={{{{ background: "#090d16", color: "#f8fafc", justifyContent: "center", alignItems: "center", fontSize: 72, fontFamily: '"Noto Sans", sans-serif' }}}}>
      <span style={{{{ opacity }}}}>FrameBridge RAEA</span>
    </AbsoluteFill>
  );
}}

registerRoot(() => (
  <Composition
    id="main"
    width={{{width}}}
    height={{{height}}}
    fps={{30}}
    durationInFrames={{{frames}}}
    component={{() => (
      <Sequence from={{0}} durationInFrames={{{frames}}}>
        <IntroCard />
      </Sequence>
    )}}
  />
));
"##
            );
            fs::write(&comp_path, tsx)?;
        }
        Ok(())
    }

    fn inspect_composition(&self, project_dir: &Path) -> AppResult<CompositionInfo> {
        let entry = Self::find_entry_tsx(project_dir);
        let mut width = 1920u32;
        let mut height = 1080u32;
        let mut fps = 30.0f64;
        let mut frames = 150.0f64;
        let mut comp_id = "main".to_string();

        if let Some(ref p) = entry {
            if let Ok(raw) = fs::read_to_string(p) {
                if let Some(tag) = composition_tag(&raw) {
                    comp_id = extract_jsx_str(tag, "id").unwrap_or(comp_id);
                    width = composition_number(&raw, tag, "width")
                        .map(|v| v as u32)
                        .unwrap_or(width);
                    height = composition_number(&raw, tag, "height")
                        .map(|v| v as u32)
                        .unwrap_or(height);
                    fps = composition_number(&raw, tag, "fps").unwrap_or(fps).max(1.0);
                    frames = composition_number(&raw, tag, "durationInFrames")
                        .unwrap_or(frames)
                        .max(1.0);
                }
            }
        }

        let mut duration_secs = frames / fps.max(1.0);
        let latest_output = find_latest_rendered_video(project_dir);
        if let Some(ref out_p) = latest_output {
            if let Ok(meta) = probe_media(out_p) {
                if meta.duration_secs > 0.0 {
                    duration_secs = meta.duration_secs;
                }
                if let (Some(w), Some(h)) = (meta.width, meta.height) {
                    width = w;
                    height = h;
                }
                if let Some(f) = meta.fps {
                    fps = f;
                }
            }
        }

        Ok(CompositionInfo {
            engine_id: self.id().into(),
            entry_file: entry.map(|p| p.to_string_lossy().into_owned()),
            composition_id: comp_id,
            width,
            height,
            fps,
            duration_secs,
            live_preview_url: None,
            latest_output_path: latest_output.map(|p| p.to_string_lossy().into_owned()),
        })
    }

    fn validate_project(&self, project_dir: &Path) -> AppResult<ValidationReport> {
        let mut checks = Vec::new();
        let mut errors = Vec::new();

        if let Some(entry) = Self::find_entry_tsx(project_dir) {
            checks.push(format!("Found RAEA composition: {}", entry.display()));
            if let Some(bin) = Self::detect_cli() {
                match run_quick_in(
                    &bin,
                    &["check", entry.to_string_lossy().as_ref(), "--no-render"],
                    Some(project_dir),
                    Duration::from_secs(150),
                ) {
                    Some(result) if result.success => checks.push("RAEA check passed.".into()),
                    Some(result) => errors.push(format!(
                        "RAEA check failed: {}",
                        validation_details(&result)
                    )),
                    None => errors.push("RAEA check failed to start or timed out.".into()),
                }
            } else {
                errors.push("RAEA CLI not found in PATH.".into());
            }
        } else {
            errors.push("No `.tsx` composition entry found under `compositions/` or root.".into());
        }

        Ok(ValidationReport {
            valid: errors.is_empty(),
            checks,
            errors,
            warnings: Vec::new(),
        })
    }

    fn build_render_command(
        &self,
        project_dir: &Path,
        quality: &str,
        output_path: &Path,
    ) -> AppResult<(PathBuf, Vec<String>)> {
        let bin = Self::detect_cli().ok_or_else(|| {
            AppError::Unavailable(
                "RAEA CLI executable not found in PATH or ~/.local/bin/raea".into(),
            )
        })?;
        let entry = Self::find_entry_tsx(project_dir)
            .ok_or_else(|| AppError::Validation("No RAEA `.tsx` entry composition found".into()))?;
        let manifest_path = output_path.with_file_name("render.json");
        let q = if quality == "final" { "master" } else { "draft" };
        let args = vec![
            "render".to_string(),
            entry.to_string_lossy().into_owned(),
            "-o".to_string(),
            output_path.to_string_lossy().into_owned(),
            "--quality".to_string(),
            q.to_string(),
            "--manifest".to_string(),
            manifest_path.to_string_lossy().into_owned(),
        ];
        Ok((bin, args))
    }
}

pub(crate) fn extract_png_frame_index(path: &Path) -> Option<u64> {
    let stem = path.file_stem()?.to_str()?;
    let digits: String = stem
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse::<u64>().ok()
    }
}

/// Chunked PNG + x264 CRF 8 fallback for RAEA Final exports when Master encoding
/// fails solely due to dark-region compression blocks.
pub(crate) async fn raea_x264_fallback_render(
    project_dir: &Path,
    staged_output: &Path,
    final_output: &Path,
    cancel_rx: &mut tokio::sync::watch::Receiver<bool>,
    mut emit_log: impl FnMut(String),
) -> AppResult<PathBuf> {
    let bin = RaeaAdapter::detect_cli()
        .ok_or_else(|| AppError::Unavailable("RAEA CLI not found".into()))?;
    let entry = RaeaAdapter::find_entry_tsx(project_dir)
        .ok_or_else(|| AppError::Validation("No RAEA entry composition found".into()))?;
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("FFmpeg not found for x264 fallback".into()))?;

    let comp = RaeaAdapter.inspect_composition(project_dir)?;
    let probed = probe_media(staged_output).ok();
    let fps = probed
        .as_ref()
        .and_then(|m| m.fps)
        .filter(|f| f.is_finite() && *f > 0.0)
        .unwrap_or(comp.fps.max(1.0));
    let duration_secs = probed
        .as_ref()
        .map(|m| m.duration_secs)
        .filter(|d| d.is_finite() && *d > 0.0)
        .unwrap_or(comp.duration_secs.max(1.0 / fps));
    let total_frames = (duration_secs * fps).round().max(1.0) as u64;

    let staging_dir = staged_output
        .parent()
        .ok_or_else(|| AppError::Internal("Missing render staging dir".into()))?;
    let work_dir = staging_dir.join("x264_fallback");
    let frames_dir = work_dir.join("frames");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&frames_dir)?;

    emit_log(format!(
        "[raea] Dark-region compression blocks detected; retrying via chunked PNG + x264 CRF 8 ({total_frames} frames @ {fps:.3} fps)"
    ));

    // Extract audio track if present (non-fatal if composition is silent).
    let audio_wav = work_dir.join("audio.wav");
    let mut audio_cmd = tokio::process::Command::new(&bin);
    audio_cmd
        .args(["render"])
        .arg(&entry)
        .args(["-o"])
        .arg(&audio_wav)
        .current_dir(project_dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    crate::platform::configure_process_group_tokio(&mut audio_cmd);
    let has_audio = audio_cmd
        .status()
        .await
        .is_ok_and(|s| s.success() && audio_wav.is_file() && fs::metadata(&audio_wav).is_ok_and(|m| m.len() > 100));

    let chunk_size: u64 = 250;
    let mut seq_idx: u64 = 0;
    let mut start: u64 = 0;
    while start < total_frames {
        if *cancel_rx.borrow() {
            let _ = fs::remove_dir_all(&work_dir);
            return Err(AppError::Process("Render cancelled by user".into()));
        }
        let end = (start + chunk_size).min(total_frames);
        let at_list = (start..end)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let chunk_dir = work_dir.join(format!("chunk_{start}_{end}"));
        fs::create_dir_all(&chunk_dir)?;
        let mut cmd = tokio::process::Command::new(&bin);
        cmd.args(["render"])
            .arg(&entry)
            .args(["--at", &at_list, "-o"])
            .arg(&chunk_dir)
            .current_dir(project_dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped());
        crate::platform::configure_process_group_tokio(&mut cmd);
        let mut child = cmd.spawn()?;
        let pid = child.id();
        let stderr_pipe = child.stderr.take();
        let mut cancel_wait = cancel_rx.clone();
        let status = tokio::select! {
            _ = async {
                loop {
                    if *cancel_wait.borrow_and_update() {
                        break;
                    }
                    if cancel_wait.changed().await.is_err() {
                        std::future::pending::<()>().await;
                    }
                }
            } => {
                if let Some(p) = pid { crate::agents::runner::kill_process_group(p); }
                let _ = child.kill().await;
                let _ = child.wait().await;
                let _ = fs::remove_dir_all(&work_dir);
                return Err(AppError::Process("Render cancelled by user".into()));
            }
            res = child.wait() => res?,
        };
        if !status.success() {
            let mut err_buf = Vec::new();
            if let Some(mut s) = stderr_pipe {
                use tokio::io::AsyncReadExt;
                let _ = s.read_to_end(&mut err_buf).await;
            }
            let err_tail = String::from_utf8_lossy(&err_buf);
            let _ = fs::remove_dir_all(&work_dir);
            return Err(AppError::Process(format!(
                "x264 fallback PNG chunk {start}..{end} failed: {}",
                err_tail.lines().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" ")
            )));
        }
        let mut pngs: Vec<(u64, PathBuf)> = fs::read_dir(&chunk_dir)?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("png")))
            .filter_map(|p| extract_png_frame_index(&p).map(|idx| (idx, p)))
            .collect();
        pngs.sort_by_key(|(idx, _)| *idx);
        if pngs.is_empty() {
            let _ = fs::remove_dir_all(&work_dir);
            return Err(AppError::Process(format!("x264 fallback chunk {start}..{end} produced no PNG frames")));
        }
        for (_, src) in pngs {
            let dst = frames_dir.join(format!("frame_{seq_idx:06}.png"));
            fs::rename(&src, &dst)?;
            seq_idx += 1;
        }
        let _ = fs::remove_dir_all(&chunk_dir);
        emit_log(format!("[raea] x264 chunk frames {end}/{total_frames}"));
        start = end;
    }

    let x264_out = work_dir.join("video_x264.mp4");
    let mut ff = tokio::process::Command::new(ffmpeg);
    ff.args(["-y", "-v", "error", "-framerate"])
        .arg(format!("{fps:.6}"))
        .args(["-i"])
        .arg(frames_dir.join("frame_%06d.png"));
    if has_audio {
        ff.args(["-i"]).arg(&audio_wav);
    }
    ff.args([
        "-c:v", "libx264",
        "-crf", "8",
        "-preset", "slow",
        "-pix_fmt", "yuv420p",
    ]);
    if has_audio {
        ff.args(["-c:a", "aac", "-b:a", "192k", "-shortest"]);
    }
    ff.args(["-movflags", "+faststart"]).arg(&x264_out);
    let ff_status = ff.status().await?;
    if !ff_status.success() {
        let _ = fs::remove_dir_all(&work_dir);
        return Err(AppError::Process("FFmpeg x264 CRF 8 encode failed".into()));
    }
    let meta = probe_media(&x264_out)?;
    if meta.video_codec.is_none() || !meta.duration_secs.is_finite() || meta.duration_secs <= 0.0 {
        let _ = fs::remove_dir_all(&work_dir);
        return Err(AppError::Validation("x264 fallback MP4 has no playable video stream".into()));
    }
    fs::rename(&x264_out, final_output)?;
    let _ = fs::remove_dir_all(&work_dir);
    Ok(final_output.to_path_buf())
}

pub(crate) fn composition_tag(source: &str) -> Option<&str> {
    static COMPOSITION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"<Composition\b[^>]*>").unwrap());
    COMPOSITION.find(source).map(|tag| tag.as_str())
}

pub(crate) fn composition_number(source: &str, tag: &str, prop: &str) -> Option<f64> {
    let pattern = format!(r#"\b{prop}\s*=\s*\{{\s*([0-9]+(?:\.[0-9]+)?|[A-Za-z_$][\w$]*)\s*\}}"#);
    let regex = Regex::new(&pattern).ok()?;
    let value = regex.captures(tag)?.get(1)?.as_str();
    if let Ok(number) = value.parse() {
        return Some(number);
    }
    let declaration = format!(
        r"(?m)\bconst\s+{}\s*=\s*([0-9]+(?:\.[0-9]+)?)\s*;",
        regex::escape(value)
    );
    Regex::new(&declaration)
        .ok()?
        .captures(source)?
        .get(1)?
        .as_str()
        .parse()
        .ok()
}

fn extract_jsx_str(src: &str, prop: &str) -> Option<String> {
    let pattern = format!(r#"{prop}\s*=\s*["']([^"']+)["']"#);
    let re = Regex::new(&pattern).ok()?;
    re.captures(src)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_registered_composition_properties_from_constants() {
        let source = r#"
            const W = 1920;
            const FRAMES = 300;
            const scene = <Sequence durationInFrames={86} />;
            registerRoot(() => <Composition width={ W } durationInFrames={FRAMES} />);
        "#;
        let tag = composition_tag(source).unwrap();
        assert_eq!(composition_number(source, tag, "width"), Some(1920.0));
        assert_eq!(
            composition_number(source, tag, "durationInFrames"),
            Some(300.0)
        );
        assert_eq!(composition_number(source, tag, "fps"), None);
    }

    #[test]
    fn starter_template_uses_noto_sans_instead_of_inter() {
        let tmp = std::env::temp_dir().join(format!("fb_raea_font_{}", uuid::Uuid::new_v4()));
        RaeaAdapter.init_project(&tmp, "blank-raea").unwrap();
        let src = fs::read_to_string(tmp.join("compositions/main.tsx")).unwrap();
        assert!(src.contains("Noto Sans"), "expected explicit Noto Sans fontFamily");
        assert!(!src.contains("Inter"), "must not reference missing Inter font");
        let _ = fs::remove_dir_all(&tmp);
    }
}
