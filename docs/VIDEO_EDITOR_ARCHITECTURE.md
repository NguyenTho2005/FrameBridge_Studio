# Video Editor Architecture — FrameBridge Studio (`1.2.0-dev.1`)

The Video Editor (NLE) workspace is a completely independent fourth workspace (`Dashboard | Video Studio | Script Studio | Video Editor`) inside FrameBridge Studio (`io.framebridge.ruststudio`).

## 1. Strict Non-Regression & Isolation

- **Frontend isolation**: `src/features/video-editor/` compiles into its own lazy-loaded Rollup chunk. Launching Dashboard, Video Studio, or Script Studio loads zero bytes of NLE code or CSS.
- **Backend isolation**: `src-tauri/src/video_editor/` lives behind `NleLazyState` (`OnceLock<Arc<NleRuntime>>`). Zero SQLite connections, HTTP servers, AI workers, or cache directories are created until an `nle_*` command or `--nle-*` CLI flag executes.
- **Disable switch**: `FRAMEBRIDGE_DISABLE_VIDEO_EDITOR=1` hides the tab and rejects all `nle_*` commands while leaving the existing three workspaces untouched.
- **Storage isolation**:
  - Database: `<data_dir>/video-editor/nle.db` (schema v2 with `revision`, `nle_checkpoints`, `nle_agent_sessions`, `nle_agent_messages`)
  - Projects/Recovery: `<data_dir>/video-editor/projects/<id>/recovery.fbnle.json`
  - Plugins / Templates / AI Models: `<data_dir>/video-editor/{plugins,templates,ai-models}/`
  - Reproducible XDG Caches: `<cache_dir>/framebridge-rust-studio/video-editor/{thumbnails,waveforms,previews,proxies,staging}/`

## 2. Single Source of Truth Timeline

Every manual UI action, AI transaction, preview render, project save, and FFmpeg export operates on the same versioned `NleTimeline` data model using integer microsecond timestamps (`TimeUs = i64`) and rational FPS (`RationalFps { num, den }`).

## 3. Direct AI Agent Editing Orchestration

```mermaid
flowchart LR
  User["User prompt (Chat/Analyze/Plan/Edit/Auto Edit/Review/Export)"] --> Panel["AgentEditorPanel.tsx"]
  Panel --> Orch["video_editor/ai/agent_orchestrator.rs"]
  Orch -->|"Narrow read"| UAM["Existing Universal Agent Manager Profiles/Adapters"]
  Orch -->|"Selective context"| Agent["OpenCode / Codex / Antigravity / Gemini / Claude / xKiro / Custom / Local Planner"]
  Agent -->|"Fenced JSON transaction or Tool API"| Tx["video_editor/transactions/mod.rs"]
  Tx -->|"Schema + revision + lock + permission validation"| Core["Timeline & Checkpoint Core"]
  Core --> DB["nle.db (atomic revision++)"]
  Core --> Preview["Canvas 2D + Web Audio Preview"]
  Core --> Export["Single-FFmpeg filter_complex Export Queue"]
  CLI["--nle-tools / --nle-exec / --nle-mcp"] --> Tools["video_editor/tools/mod.rs (Universal Editor Tool API)"]
  Tools --> Tx
```
