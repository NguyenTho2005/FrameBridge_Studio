# FrameBridge Studio Editorial Release

This is an in-place update of the Rust/Tauri studio. The production layout uses outlined cards and static editorial artwork in the Production Hub and neutral, compact panels in Video Studio. The redesign uses the existing project, terminal, agent, script and media entry points.

## Baseline audit

The starting source already contained the three workspaces, project import and archive, persistent preferences, dynamic model discovery, custom CLI and HTTP configuration, engine adapters, snapshots, file watching, media import, the real multi-track timeline and waveform, terminal tabs and three packages. The prior evidence is retained in [Performance and tests](PERFORMANCE_AND_TESTS.md). The working directory had no Git commits, so the existing DEB was used as the native baseline. Its original package checksums were verified before the build.

## Runtime and memory changes

- Settings and Agent Manager split out of the initial JavaScript chunk. The main chunk changed from 345.58 kB to 329.36 kB, or roughly 4.7% smaller before gzip. Vite reports 103.59 kB and 100.50 kB gzip.
- Guarded project, session, preview metadata and model responses against stale selections. Added late-listener cleanup for the full studio and terminal.
- Grouped streaming agent output by message and frame. The in-progress visible log is limited to 150 lines per message. Existing persisted session data remains in SQLite.
- Moved asset listing, media probing, waveform extraction, thumbnail generation, timeline building and engine/skill discovery off the synchronous command path. The waveform decoder works against a stream and builds bounded buckets. One hour of the previous mono 4 kHz float32 PCM stream occupied about 55 MiB before peak extraction. The new method uses a reader plus at most 1,600 peaks per result. The 48-entry waveform cache is keyed by file identity and buckets.
- Added PTY reader backpressure through a 16-chunk queue and removed timed polling when the queue is idle. Frontend output listeners attach before the PTY starts, and repeated resize events at the same row/column size skip IPC. Collapsed sessions keep their scrollback.
- Used WebKit offscreen rendering containment for sidebar rows and chat cards, the existing virtual model and media selectors, and the timeline's existing viewport culling. The project and chat data are still loaded into frontend state.

## Verification

`pnpm test` passed 10 tests across five suites. `pnpm build` completed TypeScript checking and Vite bundling. The Rust suite passed 14 library tests, two acceptance tests and one real PTY stream test. Compared with baseline, the added cases cover out-of-order responses, the final waveform bucket, a 1 MiB lossless PTY transfer, and dry-run and symlink handling in the cleanup script.

The Rust acceptance checks exercise project persistence, engine template creation, byte ranges, FFmpeg/FFprobe media and waveform fixtures, agent runner status handling and cancellation, and real PTY I/O. Host discovery found OpenCode, Codex CLI, Claude Code, Gemini CLI, Antigravity, RAEA 0.1.16, and 134 skills. Xkiro and a headless HyperFrames CLI were unavailable. The OpenCode model-list probe in the sandbox could not write its host log, so it returned an error instead of a verified live catalog in that test. The hosted/custom HTTP request flow and provider-authenticated generation were not exercised.

A native terminal command produced output, and closing and reopening the drawer retained the same shell and scrollback. Native layout captures use an actual Tauri application with a separate XDG profile and real FFmpeg output. The fixture's timelines are based on the source HTML and the generated audio. The test does not depend on a browser mock.

## Playback and remaining coverage

The H.264/AAC fixture probed cleanly through GStreamer, but WebKitGTK reported `FormatError` in both the original and redesigned native releases. The studio keeps its system-player action and shows a localized warning outside the video. Successful in-webview playback and its synchronized scrubbing performance could not be established for this fixture.

The inspection used one Linux Mint 22.3 host with WebKitGTK 2.52.6 and FFmpeg 6.1.1. JavaScript heap, OS-cache-cold boot, interactive frame timing, very large project stress and long-session leak testing still lack controlled measurements. The visual and unit checks do not constitute a complete bilingual walkthrough of third-party errors or every agent/provider combination.

## Native screenshots

| Scenario | Capture |
| --- | --- |
| Existing release, empty studio | [Before](screenshots/neo-brutalism-before.png) |
| Redesigned release, empty studio | [After](screenshots/neo-brutalism-after.png) |
| Outlined Production Hub | [Dashboard](screenshots/neo-brutalism-dashboard.png) |
| Video Studio at 100% scale | [1280×720](screenshots/neo-brutalism-1280x720-vi.png), [1366×768](screenshots/neo-brutalism-1366x768-vi.png), [1920×1080](screenshots/neo-brutalism-1920x1080-vi.png), [2560×1440](screenshots/neo-brutalism-2560x1440-vi.png) |
| Video Studio at GTK 200% scale | [2560×1440 physical](screenshots/neo-brutalism-2560x1440-scale2-vi.png) |
| Real shell output retained after collapsing and reopening | [Terminal](screenshots/neo-brutalism-pty-restored-vi.png) |

At 200% scaling, the native minimum size of 1024×640 logical pixels becomes 2048×1280 physical pixels. The scaled checks reached that minimum and 2560×1440. At 1280×720 with the terminal open and a video warning visible, the preview area becomes small. Collapsing or resizing the terminal reclaims the viewport.

## Packages

| Package | Baseline bytes | Release bytes |
| --- | ---: | ---: |
| AppImage | 85,400,056 | 85,420,536 |
| DEB | 4,203,782 | 4,232,514 |
| RPM | 4,205,484 | 4,240,797 |

All three staged artifacts passed `sha256sum -c SHA256SUMS`. Their executable payloads and the release binary have ELF Build ID `78ffaacc327c06133a1036adf3cbc7d318ae89f1`. The Linux desktop launcher and metainfo are present. The extracted payloads contain no project database or credential store.

DEB and RPM payloads opened the native window on the Mint test host. The extracted AppImage also opened a native window. Its run reported a GStreamer `appsink` warning. FUSE mounting and system-wide DEB/RPM installation were not exercised. The AppImage build used `APPIMAGE_EXTRACT_AND_RUN=1` for the linuxdeploy tools on this host.

## Matched before and after measurements

Linux Mint 22.3, X11, fixed host and WebKitGTK version. Each pair used the same window geometry and fixture, eight seconds to settle, then a three-second process sample. The first launch is the first run of that benchmark profile. The second launch reuses it. Window mapping measures when the native window appears in the window manager. Backend setup and settled frame callbacks are separate metrics.

| Scenario | Mapped before → after | Backend before → after | Tree PSS before → after | Tree RSS before → after | CPU before → after |
| --- | ---: | ---: | ---: | ---: | ---: |
| Empty, first launch | 99 → 103 ms | 144 → 143 ms | 242.22 → 245.29 MiB | 499.83 → 503.20 MiB | 11.57% → 0.00% |
| Empty, second launch | 101 → 77 ms | 146 → 142 ms | 236.78 → 231.16 MiB | 494.35 → 488.61 MiB | 0.00% → 0.33% |
| Video and PTY, first launch | 98 → 73 ms | 151 → 137 ms | 265.97 → 267.89 MiB | 527.64 → 529.74 MiB | 2.65% → 3.30% |
| Video and PTY, second launch | 105 → 100 ms | 152 → 142 ms | 256.23 → 261.31 MiB | 517.86 → 522.75 MiB | 2.99% → 2.32% |

CPU is expressed as a percentage of one core. The first-launch idle CPU variance reflects ongoing initialization and is not evidence of a sustained CPU improvement. The idle target of 200 MiB PSS was missed. The matched video-and-terminal sample was under 300 MiB PSS, with an increase of 5.08 MiB in the warm sample. Its core app and WebKit processes accounted for 254.92 MiB and Bash added 6.39 MiB. The warm idle breakdown was 69.23 MiB for FrameBridge, 15.39 MiB for the WebKit network process and 146.54 MiB for the WebKit web process. No external agent or rendering engine was present in these settled samples. An early RPM smoke sample caught two external discovery processes at 113,529 KiB and 120,845 KiB PSS, reported separately from the studio.

Settled frame callbacks on the second launch averaged 16.19 ms (61.8 FPS) for the empty studio and 16.07 ms (62.2 FPS) with the video fixture and terminal. Both recorded 17 ms p95 and zero callbacks above the benchmark's 20 ms threshold. The first redesigned empty launch had no frame sample. These timings characterize settled callbacks, not video decoding or interaction latency.

The standalone PTY regression transferred 1 MiB of real shell output in 43 batches with exact byte verification. One run reached the first payload in 149 ms and the complete payload in 176 ms, including shell startup. This is a backend run rather than a rendering or typing latency measurement. See the [raw native samples](benchmarks/native-runtime.json).

### Short project-switch check

A release DEB window switched repeatedly between two registered projects with local video, cycled the theme and collapsed and reopened its one PTY. The database confirmed that both projects were opened. The process tree still contained one shell at the end. Total PSS rose from 269.50 to 290.33 MiB. WebKit's web process accounted for about 19.18 MiB of the increase. A single before/after run cannot distinguish reuse of engine caches from retained resources across longer sessions.

## Development storage

After verifying and staging the packages, `pnpm clean:build --dry-run` reported 4,182,047,147 bytes of reproducible data. The cleanup removed the Rust target tree, Vite output and its local cache. Apparent workspace size excluding Git metadata changed from 4,318,839,858 bytes to 247,976,275 bytes at the time of cleanup. Source, lockfiles, dependencies, the local build sysroot, documentation and all three staged packages were retained. The SHA256 manifest passed again after cleanup.
