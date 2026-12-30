# FrameBridge Studio — Rust Edition

**FrameBridge Studio Rust Edition** (`io.framebridge.ruststudio`) is a lightweight, native Linux desktop workspace for AI-powered code-to-video production built with **Rust**, **Tauri 2**, **Tokio**, **SQLite (`rusqlite`)**, **portable-pty**, **notify**, **React 19**, **TypeScript**, and **xterm.js**.

**v1.8.0 is a Linux x86_64 release candidate.** Fixes false `source_unchanged` on questions without `?`, syncs built-in ZeroTTS voices into Audio Studio Voice Library with 1-click Default selection, adds live render progress + automatic RAEA dark-block x264 CRF 8 fallback, context-window `% ctx` badges + `H:MM:SS` timers + native desktop notifications, RAEA single-frame still preview, and memoized `AgentMarkdown` for long sessions. Native Windows and macOS packages are pending.

**v1.7.1 (previous release candidate)** removed total task, idle, and render duration ceilings in Full Access mode for uninterrupted multi-hour runs and raised RAEA validation timeouts.

**v1.7.0 (previous release candidate)** added Full Access autonomous mode, full built-in ZeroTTS and Voice Library discovery with per-call `voice`/`speed` selection in `framebridge_generate_speech`, ACP/intent follow-up stability fixes, and RAEA review-copy preservation.

**v1.6.2 (previous release candidate)** hardened Custom HTTP credentials, restricted preview routes to supported media, and bounded project watcher memory. See the [release notes](docs/verification/v1.6.2/RELEASE_NOTES.md) and [verification results](docs/verification/v1.6.2/README.md).

**v1.6.0 Cross-Platform Edition** (**Release Candidate** on Linux x86_64; **Experimental** on Windows 10/11 x64, macOS arm64 & x64 pending native CI runners) preserves App ID `io.framebridge.ruststudio`, XDG data paths, and SQLite schema 7. It adds the cross-platform `platform/` abstraction layer, Engine Manager platform manifests, portable `.fbportable` project export/import, WebKitGTK/SQLite memory reclamation (`idle_delta +55.16 MiB` vs `+200.56 MiB` in `v1.5.5`), `-Zxz` DEB compression (`4.77 MiB`), and `.github/workflows/release-cross-platform.yml`. Rollback `v1.5.5` packages remain preserved in `dist-packages/v1.5.5/`. See [v1.6.0 final release report](docs/verification/v1.6.0/README.md), [memory profile](docs/MEMORY_PROFILE.md), [disk cleanup report](docs/DISK_CLEANUP_REPORT.md), and [release verification](docs/RELEASE_VERIFICATION.md).

Historical releases: **v1.5.5 Release Candidate** ([verification](docs/verification/v1.5.5/README.md)) · **v1.5.4 Stable** ([release notes](docs/RELEASE_1.5.4.md)).

The executable supports read-only introspection without opening a window: `framebridge-rust-studio --version` prints the build version; Settings → Storage and the top-bar About dialog display the same version alongside the application ID and XDG paths.

## Design System & Highlights

- **Soft Neo-Brutalism design system (v1.5.3 redesign)** — Warm-paper light (`#F8EFDF` / `#FFFCF7`) and layered graphite dark (`#19191F` / `#26262F` / `#34333E`) themes, thick ink outlines, 5/3/7px hard offset shadows, 14–18px rounded bento panels, category pastels (primary `#D5F68A`, video `#D8CAFF`, audio `#BDEEE8`, script `#FFD581`, media `#BDD4FF`, effects `#F7AFD3`), and soft tactile motion (hover 145ms, press 95ms, release 160ms) with Full / Reduced / Off modes. See [SOFT_NEO_BRUTALISM_REDESIGN.md](docs/SOFT_NEO_BRUTALISM_REDESIGN.md), [UI_DESIGN_SYSTEM.md](docs/UI_DESIGN_SYSTEM.md) and [design-system/framebridge-studio/MASTER.md](design-system/framebridge-studio/MASTER.md).
- **Complete Light, Dark & System Themes**: Warm *Washi* Light theme, Deep *Sumi* Graphite Dark theme, and OS-synced System mode — persisted in SQLite and applied seamlessly across custom accessible dropdowns (`FlatSelect` & virtualized `SearchableSelect`), timeline, dialogs, and `xterm.js`.
- **Instant Bilingual EN / VI Switching**: Switch the UI dictionaries between English and Vietnamese without restarting. External CLI and engine diagnostics remain available in their original language.
- **Native Desktop Architecture**: Launches its own WebKitGTK window (`framebridge-rust-studio`) with isolated XDG storage (`~/.local/share/framebridge-rust-studio`, `~/.config/framebridge-rust-studio`), zero production Node.js servers, and zero bundled Chromium processes.

## Workspaces & Capabilities

- **Production Hub (Dashboard, lazy-loaded)**: Recent projects with real render thumbnails where available, completed exports, templates, creation and import, and shortcuts to Script Studio, Video Studio, agents and skills.
- **Multi-Panel Video Studio**:
  - **Left Project Sidebar**: Template creation, project search, segmented Recent/Archive tabs, rename, duplicate, safe pre-import folder review, version snapshots, actionable empty state, and Studio Settings.
  - **Chat-First AI Video Agent Panel**: Conversation feed upfront with starter prompt chips, plus Engine, Agent (`+ Add`, `Edit`), virtualized Dynamic Model (`580+` models, Refresh, manual ID), and searchable Skill multi-selector docked neatly inside the bottom composer card (all menus open upwards).
  - **Center Video Preview**: Auto-fitting dynamic aspect ratio (`16:9`, `9:16`, `1:1`), `fbmedia://` posters and authenticated loopback byte-range playback with extracted poster thumbnails, clean single-line metadata readout, frame stepping (`-1f`/`+1f`), playback speed (`0.25x`–`2x`), volume, fullscreen, draft/final rendering, cancellation, and sandboxed iframe live mode.
  - **Bottom Multi-Track Timeline**: `requestAnimationFrame`-synchronized playhead, live timecode & auto-follow scroll, horizontal clip culling, HiDPI peak-normalized audio waveform bars, semantic track accent colors (`--accent`, `--wisteria`, `--ochre`, `--sage`), vertical ruler gridlines, synced label scroll, and validated composition timing edits.
  - **Right Media Panel**: Virtualized asset browser with flat filter chips (Videos, Images, Audio, Outputs, Source), drag/file import, actionable empty state, reveal in file manager, and prompt attachment.
  - **Integrated PTY Terminal (`Ctrl+\``)**: Lazy-loaded genuine `portable-pty` + `xterm.js` multi-tab terminal with full 16-color Light Washi & Dark Sumi ANSI themes, interactive CLI/TUI agent launchers (`opencode`, `codex`, `claude`, `gemini`, `agy`), Ctrl+C, resize, and live file-watch refresh.
- **Script Studio (lazy-loaded)**: Bilingual English/Vietnamese pre-production Bento workspace for video ideas, AI script drafting, scenes, storyboard cards, production-package export, and one-click transfer to the Video Agent.

## Linux engine and preview setup

FrameBridge auto-detects the official HyperFrames headless CLI wrapper installed by the desktop package at `~/.config/HyperFrames/agent-cli/bin/hyperframes` (v0.10.28 verified), plus `hyperframes`/`hyperframes-cli` on the enriched PATH, project `node_modules/.bin`, and an explicit `FRAMEBRIDGE_HYPERFRAMES_CLI=/absolute/path` override. `/usr/bin/hyperframes` is the desktop GUI launcher and is never used for rendering. RAEA uses the installed `raea` CLI. The optimized AppImage bundles the verified playback codec set (H.264, AAC, HEVC, AV1, ProRes, VP8/VP9, Opus, Vorbis, MP3, WAV, FLAC, Theora, MP4/MOV/MKV/WebM/Ogg); NLE export uses system `ffmpeg`/`ffprobe`.

Draft and final renders have separate destinations under the project’s `out/` directory. FrameBridge lists a render after it verifies a video stream with FFprobe and publishes the file.

## Development, Build & Cleanup

```bash
pnpm install
pnpm typecheck && pnpm test
# Optional on systems using a local .sysroot/ for WebKitGTK dev headers:
source scripts/build-env.sh
pnpm tauri build --bundles deb,rpm,appimage
# If the linuxdeploy AppImage tools cannot use FUSE on the build host:
APPIMAGE_EXTRACT_AND_RUN=1 pnpm tauri build --bundles deb,rpm,appimage

# Safe disk-hygiene cleanup (preserves source, lockfiles, docs/ & dist-packages/)
pnpm clean:cache --dry-run   # Preview debug/release build intermediates, bundle, Vite caches
pnpm clean:build --dry-run   # Preview full reproducible build cleanup
pnpm clean:build             # Remove src-tauri/target/, dist/, .sysroot/debs/
pnpm clean:all --yes         # Also remove node_modules/ and .sysroot/
```

## Documentation & Benchmarks

- [Changelog](CHANGELOG.md)
- [v1.1.0 release notes and package checksums](docs/RELEASE_1.1.0.md)
- [v1.1.0 verification evidence](docs/RELEASE_VERIFICATION.md)
- [v1.1.0 performance and test report](docs/PERFORMANCE_AND_TESTS.md)
- [Functional stabilization report and native test evidence](docs/STABILIZATION_REPORT.md)

- [Redesign benchmarks and regression results](docs/EDITORIAL_RELEASE_REPORT.md)
- [Design system](design-system/framebridge-studio/MASTER.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Native Production Hub](docs/screenshots/neo-brutalism-dashboard.png)
- [Native Video Studio before](docs/screenshots/neo-brutalism-before.png)
- [Native Video Studio after](docs/screenshots/neo-brutalism-after.png)
- [Historical performance measurements](docs/PERFORMANCE_AND_TESTS.md)
- [Installation Guide](docs/INSTALLATION.md)
- [Agent Integration](docs/AGENT_INTEGRATION.md)
- [Universal agent release verification](docs/UNIVERSAL_AGENT_VERIFICATION.md)
- [Custom Agent Adapters](docs/CUSTOM_AGENT_ADAPTERS.md)
- [Dynamic Model Discovery](docs/MODEL_DISCOVERY.md)
