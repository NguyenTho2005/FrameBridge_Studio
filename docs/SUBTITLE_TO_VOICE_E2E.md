# Subtitle-to-Voice E2E (`v1.4.0`)

Verified via `scripts/verify-tts-subtitles-e2e.py` against the `1.4.0` release binary (`docs/verification/v1.4.0/tts-subtitles-e2e.json`) and Rust unit tests (`cargo test --lib`: 77/77).

## Status Matrix

| Check | Status | Measured Result |
| --- | --- | --- |
| Live Edge TTS discovery (`builtin-edge-tts`) | `PASS` | `/home/tho/.local/bin/edge-tts` (`status: "ready"`) |
| Live ZeroTTS synthesis | `BLOCKED` | No local ZeroTTS installed on host (see `ZEROTTS_LIVE_VERIFICATION.md`) |
| Live Kokoro synthesis | `BLOCKED` | Script detected at `/home/tho/lemo-opuscar/core/tts/tts.py`, `kokoro-v1.0.onnx` missing (never auto-downloaded) |
| Live Piper synthesis | `BLOCKED` | `not_installed` on host |
| Unknown Custom CLI TTS provider manifest (zero rebuild) | `PASS` | Loaded from `<XDG_CONFIG_HOME>/framebridge-rust-studio/tts-providers/custom-fixture.json`; synthetic tone fixture 2,080 ms, mean `-29.1 dB`, max `-26.1 dB` (explicitly labeled fixture) |
| Live Vietnamese SRT → Voice (Mode B `voice_driven`) | `PASS` | Provider: `builtin-edge-tts`, voice `vi-VN-HoaiMyNeural`, 5 segments, 19.112 s, 24 kHz mono PCM, mean `-19.0 dB`, max `-3.2 dB`, `isSilent: false`, `isClipped: false`, elapsed `6,643.4 ms` |
| Live Vietnamese ASS → Voice (Mode B, skips drawing & duplicate) | `PASS` | Provider: `builtin-edge-tts`, voice `vi-VN-NamMinhNeural`, 3 spoken segments, **2 skipped** (1 duplicate layer + 1 `\p1` vector drawing), 10.416 s, mean `-21.9 dB`, max `-3.8 dB`, `isSilent: false`, `isClipped: false` |
| Timing Modes A (`preserve_subtitle`), B (`voice_driven`), C (`hybrid`) | `PASS` | Verified in `tts::sub_to_voice::tests::subtitle_to_voice_handles_modes_and_skips_drawing_and_duplicates` with bounded pitch-preserving `atempo` |
| Spoken-text extraction (strips ASS override tags / drawings) | `PASS` | Extracted `"Chào mừng bạn đến!"`, `"Công nghệ đang thay đổi"`, `"Trí tuệ nhân tạo giúp tiết kiệm thời gian."` with zero `\pos`, `\kf`, `\move`, `\c`, or `\p1` commands spoken |
| FFprobe + `volumedetect` non-silence/clipping gate | `PASS` | Rejects missing/empty/silent (`max <= -50 dB` or `mean <= -65 dB`) files; flags clipping (`max >= -0.05 dB`) |
| SHA-256 content-based audio caching & cancellation | `PASS` | Implemented in `TtsManager` (`<data_dir>/tts-cache`, bounded max 2 workers, `watch::Sender<bool>`) |
| CLI/MCP tool bridge (`--tts-tools`, `--tts-exec`, `--tts-skill`, `--nle-mcp`) | `PASS` | 27 TTS/subtitle tools on CLI; 152 total tools over MCP JSON-RPC |
| Shell/prompt injection safety | `PASS` | `$(touch /tmp/fb_pwned_marker)` never executed |
