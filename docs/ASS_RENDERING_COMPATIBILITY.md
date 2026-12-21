# ASS Rendering Compatibility (`v1.4.0`)

Verified via Rust unit tests (`video_editor::subtitles::tests`), `scripts/verify-tts-subtitles-e2e.py` on release `1.4.0`, FFmpeg `libass` burn-in, and visual frame inspection.

## Preserved & Verified Features

| Feature | Status | Notes / Evidence |
| --- | --- | --- |
| UTF-8, UTF-8 BOM, UTF-16LE/BE decoding | `PASS` | Fixture B (`utf-8-bom`) parsed and preserved cleanly |
| `[Script Info]`, `PlayResX`, `PlayResY`, `ScaledBorderAndShadow` | `PASS` | Preserved in `AssDocumentMeta` without converting ASS to plain SRT |
| `[V4+ Styles]` (font, size, colors, outline, shadow, alignment, margins, `BorderStyle`) | `PASS` | Exported ASS retains `Style: Hero,Noto Sans,62` and `Accent` `BorderStyle=3` box |
| Dialogue layers, `\pos`, `\move`, `\fad`, `\c` color overrides | `PASS` | Visually verified in `docs/verification/v1.4.0/frame_hero_pos.png`, `frame_accent_move.png`, `frame_final_cue.png` |
| `\kf` karaoke sweep highlighting | `PASS` | Visually verified in `frame_hero_pos.png` (lime highlight sweep on `"mừng"`) |
| Vector drawings (`\p1...\p0`) | `PASS` | Rendered by `libass` (white box visible in `frame_hero_pos.png`); excluded from TTS spoken text |
| Overlapping duplicate dialogue layer detection | `PASS` | `duplicateLayerCount: 1` detected and skipped by default during Subtitle-to-Voice |
| Vietnamese diacritics & `fc-list` missing-font fallback | `PASS` | Crisp `Noto Sans` diacritics in all extracted frames; missing fonts warn and fall back to `Noto Sans` |
| Final `libass` burn-in MP4 validation | `PASS` | `1080x1920` H.264 + AAC 24 kHz, 10.416 s, `audioStartSecs: 0.0`, mean `-22.0 dB`, max `-3.8 dB`, non-silent, non-clipped |
| Interactive timeline editing of raw override tags (`\move`, `\org`, `\clip`, `\p1`) | `UNSUPPORTED` | Raw ASS data is preserved intact for `libass` burn-in unless the user explicitly overrides timing/text/basic style fields |
| Preview compositor full `libass` parity | `UNSUPPORTED` | Interactive canvas preview renders cue text, basic style, and verified word-level karaoke highlight; exact ASS `\move`/`\p1`/multi-layer vector rendering uses `libass` at export/burn-in |
