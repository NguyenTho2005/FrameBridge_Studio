# Full Application Regression (`v1.4.0`)

Verified on `framebridge-rust-studio` `1.4.0` preserving all pre-existing uncommitted v1.3.1 user changes (`attachments.rs`, `src/components/attachments/`, `docs/CHAT_ATTACHMENTS.md`, `docs/verification/v1.3.1/`).

## Automated Test Suites

| Suite | Status | Result |
| --- | --- | --- |
| TypeScript check (`./node_modules/.bin/tsc --noEmit`) | `PASS` | 0 errors |
| Vitest frontend + metadata + isolation (`./node_modules/.bin/vitest run`) | `PASS` | 14 test files, **32/32 passed** (including `scripts/release-metadata.test.mjs` for `1.4.0`) |
| Vite production build (`./node_modules/.bin/vite build`) | `PASS` | Built cleanly in 1.70 s (`VoiceSettingsTab` lazy chunk 13.96 kB) |
| Rust library unit/integration (`cargo test --lib`) | `PASS` | **77/77 passed** (9.13 s) |

## Feature Area Regression

| Area | Status | Notes |
| --- | --- | --- |
| Production Hub, Script Studio, Video Studio, NLE Video Editor | `PASS` | All existing modules, lazy routes, and isolation tests (`nle-isolation.test.mjs`, `review-isolation.test.mjs`) pass |
| HyperFrames & RAEA isolation | `PASS` | `engine-voiceover-e2e.json` + GSAP integrity unit tests pass |
| Attachments, clipboard & unrelated text inputs | `PASS` | All `attachments::tests` pass; NLE Media search paste remained normal |
| Media transport & preview error fix (`"Unable to play"`) | `PASS` | Fixed Linux `nvh264dec` `memory:CUDAMemory` `<conv2>` caps failure via `GST_PLUGIN_FEATURE_RANK` in `lib.rs`; hardened `media_transport.rs` (HTTP/1.1 keep-alive, CORS, CORP, 32 permits); surfaced real `HTMLMediaElement.error` + Retry in `VideoPreview.tsx`. Verified on user's `aeri` 54 s H.264 MP4, `hyperframes_narrated.mp4`, `raea_narrated.mp4` (H.264+Opus), and `verify-appimage-playback.py`. |
| AI Review & Self-Refinement (NLE + Video Studio) | `PASS` | All `video_editor::review::tests` and `studio_review::tests` pass |
| Terminal PTY (`portable-pty`) & file watcher (`notify`) | `PASS` | `terminal::tests` and `watcher::tests` pass |
| Universal Agent Manager, Custom Agents, MCP (152 tools) | `PASS` | `agents::*`, `modality::*`, `video_editor::ai::mcp::tests`, and live Codex `v0.179.0` `--tts-exec` call pass |
| EN/VI localization & Light/Dark/System themes | `PASS` | `src/i18n/translations.test.ts` and `reviewTranslations.test.ts` pass |
| Packaged AppImage CLI (`--version`, `--tts-tools`, `--tts-exec`) | `PASS` | `framebridge-rust-studio 1.4.0`, 27 TTS/subtitle tools, honest provider statuses |
| Screen/webcam/microphone recording | `UNSUPPORTED` | Not implemented |
| ZeroTTS live synthesis on host | `BLOCKED` | No local ZeroTTS installed |
| Wayland native clipboard/drag-and-drop | `BLOCKED` | No Wayland session active (`WAYLAND_DISPLAY` unset) |
