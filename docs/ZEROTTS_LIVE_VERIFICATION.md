# ZeroTTS Live Verification (`v1.4.0`)

## Summary Status

| Check | Status | Details |
| --- | --- | --- |
| Local ZeroTTS host installation discovery | `BLOCKED` | Exhaustive audit across `/`, `/home/tho`, `/opt`, `/usr`, `/media/tho/NEW DATA`, Python venvs, `uv`, `pipx`, `dpkg`, `flatpak`, `snap`, `docker`, `systemd --user`, `ss -tlnp`, and `ps aux` found **no ZeroTTS executable, repository, container, or listening service**. |
| Assumed `localhost:8000` prohibition | `PASS` | `TtsDiscovery` never assumes `localhost:8000` and never invents routes/flags; returns honest `status: "not_installed"`. |
| Skill reference detection | `PASS` | Detected `/home/tho/.agents/skills/coded-diorama-shorts/scripts/generate_voice_sync.py` (documents external HTTP server contract `/tts`, `/api/tts`, `/synthesize`, `/v1/audio/speech`, voice `quangminh`, JSON response fields). Reported accurately in `detail` without pretending the server is running. |
| ZeroTTS HTTP/CLI adapter protocol roundtrip (mock fixture) | `PASS` | Rust unit test `tts::adapters::tests::zerotts_http_protocol_roundtrip_and_cancellation` — **fixture-only**, NOT live ZeroTTS synthesis. |
| Live ZeroTTS Vietnamese speech generation | `BLOCKED` | Cannot execute without an installed local ZeroTTS binary or running server. Edge TTS was NOT labeled as ZeroTTS. |
| Manual configuration support (URL / executable / working dir / SecretStore key) | `PASS` | Implemented in `src-tauri/src/tts/`, `VoiceSettingsTab.tsx`, and SQLite schema v4 (`tts_providers`). |
| Live Codex CLI discovery check | `PASS` | `codex exec` (`v0.179.0`, `gpt-6.2-sol`) ran `framebridge-rust-studio --tts-exec tts.list_providers "{}"` and returned `{"builtin-zerotts": "not_installed", "builtin-edge-tts": "ready"}`. |

## Unblocking Live ZeroTTS

Configure ZeroTTS manually in **Settings → Voice / TTS** (or via `<config_dir>/framebridge-rust-studio/tts-providers/*.json`) with either:
- the local executable path + argument template (CLI mode), or
- the actual running service base URL (HTTP mode), plus optional explicitly approved start/stop commands.

ZeroTTS model weights, Python venvs, and CUDA toolkits are intentionally NOT bundled in FrameBridge Studio.
