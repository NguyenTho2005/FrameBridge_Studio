# Audio Studio E2E Verification (`v1.5.0`)

Every claim below is strictly backed by executed command output — no mocked results are marked `PASS`.

## 1. Engine & Workflow Verification

| Workflow | Status | Real Evidence |
| --- | --- | --- |
| ZeroTTS ONNX live download + VI synthesis (`maichi`) + FFprobe + real delete | `PASS` | `zerotts==0.1.5` + `tokenizers==0.23.3` (`<1.0` pin fixed in `model_manager.rs`). Model: `1,043,531,567 B`. Load `2,849 ms`, gen `2,621 ms` for `2.960 s` (RTF `0.885x` CPU), `pcm_s16le 48 kHz mono 284,204 B`, `mean_volume: -20.2 dB`, `max_volume: -7.3 dB`. Deleted cleanly: `reclaimed_bytes=1,043,531,567` (`models_after_bytes=0`). |
| Edge TTS live VI & EN synthesis | `PASS` | `vi-VN-HoaiMyNeural`: `4.032 s`, `24,192 B`, 24 kHz MP3; `en-US-AriaNeural`: `3.648 s`, `21,888 B`. |
| Whisper STT (`faster-whisper` Tiny CT2) live VI + word timestamps + real delete | `PASS` | `faster-whisper==1.2.1` + PyAV 19.x stdlib WAV loader fix in `whisper_worker.py`. Model: `78,203,619 B`. Load `315 ms`, transcribe `386 ms` for `4.032 s` (RTF `0.096x` CPU), `timingSource: "asr_alignment"`, 11 real word timestamps. Deleted cleanly: `reclaimed_bytes=78,203,619` (`models_after_bytes=0`). |
| ZeroTTS zero-shot voice cloning (live audio) | `UNVERIFIED` | Worker RPC (`clone_synthesize`) & consent gate implemented and tested; live clone roundtrip not executed with a separate speaker sample in this session. |
| Voice Design (Qwen3-TTS VoiceDesign) | `UNSUPPORTED` | Host GPU has 4,096 MiB VRAM (below ≥6,144 MiB requirement); UI & `audio.design_voice` report honest unsupported status without cloud fallback. |
| Subtitle-to-Voice & ASS karaoke pipeline | `PASS` | `tts::sub_to_voice`, `video_editor::subtitles`, `tts::tools` unit tests green (`80/80` lib tests). |
| Non-destructive FFmpeg Audio Editor + sidechain music ducking | `PASS` | `audio_studio_e2e::real_ffmpeg_audio_editor_ducking_and_custom_engines_and_bridge` (trim, fade, loudnorm, compressor, limiter, same-path refusal, 64-peak waveform, `sidechaincompress` mix). |
| Custom Audio Engine manifest validation & rejection | `PASS` | Accepts valid CLI/HTTP/JSON-RPC/MCP manifests; rejects shell injection & `file://` URLs (`audio_studio_e2e`). |
| CLI & MCP Universal Agent Audio Bridge | `PASS` | Verified `--audio-tools` (29), `--audio-skill`, `--audio-exec` approval gates, and `--nle-mcp` (181 total tools, `version 1.5.0`). |
| Live external online AI agents (`codex`, `gemini`, `opencode`, `agy`) invoking `--audio-exec` | `UNVERIFIED` | Not invoked live to avoid consuming user account quota. |
| RAEA `Inter` font fix | `PASS` | `src-tauri/src/engines/raea.rs` starter template explicitly sets `fontFamily: '"Noto Sans", sans-serif'`; unit test `starter_template_uses_noto_sans_instead_of_inter` passes. Live `raea` CLI absent in default sandbox PATH (`UNVERIFIED` end-to-end render on this turn). |
| HyperFrames live audio-video E2E | `UNVERIFIED` | `hyperframes` CLI not present in default sandbox PATH on this turn; prior v1.4.0 regression preserved (`e2e_acceptance` 5/5). |
| NLE Video Editor regression | `PASS` | `nle_advanced_contract` (11/11), `nle_e2e_acceptance` (1/1), `nle_agent_onboarding` (3/3), `nle_release_e2e` (6/6 incl. 50-transaction/30-project-switch stress), `media_pipeline_regression` (1/1), `media_transport` (1/1). |
| Frontend Vitest & isolation | `PASS` | `15/15` test files, `33/33` tests (`audio-studio-isolation.test.mjs`, `nle-isolation.test.mjs`, `review-isolation.test.mjs`, `translations.test.ts`, `release-metadata.test.mjs`). |
| Native X11/Wayland GUI click-through & screenshot sweep | `UNVERIFIED` | Headless verification performed via unit/integration/CLI/bundle audits; interactive desktop screenshots across all 5 resolutions/DPI scales not captured in this session. |
