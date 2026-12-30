# FrameBridge Studio v1.8.0 Verification Report

Date: 2026-12-30  
Platform: Linux x86_64  
Version: `1.8.0` (application ID: `io.framebridge.ruststudio`)

## Summary of Upgrades

1. **Q&A intent & edit-verb routing:** Added `isInformationalQuestion()` in frontend (`src/lib/studioIntent.ts`) and backend (`src-tauri/src/agents/runner.rs`, `src-tauri/src/commands/agents.rs`) so Vietnamese/English questions without `?` (e.g. `"hiện tại zeroTTS có bao nhiêu voice trong máy tội"`) no longer trigger false `source_unchanged` failures in Full Access. Added bare `"thay "` / `"replace "` edit verbs.
2. **ZeroTTS built-in voice UI sync:** Unified `discover_zerotts_builtin_voices()` and added `list_merged_audio_voices()` in `src-tauri/src/audio_studio/storage.rs` so all 8 built-in ZeroTTS voices (`maichi`, `baotrang`, `kimoanh`, `giahuy`, `huuduc`, `quangminh`, `tiendat`, `hamy`) appear automatically in Audio Studio → Voice Library and `audio.list_voices`, with Vietnamese descriptions, `built-in` badges, delete protection, and 1-click **Set Default / ★ Default**.
3. **Live render progress & RAEA x264 CRF 8 fallback:** Added `src/lib/renderProgress.ts` (frame `X/Y`, %, ETA, elapsed timer inside Preview's render badge) and automatic chunked-PNG (250 frames/chunk) + FFmpeg `libx264 -crf 8 -preset slow -pix_fmt yuv420p -movflags +faststart` fallback when RAEA Final fails solely due to dark-region compression `blocks` errors (`raea_master_x264_fallback`, default `true`). Fixed `Send` compatibility on the `tokio::select!` cancellation branch in `src-tauri/src/engines/raea.rs`.
4. **Long-session UX & notifications:** Added `H:MM:SS` elapsed run timer, live context-window `% ctx` badge from ACP/Codex usage events (`src/lib/agentRuns.ts`, `AgentPanel.tsx`), and native desktop notifications (`send_desktop_notification`, controlled by `desktop_notifications`, disabled via `FRAMEBRIDGE_NO_NOTIFY=1` in tests).
5. **RAEA Quick Frame still preview:** Added `render_preview_frame` (`raea render --frame N -o <previews_dir>/still_<pid>_<frame>.png`) with a `<Camera />` button in Preview's bottom transport bar and `"Quick Frame"` in the empty preview state, leaving `.preview-actions` coordinates untouched.
6. **WebKitGTK long-session memory hygiene:** Wrapped `AgentMarkdown` in `React.memo` and wired `reclaimIdleMemory()` on failed renders alongside the existing bounded message slice.

## Automated Tests & Build Checks

| Check | Result |
| --- | --- |
| `tsc --noEmit` | 0 errors |
| Vitest (`pnpm test`) | 20 files / 74 passed |
| `vite build` | OK (`2.00s` standalone; bundled cleanly in `tauri build`) |
| `cargo test --manifest-path src-tauri/Cargo.toml` | **207 passed; 0 failed; 7 ignored** (6 pre-existing warnings) |
| Release binary `ldd` check | `LDD_CLEAN` (no `.sysroot` or `not found`) |
| Release binary `readelf -d` check | `NO_RPATH` |
| `bash scripts/verify-release.sh` | `[verify-release] release 1.8.0 verified` |

## Release Packages (`dist-packages/v1.8.0/linux/`)

| Artifact | Size | SHA-256 |
| --- | ---: | --- |
| `framebridge-rust-studio_1.8.0_amd64.AppImage` | 151,693,816 B (145M) | `ba11b0c3ebaa8832c790026a2fc338c4565d54ed02cd4d8de44255da99a3abd2` |
| `framebridge-rust-studio_1.8.0_amd64.deb` | 5,198,540 B (5.0M) | `a244c74c4b786c1aeebbb78b1e3dafe500502cec0b2ff26150cd0680aa743b0c` |
| `framebridge-rust-studio-1.8.0-1.x86_64.rpm` | 6,862,071 B (6.6M) | `c48a45d1b4541c16ac3cedb397bc22120310dd7a70072e24d152a30016d46a7a` |

AppImage optimization (`scripts/optimize-appimage.py`): 172,374,520 B → 151,693,816 B (**−12.0%**, 64 GStreamer plugins kept, 211 removed, 117 unneeded libs removed, 13 duplicate libs symlinked, canonical `io.framebridge.ruststudio.desktop` symlink verified).

## Live Desktop E2E Verification (`FRAMEBRIDGE_NO_NOTIFY=1`, isolated Xephyr `:218`–`:222`)

| Suite | Display | Result | Notes |
| --- | --- | --- | --- |
| **E2E 1** (`e2e_v180_features.py`: Voice Library sync, Quick Frame, Q&A without `?`) | `:218` | **PASS** (visually verified) | All 8 built-in ZeroTTS voices (`maichi`, `baotrang`, `kimoanh`, `giahuy`, `huuduc`, `quangminh`, `tiendat`, `hamy`) rendered with Vietnamese descriptions and lime `built-in` badge (delete buttons hidden; Tesseract OCR missed text on lime pill background, verified visually in `audio-voices.png` and `audio-voices-default.png`). Clicking **Set Default** on `quangminh` switched it to `★ Default` and persisted `default_voice_id == "quangminh"`. **Quick Frame** rendered `still_e2e-v180_0.png` (37,856 B, 4.53 s) with `Still @ 00:00.00 ×` overlay. Q&A `"hiện tại zeroTTS có bao nhiêu voice trong máy tội"` (no `?`) completed in 22.24 s (`status: "completed"`, 0 approval popups), listed all 8 voices and default `quangminh`, and logged `[agent usage] ... used: 30405, size: 1048576` (~3% ctx). |
| **E2E 2** (`e2e_v170_toggle.py`: Full/Safe pill toggle, Settings row alignment, `+` button) | `:219` | **PASS** (4/4) | `toggle_off_persisted`, `toggle_on_persisted`, `new_session_btn_at_595_97`, `clean_exit`. |
| **E2E 3a** (`verify-soft-neo-agents.py` matrix, solo run) | `:220` | **PASS** (4/4, 33 s) | `custom_cli`, `custom_rpc`, `custom_http`, `agy` all `PASS` (`completed`). Initial parallel run collided with X11/single-instance focus and was rerun cleanly solo. |
| **E2E 3b** (`verify-soft-neo-agents.py --check-custom-cli-filesystem`) | `:221` | **PASS** | `ambient credential isolated explicit mapping available filesystem isolated`. |
| **E2E 4** (`e2e_v180_packages.py`: genuine WAL v6 → v7 upgrade) | `:222` | **PASS** (3/3) | DEB, RPM, and AppImage all exited `0` with `hadWalBefore: true`, `schemaVersion: 7`, `hasV7Table: true`, `integrity: "ok"`, `sentinel: "preserved"`, `walSentinel: "from-wal"`, and `backupCreated: true`. |

Note: All E2E runs used isolated XDG profiles and read-only ZeroTTS runtime symlinks (`?mode=ro` on `audio_models`). The user's live profile (`/home/tho/.local/share/framebridge-rust-studio/`) and active processes were untouched.
