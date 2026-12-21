# Workspace Isolation Report (`v1.2.0`)

## Architectural Isolation Guarantees
- **Separate SQLite DB**: `video-editor/nle.db` (schema v2) never touches host `framebridge.db`.
- **Lazy Backend**: `NleLazyState` (`OnceLock<Arc<NleRuntime>>`) defers DB open, media server bind, and worker creation until the first `nle_*` IPC call.
- **Lazy Frontend**: `VideoEditorWorkspace` is loaded via `React.lazy`. Main JS bundle stayed at **`346.03 kB`** (`105.79 kB` gzip) with zero NLE code eagerly loaded; lazy chunk is `134.25 kB` (`38.66 kB` gzip).
- **Disable Switch**: `FRAMEBRIDGE_DISABLE_VIDEO_EDITOR=1` disables the 4th tab and keeps all existing workspaces running normally.
- **Zero Core Agent Edits**: `src-tauri/src/agents/*`, `src-tauri/src/commands/agents.rs`, `src-tauri/src/db/*`, HyperFrames, RAEA, Mech Pixel, and Script Studio engine implementations were untouched.

## Observed Isolation Evidence
- **Unopened Cold Launch (`v1.2.0` DEB)**: `nle_initialized: false`, `nle_db_exists: false`, PSS delta `+1.57 MiB` vs `v1.1.0`.
- **Unopened Warm Launch (`v1.2.0` DEB)**: `nle_initialized: false`, `nle_db_exists: false`, PSS delta `+0.39 MiB` vs `v1.1.0`.
- **Disable-Switch Launch (`FRAMEBRIDGE_DISABLE_VIDEO_EDITOR=1`)**: `ok: true`, `nle_initialized: false`, `nle_db_exists: false`.
- **50 Rapid Workspace Switches (`Video Studio ↔ Video Editor`, 0.14s interval)**:
  - Rust process PSS: `84.04` → `84.20` → `84.21` → `84.28` → `84.26 MiB` after leave (**+0.22 MiB** — completely flat).
  - WebKit subprocess PSS: `154.20` → `155.79` → `158.33` → `169.46` → `175.15 MiB` after leave (**+20.95 MiB** retained DOM/GC pages across rapid switching).
  - Total process-tree spiked transiently to `324–365 MiB` during rapid switching due to short-lived helper subprocesses; no orphaned Rust NLE workers remained after exit.
- **Security Checks (`nle_release_e2e`)**: `NlePathAllowlist` rejects `/etc/passwd` and `../../etc/shadow`; subtitle shell-injection text never executes; `src-tauri/src/video_editor/` exports contain no direct `framebridge.db` access.
