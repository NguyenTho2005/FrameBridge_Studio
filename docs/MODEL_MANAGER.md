# Model Manager & Storage Management (`v1.5.0`)

FrameBridge Studio gives users full control over AI audio model disk usage directly inside the GUI — **zero weights, Python venvs, or CUDA toolkits are bundled or downloaded automatically.**

## Storage Layout (XDG Isolated)

- Managed data: `$XDG_DATA_HOME/framebridge-rust-studio/audio/`
  - `models/<model_id>/<revision>/` — verified model weights.
  - `runtimes/<engine>/` — opt-in isolated `uv` Python environments.
  - `voices/<voice_id>/` — managed voice reference clips.
  - `generated/` — user-generated/edited audio (never deleted by model deletion or cache cleanup).
- Managed cache: `$XDG_CACHE_HOME/framebridge-rust-studio/audio/`
  - `downloads/`, `partial/<model_id>/`, `waveforms/`, `temporary/`, `logs/`.

## Verified Model Lifecycle Tests

| Test | Scenario | Result | Evidence |
| --- | --- | --- | --- |
| MODEL TEST 01 | Isolated XDG startup, zero loaded workers, no auto-download | `PASS` | `audio_studio_e2e` |
| MODEL TEST 02/04 | Real ZeroTTS (`1,043,531,567 B`) & Whisper Tiny (`78,203,619 B`) download, load, live Vietnamese inference, unload | `PASS` | Live isolated `/tmp/fb_v15_*` runs |
| MODEL TEST 05 | Real disk deletion (weights + partial cache removed, exact bytes reclaimed, user `generated/` preserved) | `PASS` | ZeroTTS: `1,043,531,567 B → 0 B`; Whisper: `78,203,619 B → 0 B`; `audio_studio_e2e` |
| MODEL TEST 07 | Local model import (link mode default = 0 duplication; unlink preserves external file) | `PASS` | `audio_studio_e2e` |
| MODEL TEST 08 | Shared workspace refs (`audio_model_refs`): unregister 1st keeps weights (`reclaimed=0`), last deletes & reclaims | `PASS` | `audio_studio_e2e` |
| MODEL TEST 10 | Disk quota preflight block (`FRAMEBRIDGE_AUDIO_DISK_QUOTA_BYTES=1024`) | `PASS` | `audio_studio_e2e` |
| MODEL TEST 11 | Corrupted SHA-256 / missing files detection (`verify_installed_model`) | `PASS` | `audio_studio_e2e` |
| MODEL TEST 12 | Atomic storage migration preserving files & rewriting DB paths | `PASS` | `audio_studio_e2e` |
| MODEL TEST 14 | Cleanup dry-run vs apply preserving user generated audio & voices | `PASS` | `audio_studio_e2e` |
| Pause / Resume / Cancel | `watch::Sender<DownloadControlState>` + HTTP `Range: bytes=<offset>-` | `PASS` (unit/code) / `UNVERIFIED` (GUI live throttle) | `model_manager.rs` |
