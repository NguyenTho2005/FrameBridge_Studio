# Performance, Stress Plateau & 30-Minute Soak Benchmarks (`v1.5.1`)

Measured on the **packaged `dist-packages/framebridge-rust-studio_1.5.1_amd64.AppImage`** under isolated `Xephyr` (`1440x900`, isolated XDG dirs). Full process-tree PSS/RSS includes `framebridge-rust-studio`, `WebKitWebProcess`, `WebKitNetworkProcess`, and any active child subprocesses.

## Root Cause & Fix Summary
- **Before (`v1.5.0`)**: remounting `AudioStudioWorkspace` spawned concurrent `edge-tts --list-voices` subprocesses without caching, deduplication, or `kill_on_drop(true)`, spiking stress PSS to **`1,159.43 MiB`** across **`19` processes**.
- **After (`v1.5.1`)**: shared `TtsManager` voice discovery cache + single-flight `watch::channel` dedup + bounded `discovery_sem(2)` + `kill_on_drop(true)` + `15s` cached `spawn_blocking` accelerator probe.

## Stress & Plateau Comparison
| Metric | v1.5.0 (Before) | v1.5.1 (After) | Delta |
| --- | --- | --- | --- |
| Workload | 50 switches + 30 Audio toggles | 100 switches + 100 Audio toggles + 30 voice refreshes + PTY | **2.5× heavier** |
| Before stress PSS / procs / FDs | `355.35 MiB` / `3` / `76` | `244.83 MiB` / `3` / `72` | **`-110.52 MiB`** |
| Peak / During stress PSS / procs | **`1,159.43 MiB`** / **`19`** | **`390.14 MiB`** / **`5`** (`max 2 edge-tts`) | **`-769.29 MiB` (-66.4%) / `-14` procs** |
| +0s after stress | — | `382.02 MiB` / `6` procs / `85` FDs | — |
| +30s after stress | — | `353.33 MiB` / `5` procs / `83` FDs | — |
| +60s plateau | — | **`312.31 MiB` / `4` procs / `79` FDs (`0 edge-tts`)** | — |
| +120s plateau | — | **`312.31 MiB` / `4` procs / `79` FDs (`0 edge-tts`)** | **`0.00 MiB` drift** |
| Startup RAF FPS (`avg` / `p95` / `dropped`) | `63.1` (`15.84` / `17.00` / `0`) | `62.5` (`15.99` / `17.00` / `0`) | Smooth 60Hz |
| `GST_PLUGIN_SCANNER` warnings | `3` | **`0`** | **Eliminated** |

*(At +60s/+120s, the 4 processes are the 3 base processes + the intentionally opened PTY `bash` shell.)*

## 30-Minute Real Soak Test (`docs/verification/v1.5.1/soak-30m.json`)
- Duration: `1,800s` (`31` samples, cycling all 5 workspaces every minute)
- `0 min`: `245.72 MiB` · `3 procs` · `72 FDs`
- `5 min`: `265.16 MiB` · `3 procs` · `75 FDs`
- `10 min`: `278.05 MiB` · `3 procs` · `75 FDs`
- `15 min`: `285.40 MiB` · `3 procs` · `76 FDs`
- `20 min`: `290.00 MiB` · `3 procs` · `76 FDs`
- `25 min`: `294.16 MiB` · `3 procs` · `76 FDs`
- `30 min`: `302.93 MiB` · `3 procs` · `76 FDs` (max `313.87 MiB`, reclaimed down `10.94 MiB`)
- Checks: `completed_full_duration: true`, `stayed_alive: true`, `no_panic: true`, `no_gst_scanner_warning: true`, `procs_stable: true` (`max_procs: 3`), `graceful_shutdown: true`.
- Extended 120-minute soak: **UNVERIFIED** (30-min soak completed).
