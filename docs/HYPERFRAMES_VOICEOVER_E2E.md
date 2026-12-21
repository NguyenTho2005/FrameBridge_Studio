# HyperFrames Voiceover E2E (`v1.4.0`)

Verified with the installed headless HyperFrames CLI (`~/.config/HyperFrames/agent-cli/bin/hyperframes` v0.10.28) and real Vietnamese narration (`docs/verification/v1.4.0/engine-voiceover-e2e.json`).

## Status Matrix

| Check | Status | Details |
| --- | --- | --- |
| HyperFrames composition lint validation (GSAP integrity preserved) | `PASS` | `lintOk: true` |
| Headless HyperFrames narrated MP4 render | `PASS` | `renderOk: true`, `1080x1920`, H.264 + AAC stereo 48 kHz, `6.0 s`, `286,131 B` |
| Audio quality & sync (`validate_narrated_video`) | `PASS` | `audioStartSecs: 0.0`, mean `-18.7 dB`, max `-3.7 dB`, `isSilent: false`, `isClipped: false`, `issues: []` |
| Visual Vietnamese diacritics verification | `PASS` | Visually inspected `docs/verification/v1.4.0/hf_frame.png` — crisp `Noto Sans` diacritics & Neo-Brutalist lime card |
| Native WebKitGTK preview playback (after CUDA-decoder fix) | `PASS` | `docs/verification/v1.4.0/preview-140-report.json`: `hyperframes_h264_aac` `meanPixelDiffs: [1.601, 1.601]`, `unable_to_play: false`, zero `CUDAMemory`/`libnvrtc` errors (`hyperframes_h264_aac_play1.png`) |
| `studio.attach_voiceover` & `studio.burn_subtitles_post` tools | `PASS` | Registered in `src-tauri/src/studio_review/tools.rs` |
| Live Codex CLI TTS provider discovery | `PASS` | `codex exec` (`v0.179.0`, `gpt-6.2-sol`) invoked `--tts-exec tts.list_providers "{}"` in `workspace-write` sandbox and returned `{"builtin-zerotts": "not_installed", "builtin-edge-tts": "ready"}` |
| Full autonomous HyperFrames + ZeroTTS end-to-end generation | `BLOCKED` | ZeroTTS is not installed on host (Edge TTS verified separately) |
