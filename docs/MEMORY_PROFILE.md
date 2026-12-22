# Memory Profile, Subprocess Supervision & Soak (`v1.5.3`)

Evidence:
- `v1.5.3`: [`idle-ram.json`](verification/v1.5.3/idle-ram.json) · [`stress-5min-soak.json`](verification/v1.5.3/stress-5min-soak.json)
- `v1.5.2` historical: [`soak-30m.json`](verification/v1.5.2/soak-30m.json) · [`native-e2e.json`](verification/v1.5.2/native-e2e.json)
- `v1.5.1` historical: [`stress-plateau.json`](verification/v1.5.1/stress-plateau.json) · [`soak-30m.json`](verification/v1.5.1/soak-30m.json)

## Root Causes Protected (`v1.5.1` → `v1.5.3`)
- Shared voice discovery cache (`discovery_sem = 2`, `watch::channel` single-flight dedup, `300s` TTL) and `15s` cached hardware probe remain active.
- The Universal Tool Broker still runs in-process, with **no extra FrameBridge instance and no idle AI model or worker spawn**. The `1.5.3` loopback HTTP MCP server binds an ephemeral `127.0.0.1:0` port per active run and shuts down immediately at run end (zero idle port/RAM).
- Public research cache remains bounded at `32` entries / `120s` TTL (`≤ 2 MiB` max body data) with single-flight coalescing; errors are never cached.
- ACP child processes are bounded by process-group kill (`killpg(SIGKILL)`) on cancel/drop; `synth_edge_tts` bounded retry retains only a 1 KiB stderr tail and removes its `0700` temp directory on drop.
- `Edge TTS` zero-config provider resolution adds no background worker; it only resolves the existing discovered built-in provider row.

## Final `v1.5.3` Measurements (rebuilt AppImage)
| Check | Result | Notes |
| --- | --- | --- |
| Idle (`:245`, `1600×1000`, 35 s) | **`238.78 MiB` PSS** / `477.27 MiB` RSS | Startup 5 s `240.19 MiB` PSS, `133` FDs, `4` procs, `exit 0`; startup RAF `62.6 fps`, `avg 15.98 ms`, `p95 17.00 ms`, `dropped 1` |
| Stress startup (`:242`, `2560×1440`) | `241.42 MiB` PSS / `478.31 MiB` RSS | `134` FDs, `4` procs, GPU VRAM `26 MiB` (`nvidia-smi`); RAF `62.6 fps`, `avg 15.97 ms`, `p95 17.00 ms`, `dropped 1` |
| GUI resize matrix | **6/6 exact** | `1024×768`, `1280×720`, `1366×768`, `1440×900`, `1920×1080`, `2560×1440` |
| After `100` workspace switches | `273.38 MiB` PSS | `134` FDs, `4` procs, GPU VRAM `26 MiB` |
| After `100` Audio Studio toggles | `282.00 MiB` PSS | `134` FDs, `4` procs, `0` orphans |
| Recovery over `120 s` | `282.0 → 281.8 MiB` PSS | Flat, `133` FDs, `4` procs |
| 5-minute mixed soak (`181.8 s`, 6 samples) | **`279.89 → 280.11 MiB` PSS** | **`+0.22 MiB` drift**, FDs flat `133`, `4` procs, GPU VRAM `26 MiB`, `exit 0` |

## Historical Comparison (30-minute soak)
| Metric | `v1.5.2` Final (30-min soak, `:225`, `1600×1000`) | `v1.5.3` Final (5-min mixed soak, `:242`, `2560×1440`) | Notes |
| --- | --- | --- | --- |
| Soak start → end PSS | `341.55 → 341.93 MiB` (`+0.38 MiB` over `1,800 s`) | `279.89 → 280.11 MiB` (`+0.22 MiB` over `181.8 s`) | Different display size/run length; both flat |
| Idle/startup PSS | `239.92 MiB` startup (`30s → 1,800s` flat) | `238.78 MiB` at 35 s idle; `241.42 MiB` stress startup | No significant idle RAM increase |
| FDs / procs / exit | `137 → 137`, `4` procs, `exit 0` | `133 → 133`, `4` procs, `exit 0` | No FD leak — ACP/loopback shutdown clean |
| Orphans | `0` | `0` | Process-group cleanup verified |

*Notes: A fresh 30-minute soak was not rerun on `1.5.3`; the `1.5.3` 5-minute mixed soak (workspace switches + Audio Studio toggles + recovery) passed, and the `1.5.2` 30-minute soak remains historical reference. `nvidia-smi` reported `26 MiB` used globally during the final `:242` run; no per-process GPU attribution is claimed. The 120-minute extended soak was not run.*
