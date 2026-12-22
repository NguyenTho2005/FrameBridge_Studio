# Universal AI Agent Audio Bridge (`audio.*` Schema 1.0)

Every compatible AI Agent discovers Audio Studio capabilities through a unified, approval-gated contract — with **zero** extra tokens injected into non-audio chats.

## Interfaces

- **CLI bridge**:
  - `framebridge-rust-studio --audio-tools`
  - `framebridge-rust-studio --audio-exec <tool> '<json>'`
  - `framebridge-rust-studio --audio-skill`
  - `framebridge-rust-studio --audio-capabilities`
- **Stdio MCP (`--nle-mcp`)**: exposes **181 total tools** (`125` `editor.*` + `27` `tts.*`/`subtitle.*` + `29` `audio.*`).
- **Selective prompt hint** (`src-tauri/src/tts/tools.rs`): injected only when prompts/attachments mention audio, voice, subtitle, whisper, dubbing, ducking, or loudness.

## 29 Registered `audio.*` Tools

Read/write audio tools:
`audio.list_engines`, `audio.list_models`, `audio.get_model_status`, `audio.list_voices`, `audio.get_voice`, `audio.generate_speech`, `audio.generate_batch`, `audio.clone_voice` (consent required), `audio.design_voice` (honest `UNAVAILABLE` if unsupported locally), `audio.transcribe`, `audio.generate_subtitles`, `audio.subtitle_to_voice`, `audio.align_subtitles`, `audio.inspect_waveform`, `audio.analyze_audio`, `audio.trim`, `audio.split`, `audio.normalize`, `audio.mix`, `audio.duck_music`, `audio.regenerate_segment`, `audio.insert_into_timeline`, `audio.export`, `audio.get_job_status`, `audio.cancel_job`.

Approval-gated admin tools (always return `{"status":"approval_required","requiresUserApproval":true}` to agents):
`audio.download_model`, `audio.delete_model`, `audio.delete_voice`, `audio.migrate_storage`.
