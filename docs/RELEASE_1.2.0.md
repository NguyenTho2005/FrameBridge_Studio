# FrameBridge Studio `v1.2.0` Release Notes

Release date: 2026-12-21  
Application ID: `io.framebridge.ruststudio`  
Executable: `framebridge-rust-studio`

## Highlights
- **4th Independent Workspace — Video Editor (`Chỉnh sửa Video`)**: Lazy-loaded non-linear video editor (`React.lazy` + Rust `OnceLock`) with separate `video-editor/nle.db` schema v2, dedicated XDG caches, and `FRAMEBRIDGE_DISABLE_VIDEO_EDITOR=1` disable switch.
- **Universal Editor Tool API (`91` live `editor.*` tools)** + structured `schema_version: "1.0"` atomic transactions (`$ref:` / `$last_clip` chaining, optimistic `base_revision` checks, `correction_hints`, pre-edit checkpoints, rollback).
- **Auto-Generated Editor Skill & Universal Agent Auto-Onboarding**:
  - Live `UniversalCapabilityRegistry` and versioned `GeneratedEditorSkill` (`Minimal` / `Contextual` / `Full`) with zero drift and zero HyperFrames/RAEA leakage.
  - 6-step Agent Compatibility Wizard (`AgentCompatibilityWizard.tsx`) supporting Detected CLIs, Custom CLI, and Custom HTTP.
  - CLI bridge (`--nle-tools`, `--nle-capabilities`, `--nle-skill`, `--nle-exec`) and on-demand stdio MCP server (`--nle-mcp`).
  - Vietnamese and English greeting detection prevents unnecessary skill injection.
- **Core NLE Capabilities**: Multi-track integer-microsecond timeline, split/trim/ripple/roll/slip/slide, 33 original effects, 15 transitions, color grading + `.cube` LUTs, masking/chroma/luma key, Vietnamese Unicode text & SRT/VTT/ASS `libass` burn-in, silence/beat/scene detection, and FFmpeg export queue (MP4/MOV/WebM/MKV/GIF/MP3/WAV) with cancellation and `ffprobe` validation.
- **Zero Existing Workspace Regression**: Preserves Video Studio, Script Studio, Production Hub, HyperFrames, RAEA, Mech Pixel, `src-tauri/src/agents/*`, and existing `v1.1.0`/`v1.0.0` packages.

## Release Artifacts (`dist-packages/`)

| Artifact | Size | SHA256 |
| --- | ---: | --- |
| `framebridge-rust-studio_1.2.0_amd64.AppImage` | 162.85 MiB | `cc2b4967ee2793be71c3dd850d80dc6e1dc3eadb90425a9c21b2c29e43169d00` |
| `framebridge-rust-studio_1.2.0_amd64.deb` | 4.99 MiB | `fd16acac55cf439be05043c40ecf4e91145cca8d1792d7ab41a1232d54d49ae0` |
| `framebridge-rust-studio-1.2.0-1.x86_64.rpm` | 4.99 MiB | `8a330f1bd4437f5ff6ee62e8ccc22bccd79e6f414c69615d3bf070f2b28d960a` |

Checksums preserved in `dist-packages/SHA256SUMS` and `dist-packages/SHA256SUMS.1.2.0`. Rollback packages (`v1.1.0` and `v1.0.0`) remain intact in `dist-packages/`.
