# Memory Profile, Subprocess Supervision & Soak (`v1.5.4`)

Evidence:
- `v1.5.4`: [`idle-benchmark.json`](verification/v1.5.4/idle-comparison/idle-benchmark.json) · [`soak-report.json`](verification/v1.5.4/soak/soak-report.json) · [`lifecycle-stress.json`](verification/v1.5.4/soak/lifecycle-stress.json) · [`final-targeted-checks.json`](verification/v1.5.4/final-targeted/final-targeted-checks.json)
- `v1.5.3` historical: [`idle-ram.json`](verification/v1.5.3/idle-ram.json) · [`stress-5min-soak.json`](verification/v1.5.3/stress-5min-soak.json)
- `v1.5.2` historical: [`soak-30m.json`](verification/v1.5.2/soak-30m.json)

## Paired Idle Benchmark (`v1.5.3` vs Final `v1.5.4` AppImage)
| Metric | `v1.5.3` AppImage | Final `v1.5.4` AppImage | Delta |
| --- | ---: | ---: | ---: |
| Mapped window (`ms`) | `374` | `326` | `-48 ms` |
| Backend setup (`ms`) | `112` | `100` | `-12 ms` |
| Startup 5 s PSS / RSS (`MiB`) | `402.29` / `621.25` | `408.63` / `629.02` | `+6.34` / `+7.77` |
| Idle 30 s PSS / RSS (`MiB`) | `400.71` / `619.86` | `406.91` / `627.49` | **`+6.20`** / `+7.63` |
| File descriptors / processes | `136` / `4` | `136` / `4` | `0` / `0` |
| Startup RAF FPS / p95 / dropped | `61.8` / `17.00 ms` / `0` | `61.6` / `17.00 ms` / `0` | flat |

## Deterministic Lifecycle Stress (`v1.5.4`)
- `50` project cycles + `100` media cycles: **`96 ms`**, `fdBefore: 121` → `fdAfter: 138`, `sqliteIntegrity: "ok"`, **`pass: true`** ([`lifecycle-stress.json`](verification/v1.5.4/soak/lifecycle-stress.json)).

## 30-Minute Active Mixed-Workload Soak (Final `v1.5.4` AppImage)
- Duration: **`1800.2 s`** (`60` samples), **`774` soak actions**: `100` workspace switches, `100` Audio Studio toggles, `100` dropdowns, `50` theme switches, `50` project switches, `3` ZeroTTS generations, `6` play/pauses.
- **Total tree PSS** (includes idle ZeroTTS `python` worker kept warm after the 3 TTS calls): `1932.81 → 1949.01 MiB` (**`+16.20 MiB`**, max `1971.0 MiB`); the single ZeroTTS `python` process held flat at **`1,359.6 → 1,359.0 MiB`** throughout the 30 minutes (`19` FDs).
- **Core FrameBridge + WebKit PSS** (excluding the warm ZeroTTS worker): `605.07 → 621.86 MiB` (**`+16.79 MiB`**), `coreFirstFds: 148 → coreLastFds: 148`, `coreProcs: 4 → 4`.
- **Stability verdict**: `memoryStable: true`, `fdsStable: true` (`167 → 167` total), `noOrphans: true` (`[]`), `exitZero: true` (`0`).
- **Pre-soak script misses (honest note)**: the soak JSON records `counts: false`, `noErrors: false`, `pass: false` solely because the pre-soak driver concatenated `hold-openhold-open` on `agent_cancel` attempt 2 (`2/3` recorded) and clicked stale `Render Draft` coordinates (`0/2` recorded). Both checks were subsequently verified **PASS** on the exact same AppImage binary in [`final-targeted-checks.json`](verification/v1.5.4/final-targeted/final-targeted-checks.json) (`native_render_draft` PASS, `agent_cancel_3x` `3/3` cancelled / `0` orphans).
- **GPU VRAM**: `gpuVramMb: null` (no active NVIDIA driver reported in this session — **UNVERIFIED**).
- **120-minute extended soak**: not run (**UNVERIFIED**).

## Historical Comparison
| Run | Duration | Core PSS Start → End | Core FDs | Orphans | Exit |
| --- | ---: | --- | --- | ---: | ---: |
| `v1.5.2` final soak (`:225`) | `1,800 s` | `341.55 → 341.93 MiB` (`+0.38`) | `137 → 137` | `0` | `0` |
| `v1.5.3` final soak (`:242`) | `181.8 s` | `279.89 → 280.11 MiB` (`+0.22`) | `133 → 133` | `0` | `0` |
| `v1.5.4` final active soak (with 3 ZeroTTS calls) | `1,800.2 s` | `605.07 → 621.86 MiB` (`+16.79`; `+1,359 MiB` flat Python worker) | `148 → 148` | `0` | `0` |
