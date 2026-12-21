# Performance Benchmarks — FrameBridge Studio `v1.3.0` final stabilization

Matched environment: Linux X11, Xephyr 1600×1000×24, isolated fresh XDG profiles, final packaged
artifacts. Raw JSON: `docs/verification/final/performance-final.json`,
`docs/verification/final/workspace-pss-final.json`, `docs/verification/final/long-session-soak.json`.
Release profile: `opt-level="z"`, fat LTO, `codegen-units=1`, `strip="symbols"`, `panic="abort"`,
`debug=false`.

## Idle startup / memory (matched final session)

| Metric | v1.2.0 DEB cold | final v1.3.0 DEB cold | v1.2.0 warm | final v1.3.0 DEB warm |
| --- | ---: | ---: | ---: | ---: |
| Window mapped (ms) | 111 | 110 | 110 | 113 |
| Backend setup (ms) | 155 | 158 | 138 | 176 |
| Total process-tree PSS (MiB) | 218.88 | **216.81** | 216.29 | **216.91** |
| Processes | 3 | 3 | 3 | 3 |
| rAF avg / p95 (90 samples, ms) | 16.02 / 17.00 | 16.00 / 17.00 | 15.99 / 17.00 | 15.99 / 17.00 |
| rAF FPS / dropped frames | 62.4 / 1 | 62.5 / 1 | 62.5 / 1 | 62.5 / 1 |
| NLE initialized / `nle.db` created | false / no | false / no | false / no | false / no |

- Idle PSS: final −2.07 MiB cold / +0.62 MiB warm vs v1.2.0 in this matched run (no regression; small
  run-to-run WebKit cache variance; earlier matched run in this task also showed −0.18/+0.04 MiB).
- Backend setup: ~158–176 ms vs v1.2.0 138–155 ms (+3–38 ms) due to added v1.3 review/modality code,
  unchanged by `opt-level="z"`; window mapping remains ~110 ms.
- NLE runtime and its SQLite DB remain lazy; no extra processes or idle agent children.

## Final package runtime (AppImage)

| Path | Mapped (ms) cold / warm | PSS (MiB) cold / warm | Processes | rAF |
| --- | ---: | ---: | ---: | --- |
| AppImage direct FUSE | 271 / 271 | 250.55 / 254.32 | 3 | 62.5–62.6 fps, p95 17 ms, 1 dropped |
| AppImage extract-and-run (`APPIMAGE_EXTRACT_AND_RUN=1`) | 374 / 328 | 257.59 / 254.02 | 4 (incl. extract helper) | 62.5 fps, p95 17 ms, 1 dropped |

FUSE direct launch is now verified (no extraction) and reaches the window in ~271 ms with 3
processes. Extract-and-run additionally includes the self-extraction helper process.

## Active workspace PSS (final DEB, 1440×828, same session, project with MP4 loaded)

| Workspace state | PSS (MiB) | Processes |
| --- | ---: | ---: |
| Video Studio loaded (no review panel) | 374.54 | 3 |
| Video Studio + AI Review panel open | 383.15 (+8.61) | 3 |
| Script Studio | 309.51 | 3 |
| Video Editor (lazy NLE initialized) | 326.81 | 3 |
| Video Editor + AI Review panel open | 315.86 | 3 |
| Dashboard after leaving editor | 316.10 | 3 |
| Clean exit | exit 0 | — |

Values vary with WebKit renderer cache state between runs (previous pass measured 322.86–335.44 MiB
for Video Studio). Process count stayed at 3 throughout; clean exit 0.

## Short practical long-session soak (final DEB, 1440×900 Xephyr)

40 cycles of switching through all four workspaces (Video Studio → Script Studio → Video Editor →
Dashboard; 144 s of continuous interaction) with a real H.264/AAC MP4 project loaded:

- Processes remained **3** throughout; no crash, panic, or early exit; graceful exit 0.
- Total PSS samples: 377.45 (start) → 352.54 (cycle 5) → 360.34 (10) → 380.57 (15) → 388.82 (20) →
  404.85 (25) → 416.25 (30) → 437.35 (35) → **439.33 MiB** (cycle 40).
- Memory rose ~62 MiB over 40 workspace switch cycles and had not clearly plateaued within 144 s.
  This is a short practical soak only; a 2-hour mixed session, active-review memory-ramp tests and
  GPU utilization measurement remain **UNVERIFIED**. Raw: `long-session-soak.json`.

## Live workflow latency (final source)

| Workflow | Elapsed | Notes |
| --- | ---: | --- |
| Codex NLE multimodal review + refinement + export + revert | 16.28 s | live `live_review_e2e` NLE |
| Codex RAEA multimodal review + coding-agent refinement + draft/final MP4 + revert | 142.16 s | live `live_review_e2e` RAEA |
| Codex HyperFrames generation + validation + draft render + multimodal review + refinement + comparison + final MP4 + revert | 154.92 s | live HyperFrames E2E |
| Codex NLE onboarding read/edit/rollback | 22.17 s | live protocol onboarding |
| Codex advanced natural-language keyframes | 36.83 s | live advanced contract |
| Agent chat matrix (catalog+chat+optional resume) | Codex 8.89 s; OpenCode 6.55 s; Antigravity 30.22 s; Gemini 6.07 s | live test harness |

Budgets remain bounded by the review systems (NLE: 2 passes, 18 frames, 480 px edge, 180 s, 256
MiB; Studio: 2 iterations, 4 agent calls, 18 frames, 480 px, 600 s, 512 MiB). Agent token usage is
not aggregated (`tokensReported = null`).

## Sizes before / after final optimization

| Artifact | Original baseline | Final | Change |
| --- | ---: | ---: | ---: |
| Rust release binary | 12,796,952 B | 11,664,376 B | −1,132,576 B (−8.85%) |
| AppImage compressed | 171,424,248 B | 150,813,176 B | −20,611,072 B (−12.02%) |
| AppImage extracted / installed | 497,388,942 B | 421,380,083 B | −76,008,859 B (−15.28%) |
| DEB compressed | 5,973,576 B | 5,297,662 B | −675,914 B (−11.32%) |
| RPM compressed | 5,975,480 B | 5,330,849 B | −644,631 B (−10.79%) |
| Frontend `dist/assets` raw/gzip | 1,007,109 / 276,968 B | unchanged | 0 |

## Not measured / limitations

- 2-hour soak, GPU utilization measurement, preview/4K long-project seek latency and token
  aggregation remain UNVERIFIED.
- Direct FUSE launch was tested for the final AppImage; extract-and-run also tested. System-wide
  root package installation was not performed (no passwordless sudo).
