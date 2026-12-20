# FrameBridge Studio v1.1.0 Release Verification

Date: 2026-12-20
Host: Linux Mint 22.3 (Zena), x86_64, kernel 6.14.0-37-generic,
WebKitGTK 2.52.6, FFmpeg/FFprobe 6.1.1, Node 24.20.0, pnpm 12.10.1,
rustc/cargo 1.100.1, RAEA 0.1.16, HyperFrames headless CLI 0.10.54,
OpenCode 2.6.5.
Application ID: `io.framebridge.ruststudio` · Binary: `framebridge-rust-studio` · Version: `1.1.0`.

Evidence root: `test-artifacts/v1.1.0/` (all runs used isolated XDG
directories and isolated Xephyr X11 displays; no production user database or
project directory was touched).

## Final gate summary

| Gate | Status | Evidence |
| --- | --- | --- |
| Version metadata consistent (1.1.0) | PASS | `scripts/verify-release.sh`; `src/lib`/`scripts/release-metadata.test.mjs`; `packages/verify-release.log` |
| Identity and storage paths preserved | PASS | metadata test + upgrade report; `io.framebridge.ruststudio`, binary, XDG paths unchanged |
| Frontend tests/typecheck/production build | PASS | 9 files / 17 tests; `tsc --noEmit`; Vite build; `logs/frontend-final.log` |
| Rust unit/integration/E2E tests | PASS | 36 passed, 0 failed, 1 opt-in ignored; `logs/cargo-test-final.log` |
| 1.0.0 → 1.1.0 data upgrade | PASS | `upgrade/upgrade-report.json`; build-final screenshots |
| Package content/secret audit | PASS | `packages/audit.json`, `audit-summary-final.txt` |
| AppImage direct FUSE | PASS | `packages/native/appimage-fuse/` + `matrix-report.json` |
| AppImage extract-and-run | PASS | `packages/native/appimage-extract/` + `matrix-report.json` |
| DEB extracted payload | PASS | `packages/native/deb/` + `matrix-report.json` |
| RPM extracted payload | PASS | `packages/native/rpm/` + `matrix-report.json` |
| System-wide DEB/RPM install + Fedora host | UNVERIFIED | no authorized sudo/system installation or RPM-based host |
| UI resolutions/themes/locales/reduced motion/terminal | PASS | `ui/ui-matrix-report.json`, screenshots |
| GTK 200% scaling | PASS | `ui/scaling-report.json`, `scale2-*.png` |
| OpenCode HyperFrames live generation/edit/render/playback/cancel | PASS | `agents/hyperframes/report.json`, `draft.mp4`, `final.mp4`, lint logs, screenshots |
| RAEA live generation/edit/render/playback | PASS after agent readability fix | `agents/raea/report.json` (generation), `finish-report.json` (final edit + draft/final renders), `draft.mp4`, `final.mp4` |
| Mech Pixel independent skill workflow | PASS | `agents/mech-pixel/` (board, source, `mech.mp4`, ffprobe/frame motion) |
| Agent compatibility matrix (packaged build) | PASS with external blocks | `agents/agent-matrix-report.json` |
| Custom CLI / JSON-RPC / HTTP SSE adapters (packaged build) | PASS | `agents/agent-matrix-report.json` |
| Performance comparison 1.0.0 vs 1.1.0 | PASS | `performance/benchmark-report.json` |
| Long-session soak (901.4 s, 85 cycles) | PASS for process/shell/cancel/exit criteria; WebKit PSS growth noted | `performance/soak-report.json`, `soak-run.log` |
| Active-work window-close shutdown probe | PASS | `agents/shutdown-probe-report.json` |
| SHA-256 + release verification after cleanup | PASS | `packages/cleanup-*.log`, `cleanup-before/after.json`, `sha256-post-cleanup.log`, `verify-release-post-cleanup.log` |
| Post-cleanup AppImage launch smoke | PASS | `packages/post-cleanup-smoke.json`, `post-cleanup-smoke.png` |

## 1. Repository state and pre-release backup

- Starting tree: no Git commits on `master`; existing source, docs,
  `dist-packages/` (1.0.0 AppImage/DEB/RPM), and `test-artifacts/` were
  untracked. Nothing was discarded.
- Pre-release snapshot: `/home/tho/VIDEO-EDITOR/.framebridge-backups/FrameBridge_studio-1.0.0-20261220-102527.tar.gz`
  (395 MiB, SHA-256 `3f6a8237b54f5c6bfa881a6f0cc8dcbd410e7fe8507e09122e79f1d94a765af8`),
  plus `git-status-1.0.0.txt` and `git-diff-1.0.0.txt`.
- Baseline tests before edits: 15 frontend tests passed; 31 Rust tests passed
  (24 lib, 5 E2E, 1 media transport, 1 PTY); see
  `baseline/frontend-baseline.log`, `baseline/cargo-test-baseline.log`.
- Existing 1.0.0 packages remain in `dist-packages/` and
  `dist-packages/stabilization/` for rollback; `dist-packages/SHA256SUMS.1.0.0`
  preserves the old checksum manifest.

## 2. Version metadata and TDD evidence

Changed consistently to `1.1.0`:

- `package.json`, `src-tauri/Cargo.toml`, local package entry in
  `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`
- `src-tauri/packaging/io.framebridge.ruststudio.metainfo.xml`: added
  `<release version="1.1.0" date="2026-12-20"/>` while preserving
  `<release version="1.0.0" date="2026-12-19"/>`
- Documentation, package filenames and `scripts/verify-release.sh`
- UI: Settings → Storage version row; About dialog; CLI `--version`/`--help`

Dependency versions in `pnpm-lock.yaml` / Cargo dependencies, SQLite schema
version `2`, and adapter manifest version `1` were not altered.

TDD red/green records are in `tdd/`: initial failures for missing
`AboutDialog`, 1.0.0 metadata, and missing `cli_response`; then green frontend
and Rust runs. The shutdown and AppImage Python environment fixes also have
red→green unit tests (`cancel_all*`, `shutdown_all*`,
`appimage_python_environment_is_scrubbed_only_when_polluted`).

Interpreters/features verified:
- `framebridge-rust-studio --version` → `framebridge-rust-studio 1.1.0` for
  release binary, DEB, RPM-extracted and AppImage executables
  (`packages/verify-release.log`).
- Settings → Storage screenshot shows `Phiên bản Ứng dụng: v1.1.0`
  (`upgrade/1.1.0-settings-storage.png`).
- About dialog screenshot shows version, app ID, executable, XDG paths,
  HyperFrames/RAEA/custom engine status (`upgrade/1.1.0-about.png`).

## 3. Release build and packages

Build command:
`source scripts/build-env.sh && APPIMAGE_EXTRACT_AND_RUN=1 pnpm tauri build --bundles deb,rpm,appimage`
(`build/release-build-final2.log`, exit 0, 5m27s).

Release profile unchanged from 1.0.0: `lto = true`, `codegen-units = 1`,
`strip = "symbols"`, `panic = "abort"`, `opt-level = "s"`, `debug = false`.
No optimization broke video playback, agents, terminal, or Linux
compatibility. GSAP `src-tauri/vendor/gsap-3.14.2.min.js` remains vendored and
pinned with SHA-384 integrity; validation/render normalization stays enabled.

| Artifact | Bytes | SHA-256 |
| --- | ---: | --- |
| `dist-packages/framebridge-rust-studio_1.1.0_amd64.AppImage` | 170,129,912 | `9c26fac5eb26e2df968533c4d719450172e5ef559ffe1e4aac54355f83ed549c` |
| `dist-packages/framebridge-rust-studio_1.1.0_amd64.deb` | 4,500,966 | `c9a5863777e738e804d213014b0424afea12ac102b87a42733ceb0af7ff09e3a` |
| `dist-packages/framebridge-rust-studio-1.1.0-1.x86_64.rpm` | 4,510,420 | `c8c43bc3701a85c319094daec2cc8e9cd532ec53c1256bd9d63a98337a4335c1` |

`sha256sum -c SHA256SUMS` passed (and was re-run after cleanup).

### Package audit (`packages/audit.json`)

- All packages x86-64 ELF, stripped; no missing shared libraries; no
  `.sysroot` references; no project/temp build paths in executable strings
  (standard cargo registry dependency source paths remain as Rust
  panic-location metadata).
- No `.db`, `secrets.json`, API keys, auth tokens, project files,
  `node_modules`, debug entries, logs, screenshots or test fixtures.
- AppImage contains 274 GStreamer plugin/module files, including
  `usr/lib/gstreamer-1.0/libgstapp.so` (`appsink`),
  `usr/lib/gstreamer-1.0/libgstlibav.so`, `libgstcoreelements.so`,
  `libgstplayback.so`, and GStreamer shared libraries. Launch logs had no
  missing-`appsink` warning.
- DEB metadata: `frame-bridge-studio 1.1.0 amd64`, Installed-Size 9507 KiB,
  Depends: `libwebkit2gtk-4.1-0, libgtk-3-0, librsvg2-2,
  libayatana-appindicator3-1, ffmpeg, libwebkit2gtk-4.1-0, libgtk-3-0`.
  Desktop entry validates with one non-blocking category hint; AppStream
  metadata validates with expected offline URL warning/info (no network DNS).
- RPM metadata: `frame-bridge-studio-1.1.0-1.x86_64`, installed size
  9,658,193 bytes, requires `webkit2gtk4.1`, `gtk3`, `librsvg2`,
  `libayatana-appindicator-gtk3`. Extracted with libarchive; binary reports
  `framebridge-rust-studio 1.1.0`.
- Payload sizes: release binary 9,413,336 B; DEB and RPM payloads 9,413,336 B;
  AppImage payload 9,451,961 B. Tauri adds per-format metadata; ELF Build ID
  matches. Uncompressed AppImage AppDir: 494,004,003 B.
- Installed/runtime payload files: binary, desktop entry, metainfo, hicolor
  icons (32/128/256@2/512), `libgsttauriasset.so` (DEB/RPM), and GStreamer
  runtime (AppImage). Installation/uninstallation does not own or remove XDG
  user data directories.

## 4. Automated regression suites

- Frontend: `pnpm test` → 9 test files, **17 passed** (including global
  About dialog rendering, EN/VI key parity, release metadata consistency,
  cleanup safety, selector/floating placement, agent runs, formatting);
  `pnpm build` → `tsc --noEmit` 0 errors + Vite production build
  (`logs/frontend-final.log`). Bundle: main 344.37 kB (105.37 kB gzip),
  lazy chunks for xterm/Settings/AddAgentWizard/Script/Dashboard/icons; CSS
  29.65 kB (6.76 kB gzip); total `dist/` 754,796 B.
- Rust: `cargo test --manifest-path src-tauri/Cargo.toml --locked --all-targets`
  → **36 passed, 0 failed, 1 ignored** (the opt-in account-consuming live
  test is ignored; live agent checks were performed separately on the packaged
  build):
  - 28 library tests (agents adapters/parsers, model discovery, GSAP pinning/
    normalization/rejection, path traversal/containment/0600 secrets, SQLite
    migrations/crash recovery, media protocol ranges, real FFmpeg probe/
    waveform, timeline parsing, skills frontmatter, real PTY echo/resize/
    shutdown, watcher debounce, agent/render/terminal shutdown cleanup,
    AppImage Python env scrub predicate, CLI `--version` test in binary).
  - 5 E2E acceptance tests (project persistence, engines/timeline/media/
    cancel/stale output rejection, custom JSON CLI, portable JSON-RPC with
    pre-response events, custom HTTP SSE over loopback, host agents/models/
    skills/RAEA probe).
  - 1 media transport integration test; 1 real 1 MiB PTY stream test.
  - Log: `logs/cargo-test-final.log`.
- SQLite migration test (`db::tests::migrations_project_crud_and_crash_recovery`)
  and isolated upgrade test cover schema v2 compatibility.
- Security/path validation tests: traversal rejection, root containment,
  secret `0600`, media Range 206 / outside-file rejection, custom manifest
  validation/import/export, controlled agent cancellation, no orphan processes.

## 5. Isolated 1.0.0 → 1.1.0 upgrade compatibility (`upgrade/`)

Method:
1. Extracted the real 1.0.0 DEB binary and launched it with a fresh isolated
   XDG profile to create the genuine 1.0.0 database schema/XDG layout.
2. Seeded representative user data in the 1.0.0 schema: two projects
   (HyperFrames + RAEA) with real files and rendered H.264/AAC MP4s, 3 agent
   profiles (OpenCode with model/manual models, custom CLI with manifest
   options, custom HTTP with secret reference), 1 session + 2 messages,
   2 completed render jobs, project snapshot, skill source, script/storyboard
   document (Vietnamese), custom engine config JSON, `secrets.json` mode 0600,
   layout preference (Vietnamese + light theme + custom widths) and a custom
   `legacySentinel` preference key.
3. Launched the final 1.1.0 AppImage against the same profile.
4. Verified UI, About dialog, Settings Storage version, and persistence.

Result: **PASS**
- All SQLite tables unchanged row-for-row (`db_tables_changed: []`), including
  schema migrations 1 and 2 unchanged; no schema backup created (schema stays
  v2); no data reset.
- All protected files unchanged SHA-256 (project source, assets, MP4s, custom
  engine JSON, secrets.json); secrets mode remained `0600`.
- Custom engine detected and shown in About dialog; Vietnamese light UI,
  project, media, timeline and history restored.
- About v1.1.0, Settings v1.1.0 verified; clean shutdown exit 0.
- Evidence: `upgrade/upgrade-report.json`, `upgrade/1.0.0-first-launch.png`,
  `upgrade/1.1.0-first-launch.png`, `upgrade/1.1.0-about.png`,
  `upgrade/1.1.0-settings-storage.png`.

## 6. Native package test matrix (`packages/native/`)

All packages tested independently with isolated XDG profiles, real
H.264/AAC fixture (640x360, 30fps, 4.0 s, stereo 48 kHz AAC) and 7 s settle
before startup capture. Full report: `packages/native/matrix-report.json`.

| Package/mode | Launch/map | Project + media | Engines (Settings) | Audio stream | Seek/playback | Media switch | Clean exit/no orphan | Reopen persistence | Result |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| AppImage direct FUSE | 268 ms, 1440x900 | yes | HyperFrames + RAEA | `Corked: no`, float32le 2ch 48kHz, `framebridge-rust-studio` | timecode 00:02.17 / 00:04.00 | yes | exit 0 | yes | PASS |
| AppImage extract-and-run | 481 ms, 1440x900 | yes | HyperFrames + RAEA | active stereo 48 kHz | 00:02.17 / 00:04.00 | yes | exit 0 | yes | PASS |
| DEB extracted binary | 110 ms, 1440x900 | yes | HyperFrames + RAEA | active stereo 48 kHz | 00:02.17 / 00:04.00 | yes | exit 0 | yes | PASS |
| RPM extracted binary | 110 ms, 1440x900 | yes | HyperFrames + RAEA | active stereo 48 kHz | 00:02.17 / 00:04.00 | yes | exit 0 | yes | PASS |

- AppImage checksum/extraction and executable permissions verified;
  direct FUSE works on this host (`/dev/fuse`, `libfuse2t64`), and
  extract-and-run fallback works too. Logs: `appimage-fuse/launch.log`,
  `audio-sink.txt`, screenshots `01-startup.png`, `02-settings-engines.png`,
  `03-playing.png`, `04-seek.png`, `05-media-selected.png`,
  `06-reopened.png`.
- DEB/RPM extracted packages show correct metadata and run natively with host
  WebKitGTK/GStreamer; project reopens after restart; user data untouched.
- **System-wide DEB upgrade/install/uninstall via apt and RPM install/upgrade/
  uninstall via dnf were not executed** (no authorized sudo; no Fedora host).
  Marked UNVERIFIED. Package ownership/content audit and isolated upgrade test
  cover data-safety semantics.

## 7. Native UI regression matrix (`ui/`, `ui/ui-matrix-report.json`)

Final packaged AppImage, 1440x900 default window, isolated XDG.

- Resolutions: 1280x720, 1366x768, 1920x1080, 2560x1440 — actual window sizes
  matched; Projects, Timeline, Render/Export and Send controls present in OCR
  at all four; screenshots `res-*.png`. Compact 1280x720 layout captured and
  visually inspected.
- Themes: Dark, Light, System cycled with screenshots
  `01-theme-light-en.png`, `02-theme-system-en.png`, restored dark; system
  mode works.
- Localization: English and Vietnamese in both dark and light themes; EN/VI
  labels and screenshot `03-theme-dark-vi.png`, `04-theme-light-vi.png`;
  restored English dark.
- GTK 200% scaling (`GDK_SCALE=2`): initial window mapped; resized to
  2048x1280 and 2560x1440; OCR found Projects/Timeline; screenshots
  `scale2-initial.png`, `scale2-2048x1280.png`, `scale2-2560x1440.png`:
  PASS (`ui/scaling-report.json`).
- Settings modal, Storage version v1.1.0, About dialog v1.1.0/ID/engines,
  New Project modal, model dropdown (catalog 593 entries visible), playback
  speed dropdown, timeline clip selection screenshots.
- Reduced motion toggle: toggled on via Appearance & Perf; persisted
  `reducedMotion: true` in SQLite layout preference; screenshot
  `09-reduced-motion.png`; restored off. CSS/reduced-motion rules unchanged
  and both app and OS preferences supported.
- Panel operations: sidebar collapse/restore, agent panel collapse/restore,
  sidebar resize via drag (252 → 304 px persisted), keyboard Tab focus
  screenshot, terminal drawer open/command/collapse/reopen with scrollback
  retained (`ui-matrix-ready`), shell child spawned, clean exit left no
  orphan processes. Main dark, light, System, EN/VI, terminal states
  screenshots `15`–`23`.
- Floating panel borders/shadows, modal dialogs, button motion and menus
  visually inspected in screenshots; no clipping/overlap at tested sizes.

## 8. Real video production E2E (packaged 1.1.0 AppImage)

### HyperFrames + OpenCode — PASS (`agents/hyperframes/`)

- Created vertical 9:16 HyperFrames project via UI New Project dialog.
- OpenCode model discovery: catalog available; selected alternate free model
  `opencode/deepseek-v4.1-flash-free` then restored `opencode/nemotron-3.5-lightning-free`;
  manual model ID `opencode/manual-qa-model-1.1.0` added and applied, then
  restored. Thread used 1.1.0 UI.
- Selected `hyperframes` skill via UI (persisted), toggled off for compact
  prompt after recording evidence.
- Chat (`Xin chào...`) completed with streaming/running screenshots;
  continuation completed in the same session with external session ID
  preserved.
- Generate workflow produced `index.html` (source changed), pinned local
  GSAP `assets/gsap-3.14.2.min.js` with exact SHA-384 integrity, root
  `data-composition-id="main"`, dimensions 1080x1920, fps 30, duration 5,
  single paused GSAP timeline with all four tweens visible over 5 s.
- Real HyperFrames lint: **0 errors, 0 warnings** before and after edit
  (`hyperframes-lint.log`, `hyperframes-lint-after-edit.log`).
- Draft render via UI: 1080x1920, 30 fps, 5.000 s, H.264, 319,277 B; four
  sampled frames (0.3/1.5/2.8/4.5 s) distinct; preview played, paused, seeked
  via timeline ruler and range slider, 2x speed menu, volume changed,
  fullscreen entered/exited (window 1500x1000 → restored 1440x900), repeated
  playback.
- Edit workflow changed source (`index.html`, changed file reported), new
  colors (#7DFF6A, #FF00AA, #3B0A5A) visible; final render via UI: 1080x1920,
  30 fps, 5.000 s, H.264, 219,077 B; final frames distinct in time and
  visually different from draft at 2.8 s; played final in preview; exported
  final MP4 copied to `agents/hyperframes/final.mp4`; draft copied to
  `draft.mp4`; ffprobe JSONs saved.
- Cancellation via UI Stop: new session prompt running, Stop clicked;
  assistant status `cancelled`; no `opencode` child process remained; no
  leftover subprocesses after close.
- Audio: generated composition had no audio element, so output has no audio
  track; audio pipeline verified separately with H.264/AAC fixture in all
  packages (see matrix) and Mech Pixel render.
- Screenshots: `02-project-created.png`, `03..06` model/manual/skills,
  `09-chat-running.png`, `10-chat-completed.png`, `13-generate-running-*.png`,
  `14-generate-completed.png`, `15-draft-rendered.png`,
  `16-draft-playing.png`, `18-draft-seek.png`, `20-speed-menu.png`,
  `24-fullscreen.png`, `28-edit-completed.png`, `29-final-rendered.png`,
  `30-final-playing.png`, `32-cancelled.png`.

### RAEA + OpenCode — PASS after agent readability fix (`agents/raea/`)

- Created 16:9 RAEA project via UI (`blank-raea` template).
- Selected `raea` skill via UI (filtered by unique "Render Anything"
  description phrase), verified persisted; toggled off for compact prompt.
- Generate workflow produced animated `compositions/main.tsx` (rotating ring,
  pulsing background, sliding title, 1920x1080, 30 fps, 150 frames);
  edit workflow changed source and title. Initial generated file passed
  `raea check` source lint but used non-numeric color interpolation and an
  invalid SVG layout; FrameBridge/RAEA renderer refused draft output with
  explicit error (no output published as success).
- Follow-up UI agent edit rewrote to a valid SVG wrapper with brighter
  `#1e293b` background, pulsing circle, 12-circle rotating ring, and
  centered readable title at 96 px; `raea check` → 0 errors, 0 warns;
  renderable.
- Draft render via UI: 1920x1080, 30 fps, 5.000 s, H.264, 2,172,723 B;
  final render via UI: 1920x1080, 30 fps, 5.000 s, H.264, 6,654,455 B;
  distinct hashes/paths; four sampled frames distinct for both; preview
  played, paused and seeked; layout 1920x1080 landscape.
- Evidence: `agents/raea/report.json` (project creation, generation, first
  edit), `agents/raea/finish-report.json` (readability edit + final checks +
  renders + playback), `raea-check-final.log`, `draft-ffprobe.json`,
  `final-ffprobe.json`, `draft.mp4`, `final.mp4`, screenshots
  `20-finish-start.png` .. `27-finish-final-playing.png`.
- Audio: generated RAEA composition contained no audio element (video-only
  streams); audio playback verified with H.264/AAC fixture/packages.

### Mech Pixel — PASS (`agents/mech-pixel/`)

- Using installed skill instructions, wrote an original Vietnamese brief
  (miniature four-stroke engine) and a 10-line `draw.js` using skill helpers;
  `node ~/.agents/skills/mech-pixel/scripts/mech.cjs brief.txt --board --draw=draw.js --style=turbo`
  produced an 864x384 board PNG.
- With a headless `hyperframes` symlink first on PATH (avoiding the desktop
  GUI at `/usr/bin/hyperframes`), `node mech.cjs brief.txt out2 --draw=draw.js --render=hyperframes --draft --sec=5 --fps=30`
  generated `index.html`, `scene.js`, `captions.srt`, `plan.json`, `sfx.wav`
  and rendered `video.mp4`.
- FFprobe: 5.000 s, 360x640, 30 fps, H.264 + AAC stereo 48 kHz, 777,226 B;
  four sampled frames distinct (animated). Evidence copied under
  `agents/mech-pixel/` (`mech.mp4`, `index.html`, `sfx.wav`, `plan.json`,
  `draw.js`, `brief.txt`, `ffprobe.json`, `frame-motion.json`, `run.log`).
- FrameBridge's skill registry shows the Mech Pixel entry with its badge
  (`agents/raea/03-skills-search.png`, and template
  `Mech Pixel 9:16 Workflow` auto-selects `mech-pixel`).

## 9. Agent compatibility matrix (packaged 1.1.0 AppImage)

Report: `agents/agent-matrix-report.json`; screenshots `agents/matrix/`.

| Agent | Discovery / profile selection | Auth/connection outcome on final package | Live action on final package | Status |
| --- | --- | --- | --- | --- |
| OpenCode | executable found (`/home/tho/.opencode/bin/opencode` 2.6.5), profile selected | authenticated; ~593 catalog entries; model selection + manual model tested via UI | chat, streaming, continuation, generate, edit, cancel, full HF+RAEA workflows | PASS |
| Codex CLI | found; profile selected | logged in (ChatGPT); app-server initialized; model catalog (10/9 entries) via host suite | live chat completed (`Xin chào!`) on packaged build; no changes | PASS (live chat/model discovery from host suite); full video generation not re-run on Codex |
| Antigravity (`agy`) | found; profile selected | signed in; live chat returned provider quota error (`Individual quota reached ... Resets in 8h34m...`) | blocked by external quota | BLOCKED |
| Gemini CLI | found; profile selected | trust policy preserved; error: `Approval mode overridden to "default" because the current folder is not trusted` | blocked by CLI trust policy in unattended fixture | BLOCKED |
| Claude Code | found; profile selected | `Not logged in · Please run /login` | blocked by auth | BLOCKED |
| xKiro (`xkcode`) | found `2.5.2`; auth providers listed (`xkiro` key present) | provider entitlement error: premium model requires active paid plan/deposit | blocked by external plan | BLOCKED |
| Custom CLI (manifest profile) | imported/seeded manifest executable `/usr/bin/python3` | chat `Custom CLI heard: hello custom cli`; hold-open cancelled in UI (status `cancelled` in SQLite, no orphan child); recovery chat completed | chat, cancellation, recovery | PASS |
| Custom JSON-RPC | stdio process | live chat streamed delta + completion: `RPC streamed reply: hello rpc` | chat streaming/session | PASS |
| Custom HTTP SSE | loopback `http://127.0.0.1:<port>/v1` | live SSE streamed `HTTP adapter streamed: hello http`; request had `stream=True`, model `qa-local-http-model`, `Authorization: Bearer` present (test token redacted) | chat SSE/auth | PASS |
| Custom PTY / interactive PTY | native PTY terminal test + real bash PTY in UI matrix | terminal spawn/echo/resize; `custom_pty` contract covered in Rust adapter tests | local shell PTY works; custom PTY agent not live-invoked | PASS for PTY terminal; custom PTY agent UNVERIFIED live |
| Codex/Antigravity/Gemini/Claude/xKiro model discovery | host E2E probe prints catalogs (OpenCode 12, Codex 10 entries; agents installed/auth status) in debug suite; UI model discovery/manual selection fully verified with OpenCode on packaged build | see blockers above | model selection for blocked agents not possible without successful invocation/credential; retained settings/manual IDs | partial / UNVERIFIED |

AppImage-specific fix verified: external Python custom CLI/RPC now work from
the AppImage after scrubbing AppRun `PYTHONHOME`/`PYTHONPATH`; before the fix
they failed with `ModuleNotFoundError: No module named 'encodings'` (evidence
of fix in code/test and matrix rerun).

Error recovery: provider/quota errors surface in assistant messages/logs and
leave the app responsive; cancelled agents leave no child processes. A
dedicated active-work close probe (`scripts/shutdown_probe.py`,
`agents/shutdown-probe-report.json`) sent a `hold-open` prompt to an isolated
custom-CLI agent, confirmed the assistant message was `running` and the python
child was active under the app, then closed the main window via `wmctrl -ic`:
the app exited in 0.57 s with status 0 and left no tracked children or
`hold-open` processes (`[]`).

## 10. Security checks

- Credential storage: `secrets.json` mode `0600` (unit test + upgrade test);
  secrets never sent to frontend/manifest export; exported/package audit found
  no secrets or credentials.
- Custom HTTP test used a synthetic local-only token and the evidence report
  redacts the value; no real API tokens are present in repository docs or
  packages.
- Project path canonicalization, traversal rejection, root containment, media
  path restrictions and byte-range authorization covered by passing tests
  (`paths::tests::*`, `media_protocol::tests::*`,
  `media_transport::authorized_media_stream_supports_full_and_partial_reads`).
- Controlled agent execution: runs in project directory (canonicalized), safe
  argv spawning (no shell interpolation for custom args), explicit custom
  manifest review/authorization, declared file modification capability checks,
  cancellation/process-group teardown, clean shutdown cleanup.
- Private media loopback server uses per-process token and canonical path
  checks; frontend preview URL includes token; no public bind.
- SQLite integrity: WAL, migrations, backup API, crash recovery test; custom
  backup created via Settings Storage.
- No integrity verification was disabled: vendored GSAP size/bytes/hash
  verified and modified local assets rejected; AppStream/desktop metadata
  validated as noted above (offline URL warning only).

## 11. Performance, memory and soak

See [PERFORMANCE_AND_TESTS.md](PERFORMANCE_AND_TESTS.md) for tables, raw JSON
paths, before/after comparison, long-session soak samples, bundle/binary/package
sizes and cleanup metrics. Summary:

- Matched v1.0.0 vs v1.1.0 DEB binaries (same host/Xephyr/profile seeds):
  idle PSS 208.0 → 206.6 MiB (first launch) and 206.5 → 206.1 MiB (second
  launch); active media + terminal PSS 373.7 → 373.0 MiB, RSS 660.1 → 655.9 MiB,
  mapped 112 → 109 ms, backend init 152 → 135 ms, 63.0 fps with 0 dropped frames
  in both. No runtime regression measured.
- Final packages vs v1.0.0: release binary +15,680 B (+0.17%), DEB +7,758 B
  (+0.17%), RPM +9,215 B (+0.20%), AppImage +12,288 B (+0.007%).
- Soak: 901.4 s / 85 cycles on the packaged AppImage; 10 live custom-CLI
  cancellations, 0 cancellation failures/leftovers, constant 5-process tree,
  at most one PTY shell, clean exit 0. Memory was not flat: total PSS was
  423.3 MiB at the first action cycle (14 s), plateaued ~670–686 MiB mid-run,
  and ended at 776.4 MiB (WebKitWebProcess 317.0 → ~637 MiB); this WebKit
  renderer growth is documented as a limitation, and a 60-minute soak was not
  run.
- Cleanup: workspace reduced from 6,395,585,800 B (~5.96 GiB) to 806,369,972 B
  (769.0 MiB); `clean:cache` reported 5,764,760,191 B (5.37 GiB) of logical
  paths removed, `du -sb` delta 5,589,215,828 B (5.21 GiB). Release packages,
  evidence, docs, source, release binary, `node_modules` and `.sysroot/usr`
  were preserved; post-cleanup checksums and AppImage launch smoke passed.

## 12. Notes and limitations

- System-wide package installation/upgrade/uninstall via apt/dnf and Fedora
  host execution were not performed (no authorized sudo / RPM host);
  extract-and-run and extracted payload tests were used and are not claimed to
  be equivalent to system installation.
- External agent quota/auth/trust/plan blocks are recorded as BLOCKED, not
  failures of FrameBridge.
- HyperFrames/RAEA generated sample compositions contained no audio element, so
  their output MP4s are video-only; audio playback was verified with an AAC
  stereo fixture in all packages and with the Mech Pixel render.
- A 60-minute soak was not completed; a 15-minute (901.4 s, 85 cycles)
  repeated-action soak was run. It showed constant process/shell counts, clean
  cancellation and clean exit, but WebKitWebProcess PSS grew from ~317 MiB to
  ~637 MiB (total PSS 423 → 776 MiB after the first action cycle). This is
  documented honestly as a WebKitGTK renderer memory-growth observation; a
  longer soak would be required to determine whether it is cache/allocator
  behavior or a slow leak.
- Old v1.0.0 packages in `dist-packages/` and `dist-packages/stabilization/`
  are intentionally retained for rollback and are listed in
  `PERFORMANCE_AND_TESTS.md`; they should only be deleted on explicit approval.
- OpenCode free-model providers occasionally stalled mid-turn during test
  development; failed/superseded runs are preserved as
  `agents/hyperframes/report-*-run.json`. The final HF run
  (`agents/hyperframes/report.json`) and RAEA finish run
  (`agents/raea/finish-report.json`) are the accepted PASS evidence.
- AppImage FUSE was verified on this host; other hosts without FUSE 2 can use
  extract-and-run (`APPIMAGE_EXTRACT_AND_RUN=1` or
  `--appimage-extract-and-run`).
