# FrameBridge Studio v1.5.0 — Audio Studio

Audio Studio (`Xưởng Âm thanh`) is the 5th lazy-loaded workspace in FrameBridge Studio (`io.framebridge.ruststudio`), designed as an independent, local-first AI audio suite with **zero** dependency on VoiceStudio, ElevenLabs, or any always-on background Python server.

## Architecture & Module Layout

- **Backend**: `src-tauri/src/audio_studio/` (lazy coordinator `AudioStudioManager` registered in `AppState`, `shutdown_all()` wired into Tauri exit hook):
  - `types.rs` — versioned contracts (`schema 1.0`).
  - `catalog.rs` — verified official catalog merged with live SQLite v5 status & host hardware probes.
  - `hardware.rs` — real `/proc` CPU/RAM/PSS/RSS, `nvidia-smi`, Vulkan/ROCm, and ONNX Runtime CUDA provider checks (never reports GPU Ready merely because a GPU exists).
  - `storage.rs` — inode-deduplicated disk breakdown, `statvfs` free-space checks, dry-run cache cleanup, and atomic storage migration.
  - `model_manager.rs` — preflight checks, resumable HTTPS `Range` downloads, SHA-256 verification, isolated opt-in `uv` Python runtimes (`zerotts` pinned `tokenizers<1.0`, `faster_whisper` pinned `av<19`), local model import (link default / copy), integrity checks, shared workspace reference tracking, and **real disk deletion**.
  - `workers.rs` + `workers/zerotts_worker.py` + `workers/whisper_worker.py` — on-demand JSON-lines workers with idle reaper (`low_memory`: 15 s / max 1, `balanced`: 180 s / max 2, `keep_warm`: manual unload). Idle reaper stops when 0 workers are active.
  - `editor.rs` — non-destructive FFmpeg editing (trim, split, fade, gain, speed, pan, loudnorm, silence trim, `afftdn`, compressor, limiter, 3-band EQ) + multi-track `sidechaincompress` music ducking + objective analysis.
  - `stt.rs` — Whisper JSON → `SubtitleCue` + TXT/SRT/ASS/VTT export (verified `\kf` karaoke tags only from real word timestamps).
  - `custom_engines.rs` — schema-validated CLI/HTTP/JSON-RPC/MCP custom engine manifests without rebuild (`<config_dir>/framebridge-rust-studio/audio-engines/*.json`).
  - `agent_bridge.rs` — 29 `audio.*` tools with unconditional approval gates on destructive/download/consent actions.
- **Database**: SQLite schema **v5** (`src-tauri/src/db/audio.rs`): `audio_models`, `audio_model_refs`, `audio_voices`, `audio_assets`, `audio_settings`.
- **Frontend**: `src/features/audio-studio/` (lazy-loaded chunk `59.51 kB` / `15.51 kB` gzip; CSS `9.53 kB` / `1.97 kB` gzip). Verified isolated by `scripts/audio-studio-isolation.test.mjs`. Full EN/VI & Light/Dark/System themes aligned with `tokens.css` Neo-Brutalism + AURA Clash (`#D5FF49` lime CTA & active tab pill).

## Verified Audio Engine Matrix (`v1.5.0`)

| Engine | Version / Repo | Host Install | Model Discovery | Live Inference | CPU | GPU | Voice Cloning | Voice Design | STT | Status |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| ZeroTTS ONNX | `zerotts==0.1.5` (`zeroweight-ai/ZeroTTS`, MIT) | Opt-in isolated `uv` runtime + managed weights | Real HF API tree + `voices/*` subdirs | Verified live VI (`maichi`, 48 kHz WAV, RTF 0.885x) | YES | Optional (`CUDAExecutionProvider`) | Supported (consent required) | NO | NO | `PASS` |
| Edge TTS | `edge-tts 7.3.1` (`rany2/edge-tts`, LGPL-3.0) | Host CLI present | Live voice discovery | Verified live VI & EN (24 kHz MP3) | YES (Online) | N/A | NO | NO | NO | `PASS` |
| Whisper (Faster-Whisper) | `faster-whisper 1.2.1` (`Systran/faster-whisper-tiny`, MIT) | Opt-in isolated `uv` runtime + managed weights | Real HF API tree | Verified live VI (`asr_alignment`, 11 word timings, RTF 0.096x) | YES (int8) | Optional CUDA | NO | NO | YES | `PASS` |
| whisper.cpp | `ggml-org/whisper.cpp` (MIT) | `whisper-cli` absent on host | Catalog entry present | Not executed | YES | Vulkan | NO | NO | YES | `BLOCKED` (CLI absent) |
| Kokoro 82M ONNX | `onnx-community/Kokoro-82M-v1.0-ONNX` (Apache-2.0) | Opt-in | Catalog entry present | Not executed (EN/CJK only) | YES | Optional CUDA | NO | NO | NO | `UNVERIFIED` |
| OmniVoice | `k2-fsa/OmniVoice` (Apache-2.0) | Not installed (requires PyTorch & ≥6 GB VRAM) | Catalog entry present | Refused cleanly on 4 GB VRAM host | NO | ≥6 GB VRAM | YES | NO | NO | `UNSUPPORTED` (host VRAM) |
| Qwen3-TTS VoiceDesign | `Qwen/Qwen3-TTS-12Hz-1.7B-VoiceDesign` (Apache-2.0) | Not installed (requires PyTorch & ≥6 GB VRAM) | Catalog entry present | Refused cleanly on 4 GB VRAM host | NO | ≥6 GB VRAM | NO | YES | NO | `UNSUPPORTED` (host VRAM) |
| Fun-CosyVoice3-0.5B | `FunAudioLLM/Fun-CosyVoice3-0.5B-2512` (Apache-2.0) | Not installed (requires PyTorch runtime) | Catalog entry present | Not executed | YES | Optional CUDA | YES | NO | NO | `UNVERIFIED` |

## Cross-Workspace Integration

- **Script Studio**: compact `Audio Studio` button forwards narration script without coupling to `features/audio-studio`.
- **Video Studio (HyperFrames / RAEA)**: `audio_send_to_project` registers generated audio under `<project>/assets/audio/`. RAEA starter template now explicitly sets `fontFamily: '"Noto Sans", sans-serif'`, eliminating the missing `Inter` font warning/regression.
- **Video Editor (NLE)**: `Send audio to Timeline` reuses the existing `editorHandoff` asset contract without modifying NLE transactions, keyframes, masking, effects, or transitions.
