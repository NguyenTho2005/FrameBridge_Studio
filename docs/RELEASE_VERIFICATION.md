# Release Verification — FrameBridge Studio `v1.4.0`

Application ID `io.framebridge.ruststudio`, executable `framebridge-rust-studio`, SQLite schema v4 (additive `tts_providers` & `project_voiceover_settings` tables), XDG dirs unchanged.

## Final Artifacts (`dist-packages/`)

| Artifact | Size | SHA-256 |
| --- | ---: | --- |
| `framebridge-rust-studio_1.4.0_amd64.AppImage` | 151,128,568 B (144.13 MiB) | `f436f433acf801e47dda1d0c5426067945a0607d0d308efede45da3a339f6fd8` |
| `framebridge-rust-studio_1.4.0_amd64.deb` | 5,641,694 B (5.38 MiB) | `a81fec27d984669d051dc70d873f008ac53e5ff0dd259bb392e2f2544c238feb` |
| `framebridge-rust-studio-1.4.0-1.x86_64.rpm` | 5,677,608 B (5.41 MiB) | `a33574abd95e559a4abdcb6aae02d557192bc6114022745288f154b5c6c5d94b` |

- AppImage optimization (`scripts/optimize-appimage.py`): `171,297,272 B` → `151,128,568 B` (**−11.77%**), **64 GStreamer plugins** retained (211 non-playback removed), `girepository-1.0` removed, 13 duplicate libs symlinked, 117 unneeded libs pruned (`34,345,676 B`), extracted payload `422,158,789 B`.
- RPM finalized using a temporary non-root `rpmbuild` + `liblua5.3-0` tool root (deleted immediately afterward; zero system packages modified).
- Old `1.3.1` packages removed from `dist-packages/`; `dist-packages/SHA256SUMS` regenerated.

## Verification Gates

| Gate | Status | Evidence |
| --- | --- | --- |
| `bash scripts/verify-release.sh` (version, checksums, desktop/AppStream) | `PASS` | All 3 packages print `framebridge-rust-studio 1.4.0`, `SHA256SUMS` OK, canonical `io.framebridge.ruststudio.desktop` & no legacy desktop entry |
| `python3 scripts/audit-linux-packages.py` | `PASS` | `docs/verification/v1.4.0/package-audit-1.4.0.json` — `noUserDataOrCredentialFiles: true`, `noBuildHostRuntimeDependency: true`, `canonicalDesktopAndAppStreamMetadata: true`, `requiredCodecPluginsPresentInAppImage: true`, `girepositoryRemoved: true` (zero TTS weights, Python venvs, or CUDA toolkits bundled) |
| `scripts/verify-appimage-playback.py` (`APPIMAGE_EXTRACT_AND_RUN=1`) | `PASS` | `docs/verification/v1.4.0/appimage-playback-report.json` — startup **129 ms**, `video_frames_changed_during_playback: true` (mean pixel diffs `14.846` / `17.493`), `timecode_advanced: true`, `no_gstreamer_errors: true`, `no_panic: true`, `graceful_shutdown: true` |
| Native WebKitGTK preview fix (`aeri` H.264, HyperFrames H.264+AAC, RAEA H.264+Opus) | `PASS` | Root cause: `nvh264dec` emitted `memory:CUDAMemory` without `libnvrtc.so`, failing `<conv2>` caps transform. Fixed via `GST_PLUGIN_FEATURE_RANK` in `src-tauri/src/lib.rs` (when unset; FFmpeg NVENC unaffected). All 3 videos play with zero `CUDAMemory`/`libnvrtc`/GStreamer errors. |
| AppImage CLI (`--version`, `--tts-tools`, `--tts-exec`) | `PASS` | `framebridge-rust-studio 1.4.0`, 27 tools, honest provider discovery (`zerotts: not_installed`, `edge-tts: ready`, `kokoro: missing_model`, `piper: not_installed`) |
| FUSE-mounted AppImage launch | `UNVERIFIED` | Tested with `APPIMAGE_EXTRACT_AND_RUN=1` in this environment |
| System-wide root DEB/RPM installation (`dpkg -i` / `rpm -i`) | `UNVERIFIED` | Not performed (no root package installation requested) |
| ZeroTTS live host synthesis | `BLOCKED` | ZeroTTS not installed locally on host |

## Cleanup

- Reproducible build caches before cleanup: `src-tauri/target` (`6.0G`), `dist` (`1.1M`).
- Safe cleanup removes `src-tauri/target/`, `dist/`, and temporary `/tmp/fb-*` test dirs while preserving `dist-packages/` (`155M`), `docs/`, `node_modules/`, `.sysroot/`, source code, git history, lockfiles, and all user projects/credentials/agents.
- See `docs/SUBTITLE_CLIPBOARD_E2E.md`, `docs/ZEROTTS_LIVE_VERIFICATION.md`, `docs/SUBTITLE_TO_VOICE_E2E.md`, `docs/ASS_RENDERING_COMPATIBILITY.md`, `docs/KARAOKE_SYNC_VERIFICATION.md`, `docs/HYPERFRAMES_VOICEOVER_E2E.md`, `docs/RAEA_VOICEOVER_E2E.md`, `docs/NLE_VOICEOVER_E2E.md`, and `docs/FULL_APPLICATION_REGRESSION.md` for full evidence.
