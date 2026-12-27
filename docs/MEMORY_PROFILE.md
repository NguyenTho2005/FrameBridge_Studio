# Memory Profile, Subprocess Supervision & Soak (`v1.6.0` RC)

Evidence:
- `v1.6.0`: [`idle-benchmark.json`](verification/v1.6.0/idle-bench/idle-benchmark.json) · [`soak-ui.log`](verification/v1.6.0/soak-ui.log) · [`soak-prod/summary.json`](verification/v1.6.0/soak-prod/summary.json)
- `v1.5.5`: [`soak-rc/summary.json`](verification/v1.5.5/soak-rc/summary.json)

## Paired Idle Benchmark (`v1.5.5` vs `v1.6.0` DEB, 30 s idle, Xephyr)

| Metric | `v1.5.5` | `v1.6.0` | Delta |
| --- | ---: | ---: | ---: |
| Mapped window (`ms`) | `191` | `191` | `0 ms` |
| Backend setup (`ms`) | `296` | `300` | `+4 ms` |
| Rust main PSS (`30 s` idle) | `94,411 KiB` (`92.20 MiB`) | `90,039 KiB` (`87.93 MiB`) | **`−4.27 MiB`** |
| Total tree PSS (`30 s` idle) | `292,345 KiB` (`285.49 MiB`) | `289,204 KiB` (`282.43 MiB`) | **`−3.07 MiB`** |
| Total tree RSS (`30 s` idle) | `581,304 KiB` (`567.68 MiB`) | `573,116 KiB` (`559.68 MiB`) | **`−8.00 MiB`** |
| Idle CPU (`startup_5s → idle_30s`) | `+169` ticks (`~6.76%` 1 core) | `+13` ticks (**`~0.52%` 1 core**) | **`−92%`** |
| File descriptors / processes | `115` / `3` | `115` / `3` | `0` / `0` |
| Xephyr software rAF (`avg` / `p95` / `fps`) | `32.16` / `33.00 ms` / `31.1` | `32.00` / `33.00 ms` / `31.2` | flat |

*(Note: at `5 s` startup, `v1.6.0` briefly spiked to `650.18 MiB` while background agent discovery probed `xkcode` (`376.7 MiB` PSS), which exited cleanly before the `30 s` sample.)*

## UI Stress & Worker Cleanup (`v1.6.0`, `soak-ui` `--quick`)
- `pass: true`, `coreFirstPssMiB: 394.30 → coreLastPssMiB: 399.06` (`+4.76 MiB`), `coreFds: 506 → 506`, `totalPss: 1678.59 → 1683.35 MiB` (includes warm ZeroTTS worker), `noOrphans: true`, `noPersistentZombies: true`, `exitZero: true`, `errors: []`.

## Active Multi-Project Production Soak (`v1.5.5` vs `v1.6.0`)

| Metric | `v1.5.5` (`1,824 s`, `63` cycles, `42` exports) | `v1.6.0` (`941 s` + `90 s` idle, `22` cycles, `16` exports) | Change |
| --- | ---: | ---: | ---: |
| Baseline PSS | `229.82 MiB` | `283.23 MiB` | — |
| Post-`90 s` idle PSS | `430.38 MiB` | **`338.39 MiB`** | **`−91.99 MiB`** |
| `idle_delta_MiB` | `+200.56 MiB` | **`+55.16 MiB`** | **`−72.5%`** |
| Peak export PSS | `615.96 MiB` | **`489.08 MiB`** | **`−126.88 MiB`** |
| Recovery slope (`MiB/min`) | `5.65 MiB/min` | **`2.93 MiB/min`** | **`−48.1%`** |
| Rust main PSS | — | **`87.80 → 88.63 MiB` (`+0.83 MiB`)** | flat |
| WebKitNetworkProcess PSS | — | `15.23 → 15.97 MiB` (`+0.74 MiB`) | flat |
| WebKitWebProcess PSS | — | `180.20 → 233.78 MiB` (`+53.58 MiB`) | gentle DOM growth (88 msgs) |
| Total FDs (`baseline → idle`) | `115 → 121` | `116 → 124 (cycles 1..22) → 123` | flat |
| GPU VRAM | `null` (no driver) | `null` (no driver) | UNVERIFIED |

## Open Follow-Up
- Fix `webkit_memory_pressure_settings_set_conservative_threshold` call order (set `strict_threshold` before `conservative_threshold`) in `v1.6.1` to eliminate the GTK CRITICAL log and verify `WebKitWebProcess` plateau in a 60–120 min soak.
