pub mod ai;
pub mod audio;
pub mod collaboration;
pub mod color;
pub mod commands;
pub mod compositor;
pub mod effects;
pub mod export;
pub mod keyframes;
pub mod masking;
pub mod media;
pub mod playback;
pub mod plugins;
pub mod project;
pub mod proxy;
pub mod render;
pub mod review;
pub mod security;
pub mod storage;
pub mod subtitles;
pub mod timeline;
pub mod tools;
pub mod tracking;
pub mod transactions;
pub mod transitions;
pub mod types;

use crate::error::{AppError, AppResult};
use crate::video_editor::media::transport::NleMediaTransport;
use crate::video_editor::render::NleRenderQueue;
use crate::video_editor::security::{NlePathAllowlist, NlePaths};
use crate::video_editor::storage::NleDatabase;
use std::path::Path;
use std::sync::{Arc, OnceLock};

pub fn is_video_editor_enabled() -> bool {
    !matches!(
        std::env::var("FRAMEBRIDGE_DISABLE_VIDEO_EDITOR").ok().as_deref(),
        Some("1") | Some("true") | Some("TRUE") | Some("yes")
    )
}

/// Active NLE runtime. Instantiated lazily on the first `nle_*` command invocation so
/// launching Dashboard / Video Studio / Script Studio incurs zero DB, HTTP, or worker overhead.
pub struct NleRuntime {
    pub paths: NlePaths,
    pub db: Arc<NleDatabase>,
    pub allowlist: Arc<NlePathAllowlist>,
    pub transport: NleMediaTransport,
    pub render_queue: Arc<NleRenderQueue>,
    pub agent_runs: Arc<ai::agent_orchestrator::NleAgentRunRegistry>,
}

impl NleRuntime {
    fn initialize(app_data_dir: &Path) -> AppResult<Self> {
        let paths = NlePaths::resolve(app_data_dir)?;
        let db = Arc::new(NleDatabase::open(paths.clone())?);
        let allowlist = Arc::new(NlePathAllowlist::default());
        if let Ok(existing) = db.all_asset_paths() {
            allowlist.allow_many(existing);
        }
        let transport = NleMediaTransport::start(paths.clone(), Arc::clone(&allowlist))
            .map_err(|e| AppError::Internal(format!("Failed to start NLE media transport: {e}")))?;
        let render_queue = Arc::new(NleRenderQueue::default());
        let agent_runs = Arc::new(ai::agent_orchestrator::NleAgentRunRegistry::default());
        tracing::info!("NLE Video Editor runtime lazily initialized");
        Ok(Self {
            paths,
            db,
            allowlist,
            transport,
            render_queue,
            agent_runs,
        })
    }
}

#[derive(Default)]
pub struct NleLazyState {
    runtime: OnceLock<Arc<NleRuntime>>,
}

impl NleLazyState {
    pub fn new() -> Self {
        Self {
            runtime: OnceLock::new(),
        }
    }

    pub fn get_or_init(&self, app_data_dir: &Path) -> AppResult<Arc<NleRuntime>> {
        if !is_video_editor_enabled() {
            return Err(AppError::Unavailable(
                "Video Editor module is disabled by FRAMEBRIDGE_DISABLE_VIDEO_EDITOR".into(),
            ));
        }
        if let Some(rt) = self.runtime.get() {
            return Ok(Arc::clone(rt));
        }
        let created = Arc::new(NleRuntime::initialize(app_data_dir)?);
        let _ = self.runtime.set(Arc::clone(&created));
        Ok(self.runtime.get().map(Arc::clone).unwrap_or(created))
    }

    pub fn is_initialized(&self) -> bool {
        self.runtime.get().is_some()
    }

    pub async fn shutdown_all(&self) {
        if let Some(rt) = self.runtime.get() {
            let a_count = rt.agent_runs.cancel_all().await;
            let count = rt.render_queue.cancel_all().await;
            if count > 0 || a_count > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
        }
    }
}
