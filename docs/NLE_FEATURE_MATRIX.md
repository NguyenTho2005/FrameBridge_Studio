# FrameBridge Studio NLE — Feature Implementation Matrix (v1.2.0)

Status legend:
- `Tested` — real implementation verified by automated unit/integration tests and/or native Xephyr/FFmpeg E2E
- `Implemented` — real backend and/or frontend code implemented (full interactive UI scenario not yet covered by automated browser click E2E)
- `Blocked` — requires optional external binary, model weights, or hardware not installed in this environment
- `Planned` — reserved for future release

| Area | Feature | Status | Evidence / Notes |
| --- | --- | --- | --- |
| Isolation | 4th tab `Video Editor` / `Chỉnh sửa Video` after Script Studio | Tested | Native Xephyr Dark & Light screenshots |
| Isolation | Lazy frontend chunk (`101.91 kB` JS) + lazy Rust `OnceLock` runtime | Tested | `nle_initialized: false` & `nle.db` absent when unopened; `vite build` chunks |
| Isolation | `FRAMEBRIDGE_DISABLE_VIDEO_EDITOR=1` disable switch | Tested | `v1.2.0-disabled-mode.png`; existing 3 tabs functional |
| Isolation | Separate `nle.db`, project dir, XDG cache dir | Tested | `nle_e2e_acceptance.rs` verifies main `framebridge.db` untouched |
| Project | Create / Open / Save / Atomic autosave / Recovery | Tested | `video_editor::storage::tests` + `nle_e2e_acceptance.rs` |
| Project | Rename / Duplicate / Archive / Delete / Import / Export `.fbnle` | Tested | `video_editor::storage::tests` |
| Project | Missing media detection & relinking | Tested | `video_editor::storage::tests` + UI controls |
| Media | Import video/audio/image/GIF/SRT/VTT/ASS/folders | Tested | `nle_e2e_acceptance.rs` + `LeftResourceRail` |
| Media | Metadata probe, thumbnails, waveforms, audio/frame extract, transcode | Tested | `nle_e2e_acceptance.rs` + `media::mod` |
| Media | Proxy generation (540p/720p fast-seek) & reverse clip proxy | Implemented | Real FFmpeg `libx264` keyint=15 + reverse filter |
| Timeline | Multi-track (Video/Audio/Overlay/Text/Subtitle/Sticker/Adjustment/Effect) | Tested | `timeline::tests` + native Dark/Light UI |
| Timeline | Integer `TimeUs` math, rational FPS, undo/redo (200 commands) | Tested | Rust + Vitest (`nleEngine.test.ts`) |
| Timeline | Split, trim, ripple delete/trim, roll/slip/slide, snap, markers, compound clips | Tested | Rust `timeline::tests` + Vitest + UI controls |
| Video Basic | Position, scale, rotation, anchor, opacity, crop, flip, freeze frame, reverse, aspect ratios, blend modes | Tested | `nle_e2e_acceptance.rs` + `PreviewCompositor` + `InspectorPanel` |
| Preview | Play/pause/stop, seek, frame step, loop, speed, volume, fullscreen, snapshot, quality (`full`/`half`/`quarter`), Web Audio mixer | Implemented | Canvas 2D compositor + pooled HTML5 `<video>`/`<audio>` + Web Audio API |
| Keyframes | 6 interpolations (Linear/Hold/EaseIn/EaseOut/EaseInOut/Bezier), loops, speed ramps | Tested | Rust `keyframes::tests` + Vitest `nleEngine.test.ts` |
| Transitions | 15 transitions with handle validation & FFmpeg fade/xfade mapping | Tested | Rust `transitions::tests` + catalog UI |
| Effects | 23 parameterized effects with stacking, reorder, enable/disable | Tested | Rust `effects::tests` + catalog UI + Canvas preview filters |
| Color | Exposure/brightness/contrast/saturation/temp/tint/highlights/shadows/whites/blacks/sharpen/vignette/wheels/curves/3D `.cube` LUT + Scopes + Before/After | Tested | Rust `color::tests` + Vitest LUT test + `scopes.ts` |
| Masking | Rect/Circle/Linear/Polygon/Bezier + feather/expand/invert + Chroma key/Luma key | Tested | Rust `masking::tests` + `maskRenderer.ts` |
| Audio | Mixer, volume/pan/mute/solo/fade/EQ/compressor/denoise/voice enhance/normalize/pitch/beat detection/LUFS | Tested | `nle_e2e_acceptance.rs` (`measure_loudness`, `detect_silence`, `detect_beats`) |
| Audio Capture | Mic / Webcam / Screen recording device probe | Implemented | Runtime `pactl` / `/dev/video*` / `DISPLAY` probe; recording UI deferred |
| Text & Subs | Vietnamese Unicode text, animations, SRT/VTT/ASS import/export/burn-in (`libass`) | Tested | Rust `subtitles::tests` + real MP4 export in `nle_e2e_acceptance.rs` |
| Graphics | 7 original SVG stickers, shapes, lower thirds, progress bar, countdown, stamp | Implemented | `src/features/video-editor/graphics/catalog.ts` |
| Templates | 10 original categorized templates, save/delete custom templates | Tested | Rust `storage::tests` seeds & queries all 10 |
| Export | MP4/MOV/WebM/MKV/GIF/Audio-only/Image-seq/Transparent, H.264/H.265/VP9/AV1/ProRes, HW probe, queue, cancel, `ffprobe` verify | Tested | Real MP4 export + cancel test in `render::tests` & `nle_e2e_acceptance.rs` |
| AI Built-in | Silence detect, scene cut detect, beat markers, loudness LUFS | Tested | `nle_e2e_acceptance.rs` |
| AI Optional | Whisper/Faster-Whisper/Piper/RVM/SAM2/Demucs/Real-ESRGAN/RIFE Model Manager | Blocked (optional) | Honest local detection; no models bundled or auto-downloaded |
| Agent Bridge | Narrow versioned `NleEditOperation` plan/apply bridge | Tested | `nle_e2e_acceptance.rs` |
| Bridge | Explicit `"Open in Video Editor"` handoff from MediaPanel / ScriptStudio | Implemented | Zero cross-imports verified by `scripts/nle-isolation.test.mjs` |
| Plugins | Versioned manifest v1, permission validation, enable/disable/remove | Tested | Rust `plugins::tests` + `nle_e2e_acceptance.rs` |
| Cloud Sync | Optional collaboration / cloud sync | Planned | Out of scope for local-first v1.2.0 |
