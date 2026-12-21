# Video Editor Feature Matrix — FrameBridge Studio (`1.2.0`)

Status values: `IMPLEMENTED`, `VERIFIED`, `FAILED`, `BLOCKED`, `UNSUPPORTED`, `PLANNED`.

| Area | Feature | Status | GUI | Tool API | Notes |
| --- | --- | --- | --- | --- | --- |
| Isolation | 4th tab `Video Editor` / `Chỉnh sửa Video`, lazy chunk, `OnceLock` backend | VERIFIED | Yes | N/A | Idle PSS +7.45 MiB, disabled switch verified |
| Isolation | Separate `nle.db` v2, XDG caches, preserved `v1.1.0` packages | VERIFIED | Yes | Yes | `v1.1.0` SHA256SUMS restored |
| AI Editing | Collapsible AI Agent Chat panel (7 modes, 4 permission policies, selective context, auto-protocol badge, skill viewer, change review, checkpoints) | VERIFIED | Yes | Yes | Consumes existing Universal Agent Manager; supports CLI + `custom_http` |
| AI Editing | Universal Editor Tool API (91 `editor.*` tool schemas) | VERIFIED | Partial | Yes | Machine-readable catalog + dispatcher |
| AI Editing | Auto-generated Editor Skill (`Minimal` / `Contextual` / `Full`) + Universal Capability Registry | VERIFIED | Yes | Yes | Zero drift vs Tool API; zero injection on greetings; zero HyperFrames/RAEA leakage |
| AI Editing | 6-step Agent Compatibility Wizard & Auto-Onboarding Probe (Step 4 read + Step 5 reversible edit + rollback) | VERIFIED | Yes | Yes | Unknown `custom_cli` adapter PASS; live `codex` PASS (read 15.3s, edit 9.0s, rollback=true) |
| AI Editing | Structured Transactions (`schema_version: "1.0"`, `$ref:`/`$last_clip`, `base_revision`, `correction_hints`, ordinary-model aliases, atomic commit & rollback) | VERIFIED | Yes | Yes | `create_captions`, `apply_color_filter`, `export_video` confirmation gate |
| AI Editing | Local CLI bridge (`--nle-tools`, `--nle-capabilities`, `--nle-skill`, `--nle-exec`) | VERIFIED | N/A | Yes | Works for PTY/shell/custom CLI agents |
| AI Editing | On-demand stdio MCP server (`--nle-mcp`, JSON-RPC 2.0) | VERIFIED | N/A | Yes | Tested `initialize`, `tools/list`, `tools/call` |
| AI Editing | Live External AI Agent (`opencode` probe) | FAILED | Yes | Yes | Authenticated, but timed out at 45s on both read & edit probes |
| AI Editing | Local deterministic planner (silence cut, 9:16 short, VI subtitles, color, beats) | VERIFIED | Yes | Yes | Works offline without API keys |
| Projects | Create/open/save/autosave/duplicate/rename/archive/delete/bundle/revisions/checkpoints/recovery | VERIFIED | Yes | Yes | Atomic writes & recovery snapshots |
| Media | Video/audio/image/GIF/SRT/VTT/ASS/folder import, metadata, thumbnails, waveforms, proxy, extract, transcode | VERIFIED | Yes | Yes | FFmpeg/FFprobe backed |
| Capture | Mic/webcam/screen recording | BLOCKED | Probe only | No | Device probe implemented; live capture UI deferred |
| Timeline | Multi-track, split/trim/ripple/roll/slip/slide, snap, markers, in/out range, context menu, command palette, compound clips, undo/redo | VERIFIED | Yes | Yes | Integer `TimeUs` precision |
| Transform | Position/scale/rotation/anchor/opacity/crop/flip/freeze/reverse/blend/aspect ratios | VERIFIED | Yes | Yes | Real preview + export |
| Effects | 33 original parameterized effects across Blur/Retro/Distortion/Glitch/Light/Motion/Cinematic/Stylized/Particles | VERIFIED | Yes | Yes | All 33 verified to build FFmpeg filters |
| Transitions | 15 original transitions with handle validation | VERIFIED | Yes | Yes | FFmpeg `fade`/`xfade` mapping |
| Color | Exposure/contrast/sat/temp/tint/highlights/shadows/whites/blacks/sharpen/vignette/wheels/curves/LUT + scopes + before/after | VERIFIED | Yes | Yes | `.cube` LUT validation verified |
| Masking | Rect/Circle/Linear/Polygon/Bezier + feather/expand/invert + Chroma/Luma key | VERIFIED | Yes | Yes | Preview + FFmpeg export |
| Audio | Volume/pan/fade/EQ/compressor/denoise/voice enhance/LUFS/normalize/pitch/ducking/beat detect/silence detect | VERIFIED | Yes | Yes | FFmpeg + Web Audio mixer |
| Text & Subs | Vietnamese Unicode text, animations, SRT/VTT/ASS import/export, `libass` burn-in | VERIFIED | Yes | Yes | Verified with Vietnamese diacritics in MP4 |
| Graphics | 7 original SVG stickers/shapes/lower-thirds/progress/countdown/stamp | IMPLEMENTED | Yes | Partial | Zero copied CapCut assets |
| Templates | 10 original templates + custom save/delete | VERIFIED | Yes | Yes | Seeded in `nle.db` |
| Tracking | Optional OpenCV (`cv2`) probe + `MotionTrackPath` keyframe applicator | IMPLEMENTED | API/Backend | Yes | Honest `available`/`not_installed` probe |
| Optional AI Models | Whisper/Piper/RVM/SAM2/Demucs/Real-ESRGAN/RIFE | BLOCKED | Status UI | Honest error | Optional weights never bundled/auto-downloaded |
| Export | MP4/MOV/WebM/MKV/GIF/Audio-only/Image-seq/Transparent, HW probe, cancel, `ffprobe` verify | VERIFIED | Yes | Yes | Real MP4 + cancel test passed |
| Plugins | Manifest v1 validator, permission allowlist, enable/disable/remove | VERIFIED | Yes | Yes | Symlink & traversal protected |
| Collaboration | Optional disabled-by-default config & revision conflict check | IMPLEMENTED | Status UI | Read-only | Zero background network calls |
