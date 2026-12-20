# FrameBridge Studio v1.1.0 Release Notes

Release date: 2026-12-20
Application ID: `io.framebridge.ruststudio`
Executable: `framebridge-rust-studio`
Version: `1.1.0`

FrameBridge Studio v1.1.0 is a maintenance and release-hardening update of the
Rust/Tauri 2 Linux edition. It keeps the existing layout, Neo-Brutalist /
rounded editorial design, SQLite persistence, private loopback media
transport, GStreamer/WebKitGTK playback, GSAP integrity pinning, and all
existing Production Hub, Video Studio, Script Studio, agent, skill, engine,
terminal, timeline and media features.

## What changed since 1.0.0

1. **Version visibility**
   - Settings → Storage shows `App Version: v1.1.0`.
   - A new top-bar **About** dialog shows the version, application ID,
     executable name, XDG data/config paths, detected render engines and
     license notice.
   - `framebridge-rust-studio --version` prints `framebridge-rust-studio 1.1.0`;
     `--help` prints usage. Both return without opening a window.
2. **Clean shutdown with active work**
   - Closing the window while an agent run, render job or integrated PTY
     terminal was active could leave child processes alive. Exit now cancels all
     registered agent runs, cancels active renders, shuts down every PTY tab,
     stops the project watcher, and waits briefly for process-group teardown.
   - Regression tests cover the agent, render and terminal cleanup APIs.
3. **Release hardening**
   - Version metadata updated consistently across Cargo, Cargo.lock (local
     package entry), package.json, Tauri config, AppStream metainfo (keeping
     the historical 1.0.0 release entry), package filenames and docs.
   - Added `scripts/verify-release.sh` for metadata, checksum and executable
     version verification.

## Backward compatibility and data safety

- SQLite schema stays at **version 2**; no migration or reset is required.
- Custom adapter manifest version stays **version 1**.
- Storage paths are unchanged:
  - `$XDG_DATA_HOME/framebridge-rust-studio/` (`~/.local/share/framebridge-rust-studio/`)
  - `$XDG_CONFIG_HOME/framebridge-rust-studio/` (`~/.config/framebridge-rust-studio/`)
- Secrets remain in the local `secrets.json` with `0600` permissions and are
  never bundled or exported in manifests.
- An isolated upgrade test seeded realistic 1.0.0 data (two projects, scripts
  and storyboards, profiles, custom manifest/engine, secrets, sessions and
  messages, render jobs, snapshots, skill source, layout/language/theme
  preferences and a custom preference key), upgraded to the 1.1.0 AppImage, and
  verified every table row and file hash was unchanged, `0600` was preserved,
  and no schema backup/migration was triggered. See
  [RELEASE_VERIFICATION.md](RELEASE_VERIFICATION.md).

## Release packages

All packages were built with `source scripts/build-env.sh && pnpm tauri build --bundles deb,rpm,appimage`
using the existing release profile (`lto = true`, `codegen-units = 1`,
`strip = "symbols"`, `panic = "abort"`, `opt-level = "s"`, `debug = false`).
GSAP `gsap-3.14.2.min.js` remains vendored with its pinned SHA-384 integrity.
The AppImage bundles GStreamer including `libgstapp.so` (`appsink`) and
`libgstlibav.so`.

| Package | Bytes | SHA-256 |
|---|---:|---|
| `dist-packages/framebridge-rust-studio_1.1.0_amd64.AppImage` | 170,129,912 | `9c26fac5eb26e2df968533c4d719450172e5ef559ffe1e4aac54355f83ed549c` |
| `dist-packages/framebridge-rust-studio_1.1.0_amd64.deb` | 4,500,966 | `c9a5863777e738e804d213014b0424afea12ac102b87a42733ceb0af7ff09e3a` |
| `dist-packages/framebridge-rust-studio-1.1.0-1.x86_64.rpm` | 4,510,420 | `c8c43bc3701a85c319094daec2cc8e9cd532ec53c1256bd9d63a98337a4335c1` |

`dist-packages/SHA256SUMS` lists the three 1.1.0 artifacts and passes
`sha256sum -c SHA256SUMS`. The previous v1.0.0 packages remain in
`dist-packages/` and `dist-packages/stabilization/` for rollback; historical
v1.0.0 checksums are preserved in `dist-packages/SHA256SUMS.1.0.0`.

### Package metadata and content audit

- DEB: package `frame-bridge-studio`, version `1.1.0`, architecture `amd64`,
  Installed-Size 9507 KiB; dependencies include `libwebkit2gtk-4.1-0`,
  `libgtk-3-0`, `librsvg2-2`, `libayatana-appindicator3-1`, `ffmpeg`.
- RPM: package `frame-bridge-studio`, version `1.1.0`, release `1`,
  architecture `x86_64`, installed size 9,658,193 bytes; requires
  `webkit2gtk4.1`, `gtk3`, `librsvg2`, `libayatana-appindicator-gtk3`.
- AppImage: 274 GStreamer plugin/module files including `libgstapp.so` and
  `libgstlibav.so`; executable payload x86-64 ELF, stripped; uncompressed
  AppDir size 494,004,003 bytes.
- No databases, secrets, API keys, project files, credentials, `node_modules`,
  debug artifacts, logs, screenshots, or test fixtures were found in any
  package. ELF build ID matches across the payload; Tauri adds small
  per-format bundle metadata (DEB/RPM payloads are byte-identical at 9,413,336
  bytes; AppImage payload is 9,451,961 bytes).
- No missing shared libraries and no `.sysroot` references. The committed
  release binary was built with standard toolchain paths; dependency source
  strings from the Rust cargo registry remain as compiler panic-location
  metadata (no project path or temporary build path, no credentials).

## Installation and upgrade

See [INSTALLATION.md](INSTALLATION.md). In short:

```bash
cd dist-packages
sha256sum -c SHA256SUMS
# DEB
sudo apt install ./framebridge-rust-studio_1.1.0_amd64.deb
# RPM
sudo dnf install ./framebridge-rust-studio-1.1.0-1.x86_64.rpm
# AppImage
chmod +x framebridge-rust-studio_1.1.0_amd64.AppImage
./framebridge-rust-studio_1.1.0_amd64.AppImage
```

Installing 1.1.0 over 1.0.0 preserves all user data in the unchanged XDG
directories. FrameBridge remains independent and does not modify HyperFrames,
RAEA, installed agents, skills, launchers, or desktop shortcuts.

## Verified integrations

See [RELEASE_VERIFICATION.md](RELEASE_VERIFICATION.md) for exact commands,
logs, evidence paths and PASS/BLOCKED/UNVERIFIED distinctions. Summary:

- OpenCode + HyperFrames: live generation, chat/continuation, streaming,
  model discovery/selection, manual model, skill selection, lint validation,
  draft/final renders, playback/seek, edit, cancellation and no orphan
  processes — PASS on the packaged 1.1.0 AppImage.
- RAEA: live generation of an animated 5 s composition, skill selection,
  edit, validation, draft/final renders, playback and seek — PASS after a
  follow-up agent edit corrected the initial composition's SVG/readability
  issues (initial failed render preserved in `agents/raea/report.json`; final
  PASS in `agents/raea/finish-report.json`).
- Custom CLI, JSON-RPC and HTTP SSE adapters: live chat, cancellation and
  recovery — PASS. PTY transport remains covered by the native terminal test
  and automated PTY suite.
- Codex live chat on the packaged build: PASS (`Xin chào!`).
- Antigravity, Gemini, Claude and xKiro: one live attempt each on the
  packaged build; external quota, trust, sign-in and paid-plan limits are
  reported honestly as BLOCKED/UNVERIFIED in the verification report.
- Mech Pixel independent skill workflow: PASS (custom `draw.js` board and
  headless HyperFrames render produced an original animated 360x640 5 s MP4
  with AAC audio).
- AppImage (direct FUSE and extract-and-run), DEB extracted payload and RPM
  extracted payload: launch, playback/audio, seek, settings engines, project
  media, clean exit, reopen persistence — PASS. System-wide DEB/RPM
  installation and Fedora-specific execution are UNVERIFIED (no authorized
  sudo/system installation or RPM-based host).

## Known limitations

- System-wide package installation, system uninstall/upgrade through
  `apt`/`dnf`, and testing on a Fedora host were not performed because this
  environment does not authorize sudo system modifications; packages were
  validated by metadata/payload inspection and extracted execution. User-data
  preservation on uninstall is guaranteed by the packages not owning XDG user
  data directories (verified by package content audit and docs).
- AppImage direct FUSE was tested on this host; other hosts still need FUSE 2
  or can use the documented extract-and-run fallback.
- Live runs of Antigravity, Claude, Gemini and xKiro depend on external
  account quota/authentication. Previous 1.0.0 live evidence is historical and
  not counted as 1.1.0 proof. Codex live chat passed on the packaged 1.1.0
  build, while model selection/manual-model UI verification was fully exercised
  with OpenCode.
- The 60-minute soak target was not reached; a 15-minute (901.4 s, 85 cycles)
  repeated-action session (project switching, playback/seek, dropdowns, agent
  switching and cancellation, terminal toggling, media selection, theme
  cycling) was run. It kept a constant 5-process tree and one PTY shell, had
  zero cancellation failures/leftovers and exited cleanly, but WebKitWebProcess
  PSS grew from ~317 MiB to ~637 MiB (total PSS 423 → 776 MiB after the first
  action cycle). This renderer memory growth is reported honestly as a
  limitation; a longer session cannot be claimed leak-free.
- The generated OpenCode HyperFrames/RAEA sample videos contain video streams
  only (no audio track because the generated compositions contained no audio
  element); audio playback was verified with a real H.264/AAC fixture in all
  three packages and with the Mech Pixel skill render (AAC stereo 48 kHz).
- Mech Pixel's independent renderer looks for `hyperframes` on PATH; on hosts
  where `/usr/bin/hyperframes` is the desktop app, use a headless CLI alias on
  PATH (as done in verification) or render the generated `out/index.html`
  through FrameBridge/HyperFrames CLI.
