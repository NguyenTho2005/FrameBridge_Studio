# Memory Profile, Subprocess Supervision & 30-Min Soak (`v1.5.1`)

Evidence: [`stress-plateau.json`](verification/v1.5.1/stress-plateau.json) · [`soak-30m.json`](verification/v1.5.1/soak-30m.json) · [`AUDIO_PERFORMANCE_BENCHMARKS.md`](AUDIO_PERFORMANCE_BENCHMARKS.md).

## Root Cause (v1.5.0 `1,159.43 MiB` / `19` Processes)
- `TtsManager::list_voices` spawned uncached `edge-tts --list-voices` subprocesses on every `AudioStudioWorkspace` remount with no deduplication and no `.kill_on_drop(true)`.
- `audio_studio::hardware::probe_hardware` executed `nvidia-smi`, `vulkaninfo`, `rocm-smi`, and Python CUDA checks uncached on mount.

## Fixes Implemented in `v1.5.1`
- **Shared Voice Discovery Cache (`src-tauri/src/tts/mod.rs`)**: app-scoped `voice_cache` (keyed by provider config), single-flight `watch::channel` dedup (`20` concurrent calls → `1` subprocess verified by unit test), bounded `discovery_sem(2)`, configurable TTL (`FRAMEBRIDGE_VOICE_CACHE_TTL_SECS`, default `300s`), errors never cached, invalidation on save/delete/import, manual Refresh Voices button in `TtsView.tsx`.
- **Subprocess Lifecycle (`src-tauri/src/tts/adapters.rs`)**: `.kill_on_drop(true)` added to `list_edge_tts_voices` and `list_cli_voices`; `SecretStore: Clone` via `Arc<Mutex<()>>`.
- **Cached Hardware Probe (`src-tauri/src/audio_studio/hardware.rs`, `mod.rs`)**: `15s` TTL cache in `spawn_blocking`, invalidated on model download/delete/force-refresh; `/proc` RAM/PSS remains live.

## Verified Results
| Check | Before (`v1.5.0`) | After (`v1.5.1`) |
| --- | --- | --- |
| Stress workload | 50 switches + 30 Audio toggles | 100 switches + 100 Audio toggles + 30 refreshes + PTY |
| Peak PSS / procs | `1,159.43 MiB` / `19` | `390.14 MiB` / `5` (`max 2 edge-tts`) |
| Plateau (+60s → +120s) | unbounded spike | `312.31 → 312.31 MiB` (`0.00 MiB` drift), `4` procs (3 base + PTY), `0` `edge-tts` orphans |
| 30-min soak (`1,800s`, 31 samples) | not run | `245.72 → 302.93 MiB` (max `313.87`, reclaimed `-10.94`), `max_procs: 3`, FDs `72 → 76`, `0` panics |
| Startup RAF (`avg` / `p95` / `dropped`) | `63.1 FPS` (`15.84` / `17.00` / `0`) | `62.5 FPS` (`15.99` / `17.00` / `0`) |
