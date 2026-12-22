use crate::agents::runner::AgentRunManager;
use crate::db::Database;
use crate::engines::{EngineRegistry, RenderManager};
use crate::paths::{AppPaths, SecretStore};
use crate::terminal::TerminalManager;
use crate::watcher::ProjectWatcher;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use std::time::Instant;

pub struct AppState {
    pub paths: Arc<AppPaths>,
    pub db: Arc<Database>,
    pub secrets: Arc<SecretStore>,
    pub terminals: Arc<TerminalManager>,
    pub agent_runs: Arc<AgentRunManager>,
    pub renders: Arc<RenderManager>,
    pub engines: Arc<EngineRegistry>,
    pub watcher: Arc<ProjectWatcher>,
    pub start_instant: Instant,
    pub startup_ms: AtomicU64,
    pub nle: Arc<crate::video_editor::NleLazyState>,
    pub tts: Arc<crate::tts::TtsManager>,
    pub audio: Arc<crate::audio_studio::AudioStudioManager>,
}
