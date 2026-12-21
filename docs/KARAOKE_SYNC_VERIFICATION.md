# Karaoke & Speech Timing Synchronization (`v1.4.0`)

FrameBridge Studio enforces strict honesty for speech timing: it never fabricates word timestamps or presents ASS `\kf` durations as verified forced alignment.

## Status Matrix

| Capability | Status | Details |
| --- | --- | --- |
| Edge TTS cue-level real timestamps (`vtt_cue`) | `PASS` | `tts-subtitles-e2e.json`: live `vi-VN-HoaiMyNeural` returned real `alignmentMode: "vtt_cue"` timing across 5 Vietnamese segments (19.112 s total, mean `-19.0 dB`, max `-3.2 dB`) |
| JSON word-timing parser (`words` / `timestamps`) | `PASS` | Unit test `tts::adapters::tests::parses_edge_vtt_and_json_word_timings` verifies ZeroTTS-style word timestamp ingestion |
| Interactive canvas word-level karaoke highlight | `PASS` | `PreviewCompositor.ts` highlights active words in `#D5FF49`/`#E8FF91` when verified `cue.words` exist |
| ASS `\kf` karaoke preservation & `libass` rendering | `PASS` | Visually verified lime sweep on `"mừng"` in `docs/verification/v1.4.0/frame_hero_pos.png` |
| Automatic karaoke tag regeneration helper (`build_karaoke_tags`) | `PASS` | Implemented in `src-tauri/src/video_editor/subtitles/mod.rs` |
| Local forced word-level alignment (Whisper / faster-whisper / Montreal Forced Aligner) | `BLOCKED` | No Whisper/alignment model weights installed on this Linux host; FrameBridge honestly reports `vtt_cue` / segment-level timing instead of fabricating word timings |
| ZeroTTS native word-level timestamps | `BLOCKED` | No local ZeroTTS server/CLI installed on host |
| Cumulative drift check across multi-cue Mode B narration | `PASS` | Sequential silence-gap assembly in `sub_to_voice.rs` aligns each cue directly to measured FFprobe audio duration of each synthesized segment (`audioStartSecs: 0.0`, exact 10.416 s container & audio duration) |
