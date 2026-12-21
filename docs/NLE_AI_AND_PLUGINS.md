# FrameBridge Studio NLE — Optional AI Adapters & Plugin System

## 1. Optional AI Philosophy

- AI models are **never required** to open, edit, play, or export in Video Editor.
- Multi-gigabyte AI models are **never bundled** in AppImage, DEB, or RPM and **never auto-downloaded**.
- Every AI tool honestly reports actual availability (`available`, `not_installed`, `unavailable`). Fake success states are strictly prohibited.
- Cloud AI requires explicit user configuration and per-action consent before uploading any media.
- Voice cloning is gated by explicit user permission attestation.

## 2. Built-in Local Smart Tools (FFmpeg / Rust — Zero Extra Downloads)

- **Silence detection & removal** (`silencedetect` filter)
- **Scene change detection & auto-split** (`select='gt(scene,T)'`)
- **Beat / onset detection & marker placement** (Rust PCM energy-flux detector)
- **Audio loudness normalization** (`ebur128` + `loudnorm`)
- **Audio voice enhancement & noise reduction** (`highpass`, `lowpass`, `afftdn`, `acompressor`)
- **Auto-reframe** (smart aspect conversion e.g. `16:9` -> `9:16` with crop/scale)
- **Highlight short-clip extraction** (scene/audio-energy ranked clip candidates)
- **Smart local media search** (name, tags, codec, duration, aspect, subtitle text)

## 3. Optional External Model Manager Catalog

Detected dynamically via PATH and `<data_dir>/video-editor/ai-models/`:
- Whisper / Faster-Whisper (speech-to-text, Vietnamese captions, word timestamps)
- Piper / Kokoro (local TTS)
- RVM / MODNet (background removal/replacement)
- SAM 2 (object segmentation)
- Demucs (vocal & instrument separation)
- Real-ESRGAN (video upscaling)
- RIFE (optical-flow frame interpolation)

## 4. Plugin Architecture (Manifest v1)

Plugins reside in `<data_dir>/video-editor/plugins/<plugin_id>/plugin.json`:
```json
{
  "schemaVersion": 1,
  "id": "org.example.custom-filter",
  "name": "Example Warm Film",
  "version": "1.0.0",
  "kind": "effect",
  "minEditorVersion": "1.2.0",
  "permissions": ["read_timeline"],
  "entry": "definition.json",
  "description": "Original plugin definition"
}
```
Validation enforces:
- Strict `schemaVersion == 1`
- Allowed `kind`: `effect`, `transition`, `export_preset`, `ai_provider`, `template`, `edit_operation`
- Safe relative `entry` path (no `..`, no absolute paths, symlink containment)
- Explicit permission allowlist (`read_timeline`, `write_timeline`, `read_media`, `run_export`, `network_opt_in`)
- Enable / disable / safe removal without touching core editor code.
