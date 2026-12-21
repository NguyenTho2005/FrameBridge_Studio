# FrameBridge Studio NLE Video Editor — Architecture

This document defines the architecture of the independent non-linear video editing (NLE) workspace added to FrameBridge Studio in v1.2.0.

## 1. Isolation Boundaries

| Concern | Existing Workspaces (Hub / Video Studio / Script Studio) | New Video Editor Workspace (NLE) |
| --- | --- | --- |
| Frontend entry | `src/App.tsx`, `src/components/*` | `src/features/video-editor/` (lazy Rollup chunk `video-editor`) |
| Backend module | `src-tauri/src/{agents,commands,db,engines,media_protocol,media_transport,skills,terminal,timeline,watcher}` | `src-tauri/src/video_editor/` |
| Tauri command prefix | Existing unprefixed commands | `nle_*` |
| Tauri event prefix | Existing events | `nle:*` |
| SQLite database | `<data_dir>/framebridge.db` | `<data_dir>/video-editor/nle.db` |
| Project storage | `<data_dir>/projects/` | `<data_dir>/video-editor/projects/` |
| Reproducible caches | `<data_dir>/previews/` | `<cache_dir>/framebridge-rust-studio/video-editor/{thumbnails,waveforms,previews,proxies}/` |
| Media HTTP transport | `MediaTransport` (`media_transport.rs`) | Lazy `NleMediaTransport` (`video_editor/media/transport.rs`) with CORS headers |
| Runtime disable switch | Always active | `FRAMEBRIDGE_DISABLE_VIDEO_EDITOR=1` disables tab and all `nle_*` commands |

## 2. Lazy Initialization & Resource Lifecycle

1. **Application launch (Hub, Video Studio, Script Studio active)**:
   - `AppState.nle` holds `Arc<NleLazyState>` with an empty `OnceLock<Arc<NleRuntime>>`.
   - Zero SQLite connections, zero TCP listeners, zero worker threads, and zero cache directories are initialized.
   - The frontend `video-editor` chunk is not loaded or parsed.
2. **Entering Video Editor tab**:
   - React lazily imports `VideoEditorWorkspace`.
   - The first `nle_*` call initializes `NleRuntime` (`NlePaths`, `NleDatabase`, `NleMediaTransport`, `NleRenderQueue`, bounded task semaphore).
3. **Leaving Video Editor tab**:
   - Triggers debounced save of any dirty project state.
   - Pauses playback, clears `<video>`/`<audio>` sources, disposes Web Audio `AudioContext`, releases Canvas/WebGL buffers, revokes object URLs, unsubscribes `nle:*` listeners.
   - Invokes `nle_suspend_workspace` to drop inactive preview caches and suspend background proxy tasks.
   - Explicitly running export jobs continue in the background with visible progress and cancellation controls.
4. **Application shutdown**:
   - `state.nle.shutdown_all().await` cancels active render jobs and proxy workers cleanly, cleaning staging directories without leaving orphaned `ffmpeg` children.

## 3. Optional Workspace Bridge

Existing workspaces never import NLE modules. They may emit an explicit, optional handoff callback (`onOpenInVideoEditor`) handled by `src/App.tsx`:
- **Media Studio / Video Studio -> Video Editor**: imports selected asset path by reference (`link` mode) without modifying or duplicating original compositions.
- **Script Studio -> Video Editor**: imports exported storyboard/narration cues as non-destructive text/subtitle markers in a new or active NLE project.

## 4. Universal AI Agent Bridge

The NLE does not duplicate agent configuration. It exposes a narrow, versioned command contract (`NleEditOperation` v1):
- `nle_plan_agent_edit`: validates and produces a human-readable dry-run diff of proposed operations without mutating the timeline.
- `nle_apply_agent_operations`: applies validated operations transactionally onto the timeline with full undo/redo support and explicit confirmation for destructive actions.
- Agents never obtain direct SQLite access or arbitrary filesystem write permissions.
