# FrameBridge Studio 1.5.4 · Concurrent production

**Release Candidate · 2026-12-25.** The current source has no new distributable. Test binaries are identified in [test-binaries.sha256](test-binaries.sha256). All new production fixtures use separate temporary XDG profiles, SQLite databases and project directories. Screenshots come from the native Linux Tauri executable under Xephyr. Hardware GPU acceleration and display scaling were not established.

## Reproduction and isolation

- Holding a SQLite writer for six seconds reproduced the [project load error](before/locked.png). Opening a project used to persist the whole record before returning. The new command reads and validates the project, then updates only its last-opened timestamp asynchronously with a bounded busy timeout and monotonic comparison. [Opening under contention](final-queue/locked.png) and deferred timestamp persistence were checked. Other load failures such as inaccessible folders remain possible.
- Project ownership stays with the run. A project lease prevents competing agent and direct render writes. NLE checks revisions in the SQLite update itself. Autosave and manual saves share a serialized write path. SQLite integrity checks run after each stress cycle.
- [Two projects](final-queue/both.png) used independent local CLI processes. [Cancel A](final-queue/cancel.png) left B running to completion. [One render slot](final-queue/progress-6.png) caused B to wait while A rendered. [Increasing the limit](three/three.png) admitted three processes in parallel. The [native samples](three/samples.jsonl) show 3 processes before work, 6 during overlap and 3 after completion. This exercises admission and ownership, with no claim about provider quotas.
- [Mixed engines](mixed-final/database.json) overlapped with two render slots. The initial RAEA scene failed its floor check for a prolonged static hold. A frame-driven progress wipe corrected the fixture. [The two running jobs](mixed-final/queued.png) were observed together in SQLite and the UI. Both video streams decoded via FFmpeg. RAEA reported checks waiting for voice or cloud analysis on the silent clip.
- [Broker evidence](broker-final/verified.json) uses a local JSON-RPC adapter. It discovers tools, requests permission, calls ZeroTTS, downloads distinct [Twemoji graphics](https://github.com/twitter/twemoji/blob/master/LICENSE-GRAPHICS) with attribution and renders through HyperFrames. Each 4 s test card has H.264 640×360 and AAC. The test enforces local file ownership, different hashes and successful decoding of both streams. [Aeri playback](broker-final/aeri-playback.png) and [CapCraft playback](broker-final/capcraft-playback.png) were captured after restarting the app. The images use fixed licensed URLs. This test does not cover autonomous search, karaoke, Edge TTS or creative review.
- [Provider attempt](live2/both.png) and [database state at interruption](live2/database.json) show Antigravity and OpenCode using separate projects. OpenCode returned an empty response after continuations. Antigravity still had a pending run when the harness stopped. No final exports from this pair. The fixture harness did not grant general tool permissions. Other authenticated agents, same-provider pairs, provider-specific reconnects and the complete long production matrix remain unverified.

## Engines and runtime

HyperFrames and RAEA were already present. The shared registry adds a Remotion adapter, declarative project templates and optional local management of version 4.0.551. The pinned lock and template bounds were unit tested. After user approval the [native Remotion follow-up](../remotion/README.md) verified installation, real renders and playback in an isolated profile. Three-engine production and version switching remain unverified. The manager does not yet provision every external engine. Engine skill filtering, disabled skills and cache invalidation have automated tests. Automatic selection across authenticated adapters still needs live coverage.

Admission uses available memory and CPU count with per-class limits and a shared speech budget. No measured VRAM admission or per-provider quota negotiation. Standalone tools do not all publish queue events. An unknown render total uses indeterminate progress. The ring uses measured log or engine events when available and reserves 100% for completion. Per-frame percentage coverage remains incomplete for RAEA and NLE. Closing warns for tracked production runs and NLE exports. Interrupted work may require a manual restart.

## Verification and release

- [Rust](fb-full-final) 170 passed and seven live tests ignored, including security, stale revision, cancellation, isolated NLE and custom transport tests. [Frontend](fb-ui-tests-final) 59 passed. [Build](fb-ui-final) entry chunk 450.88 kB or 136.25 kB gzip. No matching archived bundle measurement. [Optimized build](fb-build-final) 14,437,464 bytes compared with 14,166,072 bytes from the archived DEB.
- Local footprint observations are allocation sizes. Existing HyperFrames agent CLI directory was 14 MiB and the existing RAEA source checkout 957 MiB. These have different contents and are not a comparison of installed engine sizes. After the broker run the two test project directories were 856 and 832 KiB. No equivalent pre-run project size trace.
- The archived RPM, AppImage and DEB are respectively 6,430,430, 152,934,904 and 6,390,256 bytes. Their SHA256 checks passed. The updated source needs new upgrade and packaging tests after the remaining gates pass. No rollback packages removed or release cleanup claimed.
- Reproduce from repository root with scripts/verify-concurrent-production.py and distinct output folders. Default duration is 1800 seconds. For single-cycle runs use --seconds 0 --long-export, optionally --mixed-engines. Use --three-agents for three overlapping local processes. scripts/verify-concurrent-broker.py takes a new folder name and an unused display number. It needs an installed ZeroTTS model, HyperFrames and network access. Only its isolated, fixed test adapter receives automated approvals.
- [Native GUI regression](gui-final/ui-e2e.json) includes 70 responsive captures over five workspaces, two themes and seven window sizes, motion settings, tactile button offsets, Script save, NLE clip and export dialog, ZeroTTS and moving preview playhead. Screenshots cover the tested UI states, not exhaustive visual inspection of every control. [Dark studio](gui-final/after-dark-video-studio-1440x900.png) · [Light studio](gui-final/after-light-video-studio-1440x900.png).

## Active load and recovery

The 30-minute test started on an intermediate binary before the last NLE, recency and engine changes. The short queue, mixed-engine, three-agent, broker and GUI checks ran again on the optimized candidate. [SQLite results](load/database.json) and [process-tree samples](load/samples.jsonl) record 75 cycles in 1,807 seconds, one session per project, 75 completed B turns, 50 completed A turns and 25 scoped A cancellations. All 50 HyperFrames exports decoded. The workload uses controlled CLI output with actual app operations, project switching and rendering. It excludes external inference, continuous TTS and sustained download load.

| Phase | Median PSS MiB | Max sampled PSS MiB | Median RSS MiB | Max sampled FDs |
| --- | ---: | ---: | ---: | ---: |
| Baseline | 281.47 | 281.47 | 555.10 | 115 |
| Single CLI | 357.33 | 457.47 | 698.77 | 138 |
| Two CLI processes | 362.61 | 460.93 | 709.47 | 156 |
| Exports | 506.11 | 1099.91 | 865.86 | 1459 |
| Between cycles | 351.16 | 454.27 | 687.76 | 119 |
| Five seconds after work | 442.60 | 442.60 | 727.18 | 119 |

After work, three processes and 20 sockets remained. No sampled PID survived app exit. Samples are phase snapshots and may miss short peaks. Other isolated Tauri tests ran concurrently for portions of the soak, affecting shared page accounting. WebKit RSS increased across the run. PSS ended 161.13 MiB above baseline. The 5 s idle observation cannot establish whether the growth is retained cache or a leak. No 120-minute result or GPU/VRAM measurements. A longer run of the final binary with a longer idle window is required before Stable.

## Matched idle benchmark

After the soak stopped, the [idle benchmark](idle/idle-benchmark.json) compared the archived 1.5.4 DEB executable and current optimized binary sequentially in fresh profiles with the same fixture and 1440×900 window. At 30 seconds idle PSS was 278.38 versus 280.72 MiB (+2.34 MiB), with three processes and 114 FDs each. CPU over the final 25 seconds was 0.20% versus 0.08% of one core. The 90 startup frame intervals averaged 16.19 versus 16.22 ms with p95 of 17 ms in both runs. This is one paired observation, not a statistically established speedup. [Archived UI](idle/before-idle.png) · [Current UI](idle/after-idle.png).
