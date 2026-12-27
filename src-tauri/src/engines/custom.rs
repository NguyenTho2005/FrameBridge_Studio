use super::{
    find_latest_rendered_video, CompositionInfo, EngineStatus, ValidationReport,
    VideoEngineAdapter,
};
use crate::agents::discovery::probe_version;
use crate::engines::media_probe::probe_media;
use crate::error::{AppError, AppResult};
use crate::paths::resolve_executable;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomEngineConfig {
    pub id: String,
    pub display_name: String,
    pub executable: String,
    pub render_args: Vec<String>,
    pub entry_file: Option<String>,
}

pub struct CustomEngineAdapter {
    cfg: CustomEngineConfig,
}

pub fn load_custom_adapters(dir: &Path) -> Vec<CustomEngineAdapter> {
    let Ok(entries) = fs::read_dir(dir) else {
        return vec![];
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) == Some("json") {
            if let Ok(raw) = fs::read_to_string(&p) {
                if let Ok(cfg) = serde_json::from_str::<CustomEngineConfig>(&raw) {
                    out.push(CustomEngineAdapter { cfg });
                }
            }
        }
    }
    out
}

impl VideoEngineAdapter for CustomEngineAdapter {
    fn id(&self) -> &str {
        &self.cfg.id
    }

    fn display_name(&self) -> &str {
        &self.cfg.display_name
    }

    fn detect(&self) -> EngineStatus {
        let cli = resolve_executable(&self.cfg.executable);
        let version = cli.as_deref().and_then(probe_version);
        let installed = cli.is_some();
        EngineStatus {
            id: self.cfg.id.clone(),
            display_name: self.cfg.display_name.clone(),
            installed,
            cli_path: cli.map(|p| p.to_string_lossy().into_owned()),
            version,
            studio_gui_path: None,
            notes: format!("Custom engine adapter configured via {}.json", self.cfg.id),
            platform_supported: true,
            platform_status: if installed {
                "ready".into()
            } else {
                "missing_runtime".into()
            },
            supported_platforms: vec!["linux".into(), "windows".into(), "macos".into()],
            managed_size_bytes: None,
            license: None,
            dependencies: Vec::new(),
        }
    }

    fn init_project(&self, project_dir: &Path, _template_id: &str) -> AppResult<()> {
        fs::create_dir_all(project_dir.join("assets"))?;
        fs::create_dir_all(project_dir.join("out"))?;
        Ok(())
    }

    fn inspect_composition(&self, project_dir: &Path) -> AppResult<CompositionInfo> {
        let latest = find_latest_rendered_video(project_dir);
        let mut width = 1920;
        let mut height = 1080;
        let mut fps = 30.0;
        let mut duration_secs = 0.0;
        if let Some(ref p) = latest {
            if let Ok(m) = probe_media(p) {
                width = m.width.unwrap_or(1920);
                height = m.height.unwrap_or(1080);
                fps = m.fps.unwrap_or(30.0);
                duration_secs = m.duration_secs;
            }
        }
        Ok(CompositionInfo {
            engine_id: self.cfg.id.clone(),
            entry_file: self
                .cfg
                .entry_file
                .as_ref()
                .map(|f| project_dir.join(f).to_string_lossy().into_owned()),
            composition_id: "main".into(),
            width,
            height,
            fps,
            duration_secs,
            live_preview_url: None,
            latest_output_path: latest.map(|p| p.to_string_lossy().into_owned()),
        })
    }

    fn validate_project(&self, _project_dir: &Path) -> AppResult<ValidationReport> {
        let ok = resolve_executable(&self.cfg.executable).is_some();
        Ok(ValidationReport {
            valid: ok,
            checks: if ok {
                vec![format!("Custom engine executable '{}' resolved", self.cfg.executable)]
            } else {
                vec![]
            },
            errors: if ok {
                vec![]
            } else {
                vec![format!("Executable '{}' not found", self.cfg.executable)]
            },
            warnings: vec![],
        })
    }

    fn build_render_command(
        &self,
        project_dir: &Path,
        quality: &str,
        output_path: &Path,
    ) -> AppResult<(PathBuf, Vec<String>)> {
        let bin = resolve_executable(&self.cfg.executable).ok_or_else(|| {
            AppError::Unavailable(format!("Custom engine '{}' not found", self.cfg.executable))
        })?;
        let entry = self
            .cfg
            .entry_file
            .as_ref()
            .map(|f| project_dir.join(f).to_string_lossy().into_owned())
            .unwrap_or_else(|| project_dir.to_string_lossy().into_owned());
        let out_str = output_path.to_string_lossy().into_owned();
        let proj_str = project_dir.to_string_lossy().into_owned();
        let args = self
            .cfg
            .render_args
            .iter()
            .map(|a| {
                a.replace("{project_dir}", &proj_str)
                    .replace("{entry}", &entry)
                    .replace("{output}", &out_str)
                    .replace("{quality}", quality)
            })
            .collect();
        Ok((bin, args))
    }
}
