//! FrameBridge's small, declarative Remotion project format. Inspection never evaluates TSX.
use super::{
    find_latest_rendered_video, CompositionInfo, EngineStatus, ValidationReport, VideoEngineAdapter,
};
use crate::error::{AppError, AppResult};
use crate::paths::resolve_executable;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const VERSION: &str = "4.0.551";
pub const BROWSER_ENV: &str = "FRAMEBRIDGE_REMOTION_BROWSER";
pub struct RemotionAdapter {
    pub runtime: PathBuf,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Spec {
    id: String,
    width: u32,
    height: u32,
    fps: u32,
    duration_in_frames: u32,
    background: String,
}
const ENTRY: &str = r#"import React from 'react';
import {AbsoluteFill, Composition, interpolate, registerRoot, useCurrentFrame, useVideoConfig} from 'remotion';
import spec from './composition.json';

function Title() {
  const frame = useCurrentFrame();
  const {fps, width} = useVideoConfig();
  const reveal = interpolate(frame, [0, fps * 0.6], [0, 1], {extrapolateRight: 'clamp'});
  return <div style={{opacity: reveal, transform: `translateY(${(1 - reveal) * 40}px)`,
    font: `700 ${width * 0.08}px sans-serif`, color: '#F4F3EE'}}>FrameBridge</div>;
}
function Scene() {
  return <AbsoluteFill style={{backgroundColor: spec.background, alignItems: 'center', justifyContent: 'center'}}>
    <Title />
  </AbsoluteFill>;
}
const Root = () => <Composition id={spec.id} component={Scene} width={spec.width}
  height={spec.height} fps={spec.fps} durationInFrames={spec.durationInFrames} />;
registerRoot(Root);
"#;

pub fn browser() -> Option<PathBuf> {
    std::env::var(BROWSER_ENV)
        .ok()
        .filter(|s| Path::new(s).is_absolute())
        .and_then(|s| resolve_executable(&s))
        .or_else(|| {
            ["chromium", "google-chrome", "chrome", "msedge", "chrome-headless-shell"]
                .into_iter()
                .find_map(resolve_executable)
        })
        .or_else(|| {
            #[cfg(target_os = "macos")]
            {
                for p in [
                    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
                    "/Applications/Chromium.app/Contents/MacOS/Chromium",
                ] {
                    let cand = PathBuf::from(p);
                    if cand.is_file() {
                        return Some(cand);
                    }
                }
            }
            #[cfg(windows)]
            {
                for env in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
                    if let Some(root) = std::env::var_os(env).map(PathBuf::from) {
                        for rel in [
                            r"Google\Chrome\Application\chrome.exe",
                            r"Microsoft\Edge\Application\msedge.exe",
                            r"Chromium\Application\chrome.exe",
                        ] {
                            let cand = root.join(rel);
                            if cand.is_file() {
                                return Some(cand);
                            }
                        }
                    }
                }
            }
            let dir = dirs::config_dir()?.join("HyperFrames/cli-browser");
            let mut paths = fs::read_dir(dir)
                .ok()?
                .flatten()
                .flat_map(|entry| {
                    let base = entry.path();
                    vec![
                        base.join("chrome-headless-shell-linux64/chrome-headless-shell"),
                        base.join("chrome-headless-shell-win64/chrome-headless-shell.exe"),
                        base.join("chrome-headless-shell-mac-arm64/chrome-headless-shell"),
                        base.join("chrome-headless-shell-mac-x64/chrome-headless-shell"),
                    ]
                })
                .collect::<Vec<_>>();
            paths.sort();
            paths.into_iter().rev().find(|p| p.is_file())
        })
}

fn spec(root: &Path) -> AppResult<Spec> {
    for name in ["src/index.tsx", "src/composition.json"] {
        let p = root.join(name);
        if !p.is_file()
            || !p.canonicalize()?.starts_with(root.canonicalize()?)
            || p.metadata()?.len() > 1024 * 1024
        {
            return Err(AppError::Validation(format!(
                "Missing, external or oversized Remotion file: {name}"
            )));
        }
    }
    let v: Spec = serde_json::from_slice(&fs::read(root.join("src/composition.json"))?)?;
    if v.id.is_empty()
        || v.id.len() > 96
        || !v.id.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !v.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        || [v.width, v.height]
            .iter()
            .any(|n| !(2..=8192).contains(n) || n % 2 != 0)
        || !(1..=120).contains(&v.fps)
        || v.duration_in_frames == 0
    {
        return Err(AppError::Validation(
            "Invalid Remotion id, dimensions, FPS or duration".into(),
        ));
    }
    Ok(v)
}
fn stage_source(
    src: &Path,
    dst: &Path,
    depth: usize,
    count: &mut usize,
    total: &mut u64,
) -> AppResult<()> {
    if depth > 16 || src.is_symlink() {
        return Err(AppError::InvalidPath("Invalid Remotion source tree".into()));
    }
    fs::create_dir(dst)?;
    for item in fs::read_dir(src)? {
        let item = item?;
        *count += 1;
        let kind = item.file_type()?;
        if *count > 1024 || kind.is_symlink() {
            return Err(AppError::InvalidPath(
                "Too many entries or linked Remotion source".into(),
            ));
        }
        let target = dst.join(item.file_name());
        if kind.is_dir() {
            stage_source(&item.path(), &target, depth + 1, count, total)?;
        } else if kind.is_file()
            && matches!(
                item.path().extension().and_then(|x| x.to_str()),
                Some("ts" | "tsx" | "js" | "jsx" | "css" | "json")
            )
        {
            *total = total.saturating_add(item.metadata()?.len());
            if *total > 16 * 1024 * 1024 {
                return Err(AppError::Validation(
                    "Remotion source exceeds 16 MiB. Store media in assets/".into(),
                ));
            }
            fs::copy(item.path(), target)?;
        }
    }
    Ok(())
}

impl RemotionAdapter {
    pub fn cli(&self) -> Option<PathBuf> {
        let bin_name = if cfg!(windows) {
            "remotion.cmd"
        } else {
            "remotion"
        };
        let cli = self.runtime.join("node_modules/.bin").join(bin_name);
        resolve_executable(cli.to_str()?).or_else(|| resolve_executable("remotion"))
    }
    fn ready(&self) -> AppResult<(PathBuf, PathBuf)> {
        let cli = self
            .cli()
            .ok_or_else(|| AppError::Unavailable("Remotion CLI missing".into()))?;
        if resolve_executable("node").is_none() {
            return Err(AppError::Unavailable("Node.js missing".into()));
        }
        let chrome = browser().ok_or_else(|| AppError::Unavailable("Chromium missing".into()))?;
        Ok((cli, chrome))
    }
}
impl VideoEngineAdapter for RemotionAdapter {
    fn id(&self) -> &str {
        "remotion"
    }
    fn display_name(&self) -> &str {
        "Remotion"
    }
    fn detect(&self) -> EngineStatus {
        let cli = self.cli();
        let version = cli.as_ref().and_then(|path| {
            let manifest = path.canonicalize().ok()?.parent()?.join("package.json");
            let v: serde_json::Value = serde_json::from_slice(&fs::read(manifest).ok()?).ok()?;
            v["version"].as_str().map(String::from)
        });
        let ready = self.ready();
        let installed = ready.is_ok() && version.is_some();
        let node = resolve_executable("node");
        let npm = resolve_executable("npm");
        let chrome = browser();
        let managed_size_bytes = if self.runtime.is_dir() && !self.runtime.is_symlink() {
            Some(crate::audio_studio::storage::dir_size_bytes(&self.runtime))
        } else {
            None
        };
        let platform_status = if installed {
            "ready"
        } else if node.is_some() && npm.is_some() && chrome.is_some() {
            "installable"
        } else {
            "missing_runtime"
        };
        EngineStatus {
            id: self.id().into(),
            display_name: self.display_name().into(),
            installed,
            cli_path: cli.map(|p| p.display().to_string()),
            version,
            studio_gui_path: None,
            notes: ready.err().map(|e| e.to_string()).unwrap_or_else(|| {
                "React / TSX · Node.js + Chromium · src/composition.json".into()
            }),
            platform_supported: true,
            platform_status: platform_status.into(),
            supported_platforms: vec!["linux".into(), "windows".into(), "macos".into()],
            managed_size_bytes,
            license: Some("Remotion License (commercial terms apply: remotion.dev/docs/license)".into()),
            dependencies: vec![
                super::EngineDependency {
                    name: "Node.js".into(),
                    installed: node.is_some(),
                    path: node.map(|p| p.to_string_lossy().into_owned()),
                },
                super::EngineDependency {
                    name: "npm".into(),
                    installed: npm.is_some(),
                    path: npm.map(|p| p.to_string_lossy().into_owned()),
                },
                super::EngineDependency {
                    name: "Chromium".into(),
                    installed: chrome.is_some(),
                    path: chrome.map(|p| p.to_string_lossy().into_owned()),
                },
            ],
        }
    }
    fn init_project(&self, root: &Path, template: &str) -> AppResult<()> {
        let (width, height) = match template {
            "blank-remotion" => (1920, 1080),
            "vertical-short-remotion" => (1080, 1920),
            "square-remotion" => (1080, 1080),
            _ => return Err(AppError::Validation("Unknown Remotion template".into())),
        };
        let v = Spec {
            id: "Main".into(),
            width,
            height,
            fps: 30,
            duration_in_frames: 150,
            background: "#19191F".into(),
        };
        fs::create_dir(root.join("src"))?;
        fs::create_dir_all(root.join("assets"))?;
        fs::write(
            root.join("src/composition.json"),
            serde_json::to_vec_pretty(&v)?,
        )?;
        fs::write(root.join("src/index.tsx"), ENTRY)?;
        Ok(())
    }
    fn inspect_composition(&self, root: &Path) -> AppResult<CompositionInfo> {
        let v = spec(root)?;
        Ok(CompositionInfo {
            engine_id: self.id().into(),
            entry_file: Some(root.join("src/index.tsx").display().to_string()),
            composition_id: v.id,
            width: v.width,
            height: v.height,
            fps: v.fps as f64,
            duration_secs: v.duration_in_frames as f64 / v.fps as f64,
            live_preview_url: None,
            latest_output_path: find_latest_rendered_video(root).map(|p| p.display().to_string()),
        })
    }
    fn validate_project(&self, root: &Path) -> AppResult<ValidationReport> {
        let mut errors = vec![];
        if let Err(err) = spec(root) {
            errors.push(err.to_string());
        }
        if let Err(err) = self.ready() {
            errors.push(err.to_string());
        }
        Ok(ValidationReport {
            valid: errors.is_empty(),
            checks: vec!["Remotion entry, metadata and runtime prerequisites".into()],
            errors,
            warnings: vec![
                "Static preflight only. Render a draft to verify the React composition.".into(),
            ],
        })
    }
    fn build_render_command(
        &self,
        root: &Path,
        quality: &str,
        output: &Path,
    ) -> AppResult<(PathBuf, Vec<String>)> {
        let v = spec(root)?;
        let (cli, chrome) = self.ready()?;
        let stage = output
            .parent()
            .ok_or_else(|| AppError::InvalidPath("Missing staging directory".into()))?;
        let modules = cli
            .canonicalize()?
            .ancestors()
            .find(|p| p.file_name().is_some_and(|n| n == "node_modules"))
            .map(Path::to_path_buf)
            .ok_or_else(|| AppError::Unavailable("Cannot locate Remotion modules".into()))?;
        crate::platform::link_or_copy_dir(&modules, &stage.join("node_modules"))?;
        let src = root.join("src");
        let target = stage.join("src");
        stage_source(&src, &target, 0, &mut 0, &mut 0)?;
        let assets = root.join("assets").canonicalize()?;
        if !assets.starts_with(root.canonicalize()?) {
            return Err(AppError::InvalidPath("External assets".into()));
        }
        let mut args = vec![
            "render".into(),
            target.join("index.tsx").display().to_string(),
            v.id,
            output.display().to_string(),
            format!("--browser-executable={}", chrome.display()),
            format!("--public-dir={}", assets.display()),
            "--concurrency=1".into(),
            // Each render stages a new entry path. Avoid retaining a Webpack cache per project.
            "--bundle-cache=false".into(),
        ];
        if quality == "draft" {
            args.push("--scale=0.5".into());
        }
        Ok((cli, args))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn templates_and_bounds() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let adapter = RemotionAdapter {
            runtime: root.clone(),
        };
        for (name, size) in [
            ("blank", (1920, 1080)),
            ("square", (1080, 1080)),
            ("vertical-short", (1080, 1920)),
        ] {
            let dir = root.join(name);
            fs::create_dir_all(&dir).unwrap();
            adapter
                .init_project(&dir, &format!("{name}-remotion"))
                .unwrap();
            let info = adapter.inspect_composition(&dir).unwrap();
            assert_eq!((info.width, info.height), size);
            assert_eq!(info.duration_secs, 5.);
            let file = dir.join("src/composition.json");
            fs::write(
                &file,
                fs::read_to_string(&file)
                    .unwrap()
                    .replace("Main", "--invalid"),
            )
            .unwrap();
            assert!(adapter.inspect_composition(&dir).is_err());
        }
        fs::remove_dir_all(root).unwrap();
    }
}
