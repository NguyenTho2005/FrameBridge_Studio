# Live AI Agent & Narrated Video E2E (`v1.5.1`)

Evidence:
- [`live-agent-probes.json`](verification/v1.5.1/live-agent-probes.json)
- [`live-e2e-report.json`](verification/v1.5.1/live-e2e-report.json)
- [`natural-language-live-e2e.json`](verification/v1.5.1/natural-language-live-e2e.json)
- [`tts-20jobs-zeroconfig.json`](verification/v1.5.1/tts-20jobs-zeroconfig.json)

## Live AI Agent Matrix
| Agent | Version | Live Prompt | Tool Discovery (`29` tools) | Natural-Language Narrated MP4 | Status |
| --- | --- | --- | --- | --- | --- |
| `codex` | `0.179.0` | **PASS** (`5.35s`) | **PASS** (`29 PASS`) | **PASS** (`112.6s`, `out/final.mp4` `864,208 B`, `4.8s`, `h264 1920x1080` + `aac`, `-19.3 dB`, self-verified via `tts.validate_narrated_video`) | **PASS** |
| `agy` | `1.6.1` | **PASS** (`9.06s`) | **PASS** (`29 PASS`) | **BLOCKED** (headless `-p` timed out at `180s`) | **PASS (discovery) / BLOCKED (full render)** |
| `claude` | `2.1.337` | **BLOCKED** (`Not logged in · Please run /login`) | — | — | **BLOCKED** |
| `opencode` | `v2.6.5` | **BLOCKED** (`agentsvn`: `Invalid token`, `google`: `API key not valid`, `dahl`: timeout `45s`) | — | — | **BLOCKED** |
| `gemini` | `0.72.1` | **BLOCKED** (timeout `45s`, no `oauth_creds.json`) | — | — | **BLOCKED** |
| `xkcode` | host bin | **BLOCKED** (HTTP `403` `Turn execution failed`) | — | — | **BLOCKED** |

## Narrated MP4 Pipeline Verification (FFprobe + `volumedetect`)
- **Universal Audio Bridge (`audio.generate_speech`, VI):** **PASS** (`4.51s`, `24 kHz PCM`, mean `-18.6 dB`, max `-4.6 dB`).
- **HyperFrames `0.10.28`:** **PASS** (`raw_had_audio: true`, `108,475 B`, `4.54s`, `h264 640x360` + `aac 48 kHz`, mean `-18.7 dB`, exit `0`).
- **RAEA `0.1.16` (`Noto Sans`):** **PASS** (`raea render: 0 errors, 0 warns, 0 notes`, `72` frames at `2.0 ms/frame`, `goal check PASSED`, `57,844 B`, `3.00s`, `h264 640x360` + `aac 48 kHz`, mean `-21.1 dB`, zero `Inter` font error).
- **NLE FFmpeg (`audio.duck_music` + burned VI subtitle):** **PASS** (`475,453 B`, `4.51s`, `h264 640x360` + `aac 48 kHz`, mean `-21.4 dB`).
- **20-job TTS & Zero-Config Deleted-Model Guard:** **18/20 passed** (2 transient 3s online Edge TTS errors, **10 cache hits**); `defaults_exposed: true`, `deleted_model_rejected: true`, `no_auto_redownload: true`, `0` orphan `edge-tts` processes (via `ps -ef`).
