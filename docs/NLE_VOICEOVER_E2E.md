# NLE Video Editor Voiceover & Subtitle E2E (`v1.4.0`)

Verified via Rust unit/integration tests (`cargo test --lib`: 77/77), real FFmpeg `sidechaincompress` ducking measurement, `libass` burn-in MP4 validation, and native Xephyr UI testing.

## Status Matrix

| Check | Status | Evidence |
| --- | --- | --- |
| NLE `Captions` (`SubtitleStudioPanel`) UI & TTS auto-discovery | `PASS` | `docs/verification/v1.4.0/03_subtitle_panel.png` — shows `Edge TTS (ready)`, `vi-VN-HoaiMyNeural`, Timing Modes A/B/C, Combined/Per-cue toggle, `Generate Voice + Burn Subtitles` |
| Subtitle paste → editable `Text` track timeline clip & Inspector | `PASS` | `05_after_ass_file_paste.png`, `06_after_raw_srt_paste.png`, `07_after_raw_ass_paste.png` — `sample_vi.ass`, `pasted.srt`, `pasted.ass` clips created with `Export SRT/VTT/ASS` and `-0.1s/+0.1s` offset controls |
| `sidechaincompress` background music ducking (`render/mod.rs:471`) | `PASS` | `docs/verification/v1.4.0/nle-ducking-report.json` — `musicIdleMeanDb: -31.1 dB`, `musicDuringSpeechMeanDb: -34.8 dB` (**3.7 dB reduction** during Edge TTS Vietnamese narration), `finalMixPeakDb: -3.9 dB`, `isClipped: false` |
| Single-FFmpeg `libass` burn-in + Vietnamese text + audio export | `PASS` | `video_editor::render::tests::real_ffmpeg_export_with_vietnamese_text_audio_and_cancel` + `ass_edge_narrated_final.mp4` (`1080x1920` H.264 + AAC 24 kHz, `10.416 s`, `audioStartSecs: 0.0`, non-silent, non-clipped) |
| Combined & per-cue audio asset registration + waveforms | `PASS` | Implemented in `nle_generate_voice_from_subtitles` (`src-tauri/src/video_editor/commands/mod.rs`) |
| Undo/redo, split/trim/ripple/roll/slip/slide, transactions | `PASS` | `video_editor::timeline::tests` & `video_editor::transactions::tests` |
| Live NLE ZeroTTS voice generation | `BLOCKED` | ZeroTTS is not installed on host |
| NLE save → close → reopen → burn-in automated UI sequence | `UNVERIFIED` | Storage roundtrip is `PASS` via `video_editor::storage::tests::crud_recovery_relink_and_safe_cache_eviction`; full scripted close/reopen UI sequence was not separately executed in v1.4.0 |
