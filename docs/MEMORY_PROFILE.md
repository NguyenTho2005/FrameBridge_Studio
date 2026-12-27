# Memory Profile, Subprocess Supervision & Soak (`v1.6.1` RC)

Evidence:
- `v1.6.1`: [`idle-bench.log`](verification/v1.6.1/idle-bench.log) · [`soak-ui.log`](verification/v1.6.1/soak-ui.log) · [`soak-prod/summary.json`](verification/v1.6.1/soak-prod/summary.json) · [`webkit-startup-check.log`](verification/v1.6.1/webkit-startup-check.log)
- `v1.6.0`: [`soak-prod/summary.json`](verification/v1.6.0/soak-prod/summary.json)
- `v1.5.5`: [`soak-rc/summary.json`](verification/v1.5.5/soak-rc/summary.json)

## Paired Idle Benchmark (`v1.6.0` vs `v1.6.1` DEB, 30 s idle, Xephyr)

| Metric | `v1.6.0` | `v1.6.1` | Delta |
| --- | ---: | ---: | ---: |
| Startup PSS (`MiB`) | `278.02` | **`277.07`** | `−0.95 MiB` |
| Idle 30 s PSS (`MiB`) | `276.03` | **`275.09`** | `−0.94 MiB` |
| File descriptors / processes | `115` / `3` | `115` / `3` | `0` / `0` |
| rAF (`avg` / `p95` / `max` / `fps` / `dropped`) | `16.17` / `17.00` / `17.00 ms` / `61.9` / `0` | `16.18` / `17.00` / `17.00 ms` / `61.8` / `0` | flat |

## WebKitGTK `MemoryPressureSettings` Ordering Fix
- `v1.6.1` calls `set_strict_threshold(0.75)` before `set_conservative_threshold(0.55)` (`memory_limit=256`, `poll_interval=5.0`, `kill_threshold=0.0`) prior to `tauri::Builder::default()`.
- Verified **`0` `webkit_memory_pressure_settings` / `CRITICAL` warnings** on DEB, RPM, AppImage, `live-codex-e2e`, and post-cleanup launch.

## UI Stress & Worker Cleanup (`v1.6.1`, `soak-ui --quick`)
- `pass: true`, `coreFirstPssMiB: 390.05 → coreLastPssMiB: 403.94` (`+13.89 MiB`), `coreFds: 506 → 506`, `coreProcs: 3`, `totalPss: 1698.38 → 1712.26 MiB` (includes warm ZeroTTS worker), `noOrphans: true`, `noPersistentZombies: true`, `exitZero: true`, `errors: []`.

## Active Multi-Project Production Soak (`v1.5.5` → `v1.6.0` → `v1.6.1`)

| Metric | `v1.5.5` (`63` cycles, `42` exports) | `v1.6.0` (`22` cycles, `16` exports) | `v1.6.1` (`22` cycles, `16` exports) | `v1.6.1` vs `v1.6.0` |
| --- | ---: | ---: | ---: | ---: |
| Baseline PSS | `229.82 MiB` | `283.23 MiB` | **`278.89 MiB`** | `−4.34 MiB` |
| Recovery first 5 | — | `306.75 MiB` | **`302.05 MiB`** | `−4.70 MiB` |
| Recovery last 5 | — | `343.56 MiB` | **`328.22 MiB`** | **`−15.34 MiB`** |
| Recovery peak | — | `359.34 MiB` | **`335.59 MiB`** | **`−23.75 MiB`** |
| Post-`90 s` idle PSS | `430.38 MiB` | `338.39 MiB` | **`328.17 MiB`** | **`−10.22 MiB`** |
| `idle_delta_MiB` | `+200.56 MiB` | `+55.16 MiB` | **`+49.28 MiB`** | **`−5.88 MiB`** |
| Peak export PSS | `615.96 MiB` | `489.08 MiB` | `522.77 MiB` | `+33.69 MiB` *(transient)* |
| Recovery slope (`MiB/min`) | `5.65 MiB/min` | `2.93 MiB/min` | **`2.27 MiB/min`** | **`−22.5%`** |
| Rust main PSS (`first → idle`) | — | `87.80 → 88.63 MiB` | **`86.05 → 84.04 MiB`** | **`−2.01 MiB`** (zero leak) |
| WebKitNetworkProcess PSS | — | `15.23 → 15.97 MiB` | **`15.24 → 15.95 MiB`** | flat |
| WebKitWebProcess PSS | — | `180.20 → 233.78 MiB` | **`177.61 → 228.18 MiB`** | `−5.60 MiB` |
| Total FDs (`baseline → idle`) | `115 → 121` | `116 → 123` | **`116 → 123`** | flat |
| GPU VRAM | `null` (no driver) | `null` (no driver) | `null` (no driver) | UNVERIFIED |

*Idle plateau (`idle-3..idle-6`, `45–90 s`):* `328.17`, `328.17`, `328.16`, `328.17 MiB`.

## Open Follow-Up
- Run an extended `60–120 min` soak and profile VRAM on GPU hardware before upgrading Linux x86_64 from `Release Candidate` to `Stable`.
