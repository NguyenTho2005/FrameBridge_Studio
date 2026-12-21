# Package Size & Performance Optimization Report (`v1.3.0` Release Candidate — final stabilization)

Date: 2026-12-21. Scope: optimize disk footprint, package size, startup and runtime behavior without
removing working features. Application identity (`io.framebridge.ruststudio`,
`framebridge-rust-studio`), XDG user-data paths, credentials, projects and rollback packages are
preserved. Raw final evidence: `docs/verification/final/`.

Status remains **Release Candidate**: mandatory live paths that are blocked by external accounts or
missing host authorization are listed in `RELEASE_VERIFICATION.md`. HyperFrames live E2E, multimedia
regression and desktop metadata are now **PASS** (details below).

## 1. Pre-optimization baseline

| Item | Baseline |
| --- | ---: |
| Rust release binary (`opt-level="s"`, fat LTO, codegen 1, strip symbols, panic abort) | 12,796,952 B |
| AppImage (full Tauri media framework, pre-optimization RC) | 171,424,248 B (163.48 MiB) |
| AppImage extracted payload (full GStreamer) | 497,388,942 B (474.35 MiB) |
| DEB (pre-optimization) | 5,973,576 B; `Installed-Size` 12,812 KiB |
| RPM (pre-optimization) | 5,975,480 B |
| Frontend `dist/assets` | 1,007,109 B raw / 276,968 B gzip (15 files) |
| Project directory (start of optimization task) | ~1.20 GiB |

The largest files in the full AppImage were WebKit/JavaScriptCore/ICU (~153 MiB), 275 GStreamer
plugins (~28 MiB), `libavcodec/libavfilter/libavformat` (~32 MiB), `libcodec2` (~17 MiB), `libx265`
(~16 MiB), `libflite*` (~17 MiB), plus `girepository-1.0` typelibs (~6.8 MiB).

## 2. Optimizations applied (final stabilization)

### 2.1 Rust release profile
- `src-tauri/Cargo.toml`: `opt-level = "z"` with existing fat LTO, `codegen-units = 1`,
  `strip = "symbols"`, `panic = "abort"`, `debug = false`.
- Final release binary: **11,664,376 B** vs 12,796,952 B baseline (**−1,132,576 B, −8.85%**).
  (+576 B vs the earlier RC binary due to HyperFrames CLI detection/fallback fixes in this pass.)
- No dependency was removed for size; all workspaces, agents, NLE and engines remain linked.

### 2.2 Frontend bundle
- Production bundle remains minimal: lazy-loaded workspaces/review panels (React, xterm, icons
  chunks), esbuild/CSS minification, no source maps. Total **1,007,109 B raw / 276,968 B gzip**
  across 15 files; main `348,429 B / 105,832 B gzip`; `ReviewPanel` 28,258 B / 7,463 B gzip;
  `StudioReviewPanel` 33,892 B / 8,866 B gzip; `VideoEditorWorkspace` 142,678 B / 41,023 B gzip.
  Unchanged by this pass.

### 2.3 AppImage optimizer (`scripts/optimize-appimage.py`)
Tauri `bundleMediaFramework` copies all 275 system GStreamer plugins and the full `libav*` closure.
FrameBridge previews local media through WebKitGTK/GStreamer, while NLE export uses the external
system `ffmpeg`. The optimizer now:

1. Keeps a curated **64**-plugin local playback subset: coreelements, playback, app/appsink, typefind,
   autodetect, audio/video converters/rate/scale/parsers, volume, pango, subparse/subenc,
   gtk/gdkpixbuf/opengl/x11/xv sinks, pulseaudio/alsa, gio, tauriasset, image codecs, id3/audio FX,
   compositor/crop/alpha/deinterlace/subtitles, AND the codec plugins required to preserve **all**
   previously working formats:
   - `libgstopenh264.so` (H.264), `libgstfaad.so` (AAC), `libgstvpx.so` (VP8/VP9),
     `libgstopus.so`/`libgstopusparse.so` (Opus), `libgstvorbis.so` (Vorbis),
     `libgstflac.so` (FLAC), `libgstmpg123.so` (MP3), `libgstwavparse.so` (WAV),
     `libgstisomp4.so`/`libgstmatroska.so`/`libgstogg.so` (MP4/MOV/MKV/WebM/Ogg),
     `libgsttheora.so` (Theora);
   - **restored in stabilization:** `libgstde265.so` (H.265/HEVC), `libgstaom.so` (AV1),
     `libgstlibav.so` + its `libavcodec/libavformat/libavfilter/libavutil/libswscale/libswresample`
     closure (ProRes and broad FFmpeg-backed decoding), and `libgstdebugutilsbad.so` (`fakevideosink`
     used by WebKit's audio-only preview path).
   - The first optimization removed these codecs and a native-app regression test caught black
     video for HEVC/AV1/ProRes; they were restored. Working features take priority over size.
2. Removes **211** non-playback plugins (capture, RTP/WebRTC/RTSP/HLS/DASH, hardware codecs, trackers,
   MIDI, debug visualizers, exotic containers, TTS/flite plugins) and GIR typelibs (`girepository-1.0`,
   6.8 MB).
3. Replaces identical shared-library copies with relative symlinks (**13** files).
4. Recomputes the ELF `DT_NEEDED` closure from remaining binaries/plugins/modules and removes
   **117** unreferenced libraries (**34,345,676 B**) — both smaller and safer than before because
   codec-required libraries are now retained.
5. Canonicalizes desktop integration: renames Tauri's productName desktop entry
   (`FrameBridge Studio.desktop`) to `io.framebridge.ruststudio.desktop`, replaces the root symlink,
   and installs `usr/share/metainfo/io.framebridge.ruststudio.metainfo.xml` (the AppImage bundler
   omitted metainfo; DEB/RPM already had it). Desktop entry categories normalized to
   `AudioVideo;Video;`.
6. Repacks with `appimagetool` using zstd compression level 22 (`-n`), then checks `--version`.

### 2.4 DEB / RPM metadata finalizer (`scripts/finalize-linux-packages.py`)
Tauri 2.13.1 always names the Linux desktop file `{productName}.desktop`; it cannot be configured to
use the application identifier. The finalizer:

- extracts DEB, renames the desktop entry to `io.framebridge.ruststudio.desktop`, recomputes
  `DEBIAN/md5sums`, and repacks with gzip (`dpkg-deb --root-owner-group -Zgzip`);
- extracts the RPM payload, renames the same entry, normalizes modes, regenerates a spec preserving
  package name `frame-bridge-studio`, version/release, summary/description/license and all runtime
  `Requires` (`gtk3`, `libayatana-appindicator-gtk3`, `librsvg2`, `webkit2gtk4.1`,
  `libgtk-3.so.0()(64bit)`, `libwebkit2gtk-4.1.so.0()(64bit)`), and rebuilds the RPM with rpmbuild
  (gzip payload, no signature, no scripts);
- **does not change** package names, versions, binary names, application identifier, dependencies
  or upgrade paths. Product name remains "FrameBridge Studio" on the desktop/menus.

### 2.5 Compression / metadata repack results
- DEB: stock Tauri build 5,490,326 B → final **5,297,662 B** (−192,664 B, −3.51%).
- RPM: stock Tauri build 5,495,126 B → final **5,330,849 B** (−164,277 B, −3.04%).
- AppImage: stock full-framework build 170,985,976 B → optimized **150,813,176 B** (−20,172,800 B,
  −11.80%). Relative to the earlier pre-optimization RC (`171,424,248 B`) this is −12.02%.

## 3. Final sizes vs original pre-optimization baseline

| Artifact / metric | Original pre-opt baseline | Final optimized | Change |
| --- | ---: | ---: | ---: |
| AppImage compressed | 171,424,248 B | **150,813,176 B** (143.83 MiB) | −20,611,072 B (−12.02%) |
| AppImage compressed vs final stock build (170,985,976 B) | 170,985,976 B | **150,813,176 B** | −20,172,800 B (−11.80%) |
| AppImage extracted / installed | 497,388,942 B (474.35 MiB) | **421,380,083 B** (401.86 MiB) | −76,008,859 B (−15.28%) |
| DEB compressed | 5,973,576 B | **5,297,662 B** | −675,914 B (−11.32%) |
| DEB compressed vs final stock build (5,490,326 B) | 5,490,326 B | **5,297,662 B** | −192,664 B (−3.51%) |
| DEB `Installed-Size` | 12,812 KiB | **11,706 KiB**; payload 11,909,319 B | −1,106 KiB (−8.63%) |
| RPM compressed | 5,975,480 B | **5,330,849 B** | −644,631 B (−10.79%) |
| RPM compressed vs final stock build (5,495,126 B) | 5,495,126 B | **5,330,849 B** | −164,277 B (−3.04%) |
| RPM extracted regular-file payload | ~12.0 MB | **11,909,319 B** | payload identical to DEB |
| Rust release binary | 12,796,952 B | **11,664,376 B** | −1,132,576 B (−8.85%) |
| Frontend `dist/assets` | 1,007,109 B / 276,968 B gzip | unchanged | 0 |
| AppImage GStreamer plugins | 275 | **64 kept, 211 removed** | codec subset restored |
| AppImage GIR typelib dir | 6.8 MiB | removed | −6.8 MiB |

Final package checksums (`dist-packages/SHA256SUMS`, `SHA256SUMS.1.3.0`):

- `framebridge-rust-studio_1.3.0_amd64.AppImage` — `bbe4247e1bea9d27de82b03ac44f865b978a7897ec29d86586408166312741be`
- `framebridge-rust-studio_1.3.0_amd64.deb` — `de245b11f55e0c10f54990e0a48848cc9564780282e438ec9858d0a9fd2c75d4`
- `framebridge-rust-studio-1.3.0-1.x86_64.rpm` — `ca93bfb73e5066f838be3f1fb420cd849d5305adc9a2938360ee9b638e7b9823`

## 4. Multimedia regression before / after pruning

Original full-bundle baseline: `framebridge-rust-studio_1.2.0_amd64.AppImage` (same 275-plugin full
media framework; extracted payload tested under native Xephyr with isolated XDG profiles).
Optimized final: final AppImage run from the real package (`APPIMAGE_EXTRACT_AND_RUN=1`) with
`scripts/verify-multimedia-native.py`; native video decoding checked by real preview-frame pixel
changes, audio by live PulseAudio/PipeWire sink inputs, plus audio-only inline players and native
seek.

| Capability | Original full bundle | Final optimized | Evidence |
| --- | --- | --- | --- |
| H.264 / AAC (MP4/MOV/MKV) | PASS | **PASS** | native frames + audio sink |
| H.265 / HEVC (MP4) | PASS | **PASS** (restored `libgstde265`/libav closure) | native frames + audio |
| AV1 (MP4) | PASS | **PASS** (restored `libgstaom`/libav closure) | native frames + audio |
| VP8 / VP9 (WebM) | PASS | **PASS** | native frames + audio (Opus) |
| Opus (WebM/MKV/audio) | PASS | **PASS** | native frames + audio sink |
| MP3 (MP4 + audio-only) | PASS | **PASS** | native frames + audio + inline player progress |
| WAV/PCM (MOV + audio-only) | PASS | **PASS** | native frames + audio + inline player progress |
| FLAC (MKV + audio-only) | PASS | **PASS** | native frames + audio + inline player progress |
| AAC audio-only (M4A) | PASS | **PASS** | inline `<audio>` progress + Pulse stream |
| Vorbis (OGG/MKV) | PASS | **PASS** | native layout/audio; audio-only OGG progress |
| MOV container | PASS | **PASS** | H.264/AAC, ProRes, PCM MOV fixtures |
| MKV container | PASS | **PASS** | H.264/AAC, Opus, FLAC, Vorbis MKV fixtures |
| WebM container | PASS | **PASS** | VP8/Opus, VP9/Opus fixtures |
| MP4 container | PASS | **PASS** | H.264/AAC, HEVC/AAC, AV1/AAC fixtures |
| ProRes (MOV) | PASS | **PASS** (restored `libgstlibav` + libav closure) | native frames decoded |
| Preview playback | PASS | **PASS** | native Video Studio preview; HyperFrames output preview (FUSE) |
| Audio playback | PASS | **PASS** | PulseAudio/PipeWire streams + native inline controls |
| Timeline seeking | PASS (same UI, prior suite) | **PASS** | native seek changed frame (diff 18.36), UI `00:01.05`; FUSE preview seek `00:01.04` |
| Media import / probe | unaffected (system FFmpeg) | **PASS** | `media_pipeline_regression`: asset metadata, 1.5 s, 640×360, thumbnail + waveform caches |
| Frame extraction | unaffected | **PASS** | native preview thumbnails + extracted JPEG from imported media |
| Proxy generation | unaffected | **PASS** | H.264 proxy + reverse proxy generated/probed |
| Waveform generation | unaffected | **PASS** | 240 real peaks from audio/video streams |
| Export (MP4 H.264/AAC + text) | unaffected | **PASS** | `media_pipeline_regression` 136,240 B export; live NLE/RAEA/HyperFrames exports |
| Hardware acceleration | host-dependent | **PASS (where supported)** | probe lists NVENC h264/hevc verified; real NVENC export completed (217,659 B); VAAPI/AV1-NVENC not available on host |
| Screen recording | not implemented | **UNSUPPORTED** | no recording pipeline/UI; capability probe only reports availability |
| Webcam recording | not implemented | **UNSUPPORTED** | `/dev/video0,1` probed only |
| Microphone recording | not implemented | **UNSUPPORTED** | PulseAudio sources probed only |

Final native matrix results: all 13 requested video formats/containers **PASS** (decoded frames +
active audio stream); all 5 audio-only fixtures **PASS**; native seek **PASS**; zero UI codec errors
and no missing-plugin warnings (`docs/verification/final/multimedia-native-report.json`).

## 5. Desktop integration result

- Canonical desktop entry: `/usr/share/applications/io.framebridge.ruststudio.desktop` in DEB, RPM
  and AppImage (root symlink `io.framebridge.ruststudio.desktop` in AppImage); legacy
  `FrameBridge Studio.desktop` absent.
- `Name=FrameBridge Studio`, `Exec=framebridge-rust-studio %U`, `Icon=framebridge-rust-studio`,
  `StartupWMClass=framebridge-rust-studio`, `Categories=AudioVideo;Video;` (no duplicate main
  category hint); `desktop-file-validate` clean; AppStream metainfo present in all three packages
  with matching `<launchable type="desktop-id">io.framebridge.ruststudio.desktop</launchable>`;
  `appstreamcli validate --no-net` succeeds (only informational developer-info-missing).
- Launcher behavior: `gtk-launch io.framebridge.ruststudio` under isolated Xephyr with package
  `usr/share` + `usr/bin` on env resolved the desktop id and mapped the native FrameBridge window
  for both DEB and RPM (`docs/verification/final/desktop-launcher/`).
- Upgrade compatibility: isolated root installs (dpkg `--root --force-not-root --force-depends`
  and rpm `--root --nodeps`) upgraded 1.2.0 → 1.3.0; old `FrameBridge Studio.desktop` was removed
  and canonical `io.framebridge.ruststudio.desktop` installed; package name `frame-bridge-studio`,
  version and binary name unchanged.

## 6. HyperFrames / agent / packaging verification summary

- **HyperFrames headless CLI recovered** without touching `/usr/bin/hyperframes` or `/opt/hyperframes`:
  auto-detection now checks the official desktop-bundled agent CLI wrapper
  (`~/.config/HyperFrames/agent-cli/bin/hyperframes`, v0.10.28) in addition to `PATH`,
  `FRAMEBRIDGE_HYPERFRAMES_CLI` and project `node_modules/.bin`; the wrapper is also added to the
  enriched child PATH. GUI launcher `/usr/bin/hyperframes` remains distinct and unused for renders.
- Live HyperFrames E2E (Codex `gpt-6.2-sol`) **PASS** (154.92 s): AI generation → validation
  (HyperFrames lint passed) → draft render → preview → multimodal review (7 attachments; magenta
  background, mustard rectangle and title recognized) → autonomous coding-agent refinement
  (`#FF00FF` → `#D651D6`, saturation 0.9553 → 0.7061, all target findings resolved, validated and
  accepted) → revised render → before/after comparison (mean abs pixel diff 37.258, 91.8% pixels
  changed) → final MP4 export (2.0 s, 640×360 H.264) → revert restores generated source.
  Evidence: `docs/verification/v1.3.0/live-hyperframes-generation-review-refinement.json`.
- Packaged AppImage binary `--studio-exec` auto-detected the HyperFrames CLI, validated lint, and
  produced a real draft render; FUSE direct launch + HyperFrames preview playback/seek **PASS**
  (`docs/verification/final/fuse-hyperframes-preview/`).
- Live agent conversations: Codex, OpenCode, Antigravity and Gemini passed model catalog + chat
  (OpenCode 591, Codex 9, Antigravity 23, Gemini 6 entries); Codex passed NLE onboarding edit/
  rollback, natural-language advanced keyframes, NLE review/refine, RAEA review/refine, HyperFrames
  full E2E; OpenCode and Antigravity generated valid HyperFrames compositions that lint-passed and
  rendered (OpenCode generated 10 s instead of requested 5 s; Antigravity generated 5 s); xKCode is
  blocked by provider paid-plan entitlement; Claude Code is signed out. Details:
  `docs/RELEASE_VERIFICATION.md`.

## 7. Verification and cleanup

- Automated: Rust **91 passed / 0 failed / 7 ignored** (61 lib, 1 main, 5 e2e_acceptance,
  1 media_pipeline_regression, 1 media_transport, 11 nle_advanced_contract, 3 nle_agent_onboarding,
  1 nle_e2e_acceptance, 6 nle_release_e2e, 1 pty_stream; 7 ignored = 3 live review + 4 historical
  live agent tests); frontend 29 tests pass; `pnpm typecheck` + `pnpm build` pass.
- Live runs: 3/3 live review tests PASS separately (NLE, RAEA, HyperFrames); Codex live NLE
  onboarding/rollback and advanced keyframes PASS; live agent chat matrix PASS for Codex/OpenCode/
  Antigravity/Gemini; xKCode provider-entitlement blocked; Claude signed out.
- Packages: `verify-release.sh` PASS (version, checksums, DEB/RPM/AppImage executable versions,
  canonical desktop entry + AppStream metadata); `audit-linux-packages.py` all checks true
  (`docs/verification/final/package-audit.json`); extracted DEB/RPM/AppImage native review smokes
  PASS; AppImage FUSE direct launch PASS; desktop launcher `gtk-launch` PASS for DEB/RPM.
- Cleanup and final project size: updated in `DISK_CLEANUP_REPORT.md`.
