# FrameBridge Studio — Rust Edition

**FrameBridge Studio Rust Edition** (`io.framebridge.ruststudio`) is a lightweight, native Linux desktop workspace for AI-powered code-to-video production built with **Rust**, **Tauri 2**, **Tokio**, **SQLite (`rusqlite`)**, **portable-pty**, **notify**, **React 19**, **TypeScript**, and **xterm.js**.

**Current release: v1.1.0 (2026-12-20).** It integrates existing AI coding agents, animation skills (`SKILL.md`), and external video rendering engines (**HyperFrames** and **RAEA**) without rebuilding their runtimes or modifying their standalone desktop applications. See the [1.1.0 changelog](CHANGELOG.md) and [release notes](docs/RELEASE_1.1.0.md).

The executable supports read-only introspection without opening a window: `framebridge-rust-studio --version` prints `framebridge-rust-studio 1.1.0`; Settings → Storage and the top-bar About dialog display the same version alongside the application ID and XDG paths.

## Design System & Highlights

- **Editorial design system** — Paper and graphite surfaces, lime actions, lavender editorial art, an outlined Bento Grid in the Production Hub and restrained hairline dividers in the editor. Panels support keyboard resizing. The typography uses local Noto and DejaVu fonts with Vietnamese support.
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

FrameBridge looks for the headless HyperFrames CLI on its enriched desktop PATH and in the project’s `node_modules/.bin`. If `/usr/bin/hyperframes` opens HyperFrames Studio, set `FRAMEBRIDGE_HYPERFRAMES_CLI` to the absolute path of an installed headless CLI before launching FrameBridge. RAEA uses the installed `raea` CLI. Keep `ffmpeg`, `ffprobe` and the host GStreamer H.264/AAC decoders available for rendering, output verification, and playback.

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
