# FrameBridge Studio v1.2.0 — Video Editor End-to-End Report

Date: 2026-12-21  
Version: `1.2.0` (`io.framebridge.ruststudio` / `framebridge-rust-studio`)

## Summary

| Suite | Passed | Failed | Ignored | Status |
| --- | ---: | ---: | ---: | --- |
| Rust unit tests (`lib`) | 45 | 0 | 0 | `PASS` |
| Rust binary tests (`main`) | 1 | 0 | 0 | `PASS` |
| Host E2E acceptance (`e2e_acceptance`) | 5 | 0 | 1 | `PASS` |
| Media transport (`media_transport`) | 1 | 0 | 0 | `PASS` |
| NLE agent onboarding (`nle_agent_onboarding`) | 3 | 0 | 1 | `PASS` |
| NLE 25-step acceptance (`nle_e2e_acceptance`) | 1 | 0 | 0 | `PASS` |
| NLE release E2E (`nle_release_e2e`) | 6 | 0 | 1 | `PASS` |
| PTY stream (`pty_stream`) | 1 | 0 | 0 | `PASS` |
| **Total Automated Rust** | **63** | **0** | **3** | **`PASS`** |
| Live External AI Agent (`codex`, full Scenario A + follow-up + Scenario B + MP4) | 1 | 0 | 0 | `PASS` |
| Live External AI Agent (`opencode`, onboarding probe) | 0 | 1 | 0 | `FAIL` (45s timeout) |
| Frontend TypeScript (`tsc --noEmit`) | 0 errors | 0 | 0 | `PASS` |
| Frontend Vitest (`vitest run`) | 25 (11 files) | 0 | 0 | `PASS` |
| Frontend Production Build (`vite build`) | clean (1.60s) | 0 | 0 | `PASS` |
| `cargo clippy --tests --locked` | exit 0 | 0 errors | 21 style warnings | `PASS` |

## Real Bugs Found & Fixed During Verification

1. **Vietnamese greeting skill leakage** (`src-tauri/src/video_editor/ai/agent_orchestrator.rs`): `is_simple_greeting` only matched ASCII `"xin chao"` and missed `"Xin chào"` with diacritics, causing Vietnamese greetings to inject the Contextual skill. Fixed by matching accented and unaccented Vietnamese greetings.
2. **Wrapped `{"op", "args"}` transactions from live `codex`** (`src-tauri/src/video_editor/transactions/mod.rs` & `skill_generator.rs`): Live `codex` wrapped Scenario A1 ops inside `"args": {...}` because `SkillTier::Contextual` lacked a flat JSON example. Fixed with `normalize_op`, camelCase/snake_case field aliases, and a compact flat example using `"EXAMPLE_PROJECT_ID"`.
3. **Regex/small-model placeholder copy risk** (`agent_orchestrator.rs`, `onboarding.rs`): Placed `Active Project Context` before the skill markdown example so real `project_id` and `base_revision` appear first.
4. **UI clipping in AI Video Agent panel & narrow preview controls** (`AgentEditorPanel.tsx`, `video-editor.css`): Caught visually via Xephyr screenshot review; fixed with `flex-wrap`, ellipsis truncation on the protocol chip, `flexShrink: 0` on the composer, and `@media (max-width: 1400px)` column tightening. Rebuilt all three `1.2.0` packages and re-verified Dark & Light screenshots visually.

## Feature-by-Feature NLE Test Matrix

| # | Area | Status | Evidence |
| --- | --- | --- | --- |
| 1 | Project management (CRUD, revisions, archive, `.fbnle` bundle) | `PASS` | `video_editor::storage::tests`, `nle_e2e_acceptance` |
| 2 | Media import (video, audio, image, GIF, SRT/VTT/ASS) | `PASS` | `nle_e2e_acceptance`, `nle_release_e2e` |
| 3 | Media relinking & missing detection | `PASS` | `video_editor::storage::tests::crud_recovery_relink_and_safe_cache_eviction` |
| 4 | Thumbnail & waveform generation | `PASS` | `nle_e2e_acceptance` |
| 5 | Proxy editing & transcoding | `PASS` | `video_editor::proxy`, `nle_e2e_acceptance` |
| 6 | Multi-track timeline, split, trim, ripple, roll, slip, slide | `PASS` | `video_editor::timeline::tests` |
| 7 | Undo / redo (bounded history + checkpoint restore) | `PASS` | `timeline::tests`, `transactions::tests`, `nle_release_e2e` |
| 8 | Transform, crop, flip, freeze, reverse, aspect ratios | `PASS` | `nle_e2e_acceptance`, Scenario A/B exports |
| 9 | Preview, playback, seeking, frame step | `PASS` | `video_editor::playback`, `media_transport` |
| 10 | Keyframes (Linear/Hold/EaseIn/Out/InOut/Bezier/Loop/SpeedRamp) | `PASS` | `video_editor::keyframes::tests` |
| 11 | 15 Transitions + handle validation | `PASS` | `video_editor::transitions::tests`, Scenario B 1s `crossDissolve` |
| 12 | 33 Original Effects | `PASS` | `video_editor::effects::tests::builds_filters_for_all_33_effects` |
| 13 | Color grading & `.cube` LUT validation | `PASS` | `video_editor::color::tests`, `apply_color_filter` presets |
| 14 | Masks (rect/circle/linear/polygon/bezier) & Chroma/Luma key | `PASS` | `video_editor::masking::tests` |
| 15 | Audio mixer, silence/beat detect, loudness, normalize | `PASS` | `e2e_export_format_matrix_and_local_analysis` (gaps at ~2s & ~6s detected) |
| 16 | Vietnamese Unicode text & SRT/VTT/ASS burn-in | `PASS` | `subtitles::tests`, `live-ai-short-frame.png` (`Xin chào Việt Nam`) |
| 17 | Original graphics/stickers & 10 templates | `PASS` | `graphics/catalog.ts`, `project/mod.rs` |
| 18 | Motion tracking (optional OpenCV `cv2`) | `BLOCKED` | Probe implemented honestly; `cv2` not required/installed |
| 19 | Optional AI models (Whisper/Piper/RVM/SAM2/Demucs/Real-ESRGAN/RIFE) | `BLOCKED` | Never bundled/auto-downloaded; `TOOL_UNAVAILABLE` returned honestly |
| 20 | Capture (mic/webcam/screen recording) | `BLOCKED` | Device probe implemented; live recording UI deferred |
| 21 | Direct AI Agent Editing (`codex` live) | `PASS` | `docs/verification/v1.2.0/live-agent-evidence.json` |
| 22 | Custom Agent auto-onboarding (`custom_cli`, `custom_http`, MCP) | `PASS` | `nle_agent_onboarding`, `nle_release_e2e` |
| 23 | Export matrix (MP4/MKV/MOV/WebM/GIF/MP3/WAV, portrait/square/landscape) | `PASS` | `e2e_export_format_matrix_and_local_analysis` |
| 24 | Cancellation & safe failure handling | `PASS` | `e2e_scenario_d_failures_security_and_cancellation` |
| 25 | Plugins (Manifest v1 sandbox) | `PASS` | `video_editor::plugins::tests` |
| 26 | Crash recovery & atomic autosave | `PASS` | `storage::tests`, `nle_e2e_acceptance` |
| 27 | Cache management (never deletes source media) | `PASS` | `e2e_stress_50_transactions_30_project_switches_and_cache_safety` |
| 28 | Optional collaboration | `UNVERIFIED` | Disabled-by-default config only; no live cloud backend configured |
| 29 | Live 2-hour continuous soak test | `UNVERIFIED` | Bounded 50-switch & 50-TX stress tests run instead |
| 30 | System-wide `sudo` DEB/RPM install & upgrade | `UNVERIFIED` | Extracted package launches tested; no unauthorized `sudo` run |

Note: FrameBridge Studio `v1.2.0` provides an original, independent NLE workflow and does **not** claim full commercial CapCut feature parity.
