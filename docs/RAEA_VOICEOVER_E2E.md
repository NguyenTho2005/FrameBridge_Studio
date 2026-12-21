# RAEA Voiceover E2E (`v1.4.0`)

Verified with the installed RAEA CLI (`~/.local/bin/raea` v0.1.16) and real Vietnamese narration (`docs/verification/v1.4.0/engine-voiceover-e2e.json`).

## Status Matrix

| Check | Status | Details |
| --- | --- | --- |
| RAEA project check validation | `PASS` | `checkOk: true`, empty stderr |
| RAEA narrated MP4 output artifact | `PASS` | `1080x1920`, H.264 + **Opus** stereo 48 kHz, `6.0 s`, `2,704,129 B` |
| Audio quality & sync (`validate_narrated_video`) | `PASS` | `audioStartSecs: 0.0`, mean `-17.6 dB`, max `-2.5 dB`, `isSilent: false`, `isClipped: false`, `issues: []` |
| `raea render` exit code | `FAIL` | Exited nonzero (`renderOk: false`) due to warning `font-missing: font "Inter" not found: drawn in Noto Sans`, even though it produced a valid playable H.264+Opus MP4. Fix for templates: explicitly reference `Noto Sans` or bundle `@font-face`. |
| Visual Vietnamese diacritics verification | `PASS` | Visually inspected `docs/verification/v1.4.0/raea_frame.png` — crisp `Noto Sans` diacritics & lavender card |
| Native WebKitGTK preview playback (H.264 + Opus in MP4) | `PASS` | Visually confirmed in `docs/verification/v1.4.0/raea_h264_opus_play2.png`: Pause icon active, timecode advanced `00:00.06` → `00:02.23 / 00:06.00`, timeline playhead moved, Master Audio waveform rendered, zero `CUDAMemory`/`libnvrtc`/GStreamer errors. Automated script reported `meanPixelDiffs: [0.317, 0.317]` only because the test card stays stationary during audio playback. |
| Autonomous RAEA + ZeroTTS end-to-end generation | `BLOCKED` | ZeroTTS is not installed on host |
