# FrameBridge Studio v1.5.1 — Release Notes (Final Stable Gate)

- **Version**: `1.5.1` (patch bump from `1.5.0` for subprocess/RAM fix & AppImage `GST_PLUGIN_SCANNER` fix)
- **App ID**: `io.framebridge.ruststudio` · **Binary**: `framebridge-rust-studio`
- **Classification**: **Stable (Verified Core)** — all critical RAM/subprocess, `GST_PLUGIN_SCANNER`, 30-min soak, 19/19 codec+seek, native GUI matrix (`1024x768`–`2560x1440`, `1.25x`/`1.5x`/`2x`), HyperFrames/RAEA/NLE narrated MP4, and live authenticated agent (`codex`, `agy`) gates passed. (Note: `claude`, `opencode`, `gemini`, and `xkcode` are honestly `BLOCKED` by missing/expired account credentials or HTTP 403 on this host; 120-min extended soak was not run.)

## Artifacts (`dist-packages/`)
| File | Size | SHA-256 |
| --- | --- | --- |
| `framebridge-rust-studio_1.5.1_amd64.AppImage` | `151,362,040 B` | `db4bb680e19d796024318dd961d09426b041718b828ab239fc217aaedc323c4a` |
| `framebridge-rust-studio_1.5.1_amd64.deb` | `5,907,432 B` | `2d91f7807f15c9a25bd6391a85fd337f0daf8a78031e828ff37f607f1e2142aa` |
| `framebridge-rust-studio-1.5.1-1.x86_64.rpm` | `5,942,851 B` | `943905e23fc296316375391ac9df286540406846eb202f736a4f2c0a7e46fdf2` |

Rollback artifacts kept untouched (pending user confirmation before deletion): `1.4.0` (`~155 MiB`) and `1.5.0` (`~155 MiB`).

## Key Fixes in `1.5.1`
- **Shared Voice Discovery Cache & Single-Flight Dedup** (`src-tauri/src/tts/mod.rs`, `adapters.rs`, `commands/tts.rs`): bounded concurrency (`discovery_sem = 2`), configurable TTL (`FRAMEBRIDGE_VOICE_CACHE_TTL_SECS`, default `300s`), manual Refresh Voices button in `TtsView.tsx`, invalidation on save/delete/import, `.kill_on_drop(true)` on CLI discovery probes, `SecretStore: Clone`.
- **Cached Hardware Accelerator Probe** (`src-tauri/src/audio_studio/hardware.rs`, `mod.rs`): static `nvidia-smi`/`vulkaninfo`/`rocm-smi`/CUDA probes cached `15s` in `spawn_blocking` and invalidated on model download/delete/force-refresh; cheap live `/proc` memory read each call.
- **AppImage `GST_PLUGIN_SCANNER` Hook Fix** (`scripts/optimize-appimage.py`): resolves `APPDIR` before exporting `GST_PLUGIN_SCANNER_1_0`/`GST_PLUGIN_SCANNER`, eliminating warnings with all **64** GStreamer plugins preserved and zero logging silenced.
