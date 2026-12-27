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
    fn detect_cli() -> Option<PathBuf> {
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

    fn find_entry_tsx(project_dir: &Path) -> Option<PathBuf> {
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
                    Duration::from_secs(30),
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
        let q = if quality == "final" { "high" } else { "draft" };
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
