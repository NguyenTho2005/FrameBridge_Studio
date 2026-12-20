# Performance Measurements, Automated Tests & Release Hygiene — FrameBridge Studio

This page reports the **v1.1.0 release verification** measurements first, then
preserves the historical v1.0.0 refinement measurements at the bottom.

All v1.1.0 measurements were taken on **2026-12-20** on Linux Mint 22.3 (Zena,
x86_64, kernel 6.14.0-37-generic), WebKitGTK 2.52.6, FFmpeg/FFprobe 6.1.1,
Node 24.20.0, pnpm 12.10.1, rustc/cargo 1.100.1, RAEA 0.1.16, headless
HyperFrames CLI 0.10.54 and OpenCode 2.6.5. All runs used isolated XDG
profiles and isolated Xephyr displays; no production data was touched.

Raw evidence: `test-artifacts/v1.1.0/performance/benchmark-report.json`,
`benchmark-run.log`, `raw/`, `soak-report.json`, `soak-run.log`.

---

## 1. Matched v1.0.0 vs v1.1.0 Benchmark

Method (`test-artifacts/v1.1.0/scripts/benchmark_release.py`):

- Extracted the release binaries from the **v1.0.0 DEB** and the **final v1.1.0
  DEB** (`old_binary_sha256 a710a19e…`, `new_binary_sha256 f3f55ed8…`) and ran
  both on the same host libraries and Xephyr display (`1500x1000x24`).
- **Idle** scenarios used fresh isolated profiles, first and second launch
  (12 s settle, 3 s sample window).
- **Active** scenario used byte-identical copies of one seeded profile with a
  real 640x360 H.264/AAC fixture preview loaded and the interactive PTY
  terminal open (12 s settle, 4 s sample window).
- Memory was summed with `/proc/<pid>/smaps_rollup` PSS/RSS over the complete
  process tree (`framebridge-rust-studio`, `WebKitNetworkProcess`,
  `WebKitWebProcess`, PTY `bash`). Frame timing came from the built-in
  `FRAMEBRIDGE_BENCH_RAF=1` 90-sample `requestAnimationFrame` metrics.

| Scenario | Version | Total PSS | Total RSS | Window mapped | Backend init | rAF frame timing (90 samples) |
| --- | --- | ---: | ---: | ---: | ---: | --- |
| Idle, first launch | 1.0.0 | 208.0 MiB | 468.6 MiB | 110 ms | 167 ms | 15.94 ms avg / 17.00 p95 / 18 max · 62.7 fps · 0 dropped |
| Idle, first launch | 1.1.0 | 206.6 MiB | 467.0 MiB | 110 ms | 157 ms | 15.94 ms avg / 17.00 p95 / 27 max · 62.7 fps · 1 dropped |
| Idle, second launch | 1.0.0 | 206.5 MiB | 467.1 MiB | 110 ms | 155 ms | 16.13 ms avg / 17.00 p95 / 17 max · 62.0 fps · 0 dropped |
| Idle, second launch | 1.1.0 | 206.1 MiB | 466.5 MiB | 110 ms | 168 ms | 16.14 ms avg / 17.00 p95 / 17 max · 61.9 fps · 0 dropped |
| Active media + terminal | 1.0.0 | 373.7 MiB | 660.1 MiB | 112 ms | 152 ms | 15.88 ms avg / 17.00 p95 / 17 max · 63.0 fps · 0 dropped |
| Active media + terminal | 1.1.0 | 373.0 MiB | 655.9 MiB | 109 ms | 135 ms | 15.88 ms avg / 17.00 p95 / 17 max · 63.0 fps · 0 dropped |

Deltas (1.1.0 vs 1.0.0):

- Idle first launch: **-1.4 MiB PSS (-0.67%)**, -1.6 MiB RSS, mapped/startup
  unchanged within run-to-run noise (110 ms / 157 vs 167 ms).
- Idle second launch: **-0.4 MiB PSS (-0.20%)**, -0.6 MiB RSS.
- Active media + terminal: **-0.7 MiB PSS (-0.19%)**, -4.2 MiB RSS,
  mapped 109 ms, backend init 135 ms, steady 63.0 fps with 0 dropped frames.
- The single dropped frame in 1.1.0 idle-first launch (27 ms max) was not
  reproduced in the second launch or active run (all 0 dropped); it is within
  normal host scheduling jitter for a single 90-sample window.
- Active PSS breakdown (1.0.0 → 1.1.0): Rust backend 81.5 → 78.0 MiB,
  WebKitWebProcess 268.4 → 270.6 MiB, WebKitNetworkProcess 17.6 → 18.1 MiB,
  PTY bash 6.2 → 6.2 MiB. Idle PSS breakdown (first launch): Rust backend
  76.6 → 76.7 MiB, WebKitWebProcess 116.3 → 114.8 MiB, network 15.1 → 15.1 MiB.

**Conclusion:** no measurable runtime/memory/startup regression at the tested
scenarios; the AppImage/DEB/RPM payload grew only ~0.17% (see below).

### Artifact and bundle sizes

| Artifact | v1.0.0 bytes | v1.1.0 bytes | Delta |
| --- | ---: | ---: | ---: |
| Release binary (`framebridge-rust-studio`) | 9,397,656 | 9,413,336 | +15,680 B (+0.17%) |
| DEB | 4,493,208 | 4,500,966 | +7,758 B (+0.17%) |
| RPM | 4,501,205 | 4,510,420 | +9,215 B (+0.20%) |
| AppImage | 170,117,624 | 170,129,912 | +12,288 B (+0.007%) |
| Frontend `dist/` total | 754,796 | 754,796 | unchanged |

Final v1.1.0 frontend production build: main `index-7hC_-DB6.js` 344.37 kB
(105.37 kB gzip), `index-W572dU2W.css` 29.65 kB (6.76 kB gzip), lazy
TerminalDrawer/Settings/AddAgentWizard/ScriptStudio/StudioDashboard/icons
chunks, xterm 293.54 kB, total `dist/` 754,796 B.

---

## 2. Long-Session Interaction Soak

Script: `test-artifacts/v1.1.0/scripts/soak_test.py 900` (packaged v1.1.0
AppImage, isolated profile/display :138). Target duration was 900 s; actual
run was **901.4 s, 85 cycles**. Each cycle performed project switches, video
play/pause, timeline seek, model dropdown open/Escape, media item selection,
terminal open/close, theme cycling, and every fourth/eighth cycle agent-profile
switching plus a live custom-CLI `hold-open` agent cancellation (10 cancel
cycles).

| Metric | Result |
| --- | --- |
| Actions | project_switch 170, play_pause 85, seek 85, model_dropdown 85, terminal_toggle 85, theme_switch 85, media_select 85, agent_switch 31, agent_cancel 10 |
| Cancellation failures / leftover `hold-open` processes | **0 / none** |
| Process count | 5 for every sampled cycle (AppImage wrapper + backend + WebKit network + WebKit web + one PTY `bash`; the cycle-0 sample included a transient `xkcode` discovery child instead of bash, which exited before cycle 1) |
| PTY shells per sample | at most 1 (no leaked shells) |
| Exit / post-close | exit status 0, app not alive after close, no leftover children |
| Overall soak script flag | `pass: true` (process/shell/cancel/exit criteria) |

### Memory observations (reported honestly)

Sampled total PSS over the 23 recorded samples:

| Elapsed | Cycle | Total PSS | WebKitWebProcess PSS | Notes |
| ---: | ---: | ---: | ---: | --- |
| 0 s | 0 | 678.3 MiB | 245.6 MiB | 5-process sample includes transient `xkcode` discovery child (337.9 MiB PSS); no PTY yet |
| 14 s | 1 | 423.3 MiB | 317.0 MiB | After first action cycle; PTY bash 6.3 MiB |
| 174 s | 16 | 603.2 MiB | 494.0 MiB | Steady ramp during repeated UI operations |
| 383–637 s | 36–60 | 669.6–686.4 MiB | 559.6–576.6 MiB | Roughly plateaued mid-run |
| 722–891 s | 68–84 | 761.9–776.4 MiB | 622.5–636.8 MiB | Second step, mostly WebKitWebProcess |
| Final | 85 | 776.4 MiB (RSS 1,020.5 MiB) | 633.1 MiB | Backend ~105.8 MiB, network 27.5 MiB, bash 6.3 MiB |

The soak remained stable in process count, shell count, cancellation cleanup
and exit behavior, but **WebKitWebProcess PSS grew from ~317 MiB to ~637 MiB
across 15 minutes of continuous UI churn** (with a second step near cycle 68).
No memory threshold is asserted by the soak script; this growth is recorded as
an observed WebKitGTK renderer memory characteristic/limitation rather than
claimed as zero leak. A full 60-minute soak was not run; a longer session would
be needed to distinguish renderer caching/allocator behavior from a slow leak.

### Active-work shutdown probe

`test-artifacts/v1.1.0/scripts/shutdown_probe.py` (packaged AppImage, isolated
profile/display :142) launched a custom-CLI `hold-open` agent (30 s sleep),
confirmed the assistant message was `running` and the python child was active
under the app, then closed the main window with `wmctrl -ic`.

Result (`agents/shutdown-probe-report.json`): **PASS** — window/process closed
in **0.57 s** with exit status 0; after close the app PID, all tracked app/PTY
children and any `hold-open` python process were gone (`[]`).

---

## 3. Final Automated Test Gate (v1.1.0)

- Frontend (`pnpm test` + `pnpm build`, re-run after the final `clean.mjs`
  change): **9 test files, 17 passed**; `tsc --noEmit` 0 errors; Vite production
  build passed. Log: `test-artifacts/v1.1.0/logs/frontend-final.log`.
- Rust (`cargo test --locked --all-targets`): **36 passed, 0 failed, 1 ignored**
  (28 library unit tests, 1 CLI `--version`/`--help` test, 5 E2E acceptance
  tests, 1 media transport, 1 real 1 MiB PTY stream; the ignored test is the
  opt-in live account-consuming agent generation test). Log:
  `test-artifacts/v1.1.0/logs/cargo-test-final.log`.
- Release verifier (`scripts/verify-release.sh`): **PASS** before and after
  cleanup — metadata/identity 1.1.0, `SHA256SUMS` 3/3 OK, DEB and AppImage
  executables report `framebridge-rust-studio 1.1.0`, RPM archive contains the
  1.1.0 payload. Log: `packages/verify-release-post-cleanup.log`.
- Detailed UI, upgrade, package, agent, video E2E and security results are in
  [RELEASE_VERIFICATION.md](RELEASE_VERIFICATION.md) with raw evidence under
  `test-artifacts/v1.1.0/`.

---

## 4. Disk Audit, Safe Cleanup & Post-Cleanup Smoke

Before cleanup the workspace was **6,395,585,800 B (~5.96 GiB)**. The dry run
(`pnpm clean:cache --dry-run` → `packages/cleanup-dry-run.log`) targeted only
reproducible debug/release intermediates:

- `src-tauri/target/debug` 3,426,799,443 B (3.19 GiB)
- `src-tauri/target/release/build` 1,453,505,693 B (1.35 GiB)
- `src-tauri/target/release/bundle` 723,699,142 B (690.17 MiB)
- `src-tauri/target/release/libframebridge_rust_studio_lib.rlib` 50,807,086 B
- empty `incremental`/`examples`/`tmp` dirs and `node_modules/.vite`

`pnpm clean:cache --yes` (`packages/cleanup-executed.log`) removed these and
reported **5,764,760,191 B (5.37 GiB) of logical file paths freed**. The
workspace apparent size after cleanup was **806,369,972 B (769.0 MiB)**; the
`du -sb` before/after reduction was **5,589,215,828 B (5.21 GiB)** (the
difference from the tool total reflects hard-linked Cargo build artifacts that
`du` counts once; both figures are recorded in `cleanup-before.json` and
`cleanup-after.json`).

| Path | Before cleanup (B) | After cleanup (B) |
| --- | ---: | ---: |
| Workspace total | 6,395,585,800 | 806,369,972 |
| `src-tauri/target` | 5,598,643,074 | 9,426,580 (release binary 9,413,336 only) |
| `dist-packages` (1.1.0 + preserved 1.0.0) | 536,806,973 | 536,806,973 |
| `dist-packages/stabilization` (preserved old build) | 178,552,986 | 178,552,986 |
| `test-artifacts` (all v1.1.0 evidence) | 102,980,537 | 102,982,060 |
| `node_modules` | 136,662,901 | 136,662,044 |
| `.sysroot` | 13,171,489 | 13,171,489 |
| `dist` | 754,796 | 754,796 |
| `docs`, `src`, `src-tauri/src`, `scripts` | unchanged | unchanged |

Also removed temporary test-only files under `/tmp` (`/tmp/fb110*`,
`/tmp/fb-lime-*`, `/tmp/fb-nx-*`, `/tmp/probe_*`, `/tmp/gdk_test.py`). The
pre-release source backup in `/home/tho/VIDEO-EDITOR/.framebridge-backups/`
was preserved.

Post-cleanup checks:

- `(cd dist-packages && sha256sum -c SHA256SUMS)` → 3/3 OK
  (`packages/sha256-post-cleanup.log`); final hashes unchanged:
  - AppImage `9c26fac5eb26e2df968533c4d719450172e5ef559ffe1e4aac54355f83ed549c`
  - DEB `c9a5863777e738e804d213014b0424afea12ac102b87a42733ceb0af7ff09e3a`
  - RPM `c8c43bc3701a85c319094daec2cc8e9cd532ec53c1256bd9d63a98337a4335c1`
- Lightweight packaged-AppImage smoke under a fresh XDG profile
  (`packages/post-cleanup-smoke.json`, display :143): window mapped in 425 ms,
  exit status 0 after graceful close, app and all children gone, no orphans.
  A screenshot is saved at `packages/post-cleanup-smoke.png`.

### Old v1.0.0 packages kept for rollback (not deleted; awaiting approval)

These historical artifacts remain in place; delete only on explicit approval:

| Path | Bytes | SHA-256 |
| --- | ---: | --- |
| `dist-packages/framebridge-rust-studio_1.0.0_amd64.AppImage` | 170,117,624 | `90987edbb233cd11062d076fac8e76b36a7884510ca28f6c324ebd9d8afeb603` |
| `dist-packages/framebridge-rust-studio_1.0.0_amd64.deb` | 4,493,208 | `b839c8de7dfee99c9f276e95b96090f2579b20cfa4eff79cbb4434a1d86901ea` |
| `dist-packages/framebridge-rust-studio-1.0.0-1.x86_64.rpm` | 4,501,205 | `534f0f6cfe5496b92834c277a07be50fb814dce87e0a5d3a4f4715ed449635ba` |
| `dist-packages/stabilization/framebridge-rust-studio_1.0.0_amd64.AppImage` | 169,941,496 | `e4ef05d081e0f979a97a8ce76c92a3c531eefd73e11775908e8c319388465766` |
| `dist-packages/stabilization/framebridge-rust-studio_1.0.0_amd64.deb` | 4,301,918 | `cd2a59d6d40f1f2ecbc21c273540f443902a715323cf8e1f97929255285fabbf` |
| `dist-packages/stabilization/framebridge-rust-studio-1.0.0-1.x86_64.rpm` | 4,309,246 | `82aa6cfb36f8bdddf01d3be2d24c60139e40d29964aa6c743e416a599efc072f` |

Historical checksum manifests `dist-packages/SHA256SUMS.1.0.0` and
`dist-packages/stabilization/SHA256SUMS` are preserved. Root
`dist-packages/SHA256SUMS` lists the three 1.1.0 packages only.

---

## Historical v1.0.0 Performance & Refinement Record

> The section below is retained as the historical v1.0.0 engineering record.
> Its package sizes/checksums and test counts describe v1.0.0 and are not
> v1.1.0 verification evidence. For 1.1.0 see the sections above and
> [RELEASE_VERIFICATION.md](RELEASE_VERIFICATION.md).

---

### Historical v1.0.0 measurements (Linux Mint 22.3, 2026-12-19)

All measurements and test results below were directly observed on **Linux Mint 22.3 (Zena / Ubuntu 24.04 Noble base, x86_64, Kernel 6.14.0-37-generic)** with `rustc 1.100.1`, `libwebkit2gtk-4.1-0 2.52.6`, and `ffmpeg/ffprobe 6.1.1`.

---

## 1. Final UI/UX Refinement Benchmark (`DISPLAY=:0`, Isolated XDG Dirs)

Measured identically BEFORE and AFTER the final refinement pass using `/proc/<pid>/smaps_rollup` across the entire process tree (`framebridge-rust-studio`, `WebKitNetworkProcess`, `WebKitWebProcess`, with the interactive PTY `bash` shell reported separately). Active scenarios include a real `1280×720` H.264+AAC `out/draft.mp4`, extracted poster thumbnail, `assets/voiceover_narration.wav`, `assets/storyboard_keyframe.png`, `index.html` with 2 scenes + 2 typography tracks, HiDPI peak-normalized waveform, multi-turn chat conversation, discovered 580+ model OpenCode profile, and an **expanded interactive PTY terminal**.

### Process-Tree Memory, Startup & Real `rAF` Frame-Timing Table

| Scenario | Backend Init | Core PSS (`Main + WebKit`) | Shell Subprocess PSS | Total Tree PSS | Total Tree RSS | Real `rAF` Frame Timing (90 samples) |
|---|---:|---:|---:|---:|---:|---|
| **BEFORE** — Active Dark EN + Expanded Terminal | 133 ms | **243.70 MiB** | 6.46 MiB | 250.15 MiB | 519.77 MiB | *(hook added in refinement)* |
| **AFTER** — Active Dark EN + Expanded Terminal | **147 ms** | **248.76 MiB** (+5.06 MiB) | 6.48 MiB | 255.24 MiB | 525.18 MiB | `16.11 ms` avg · `17.0 ms` p95 · `18.0 ms` max · **62.1 FPS** · `0` dropped |
| **AFTER** — Active Light VI + Expanded Terminal | **129 ms** | **245.57 MiB** (+1.87 MiB) | 6.46 MiB | 252.03 MiB | 522.29 MiB | `16.01 ms` avg · `17.0 ms` p95 · `17.0 ms` max · **62.5 FPS** · `0` dropped |
| **AFTER** — Empty Studio Dark EN (terminal closed) | **142 ms** | **225.83 MiB** | 0.00 MiB | 225.83 MiB | 491.70 MiB | `16.22 ms` avg · `17.0 ms` p95 · `17.0 ms` max · **61.6 FPS** · `0` dropped |
| **AFTER** — Empty Studio Light VI (terminal closed) | **148 ms** | **229.79 MiB** | 0.00 MiB | 229.79 MiB | 495.49 MiB | — |

### Honest Engineering Assessment

1. **Startup (<1s target)**: **129–148 ms** backend initialization (`FrameBridge Studio initialized in ... ms`) with deferred CLI/skill discovery after first paint.
2. **Active Studio PSS (<300 MiB target)**: **245.57–248.76 MiB Core PSS** (**252.03–255.24 MiB** including the interactive `bash` PTY child) — only **+1.87 to +5.06 MiB** vs the pre-refinement baseline while adding the chat-first composer dock, upward virtualized dropdowns, HiDPI waveform canvas, and full ANSI light/dark terminal palettes.
3. **Idle Empty PSS (<200 MiB target — Honest Reporting)**: **225.83–229.79 MiB Core PSS**, of which `WebKitWebProcess` (`~143.5–147.8 MiB`) and `WebKitNetworkProcess` (`~14.9 MiB`) represent the majority of total process-tree PSS under `libwebkit2gtk-4.1-0 2.52.6` on Linux.
4. **UI Frame Timing (60 FPS target)**: Measured directly inside the live WebKitGTK window via the optional zero-overhead `FRAMEBRIDGE_BENCH_RAF=1` hook (`report_frame_metrics`): **61.6–62.5 FPS** (`16.01–16.22 ms` avg, `17.0 ms` p95, `0` dropped frames > 20 ms across 90 consecutive samples in settled active & empty views). Interactive drag-resizing updates CSS custom properties via `requestAnimationFrame` with zero React tree re-renders during drag. Note that continuous manual mouse-drag profiling via an external GPU frame profiler was not performed in this headless capture run.

### Production Bundle & Artifact Sizes

| Artifact | Size | Notes |
|---|---|---|
| `src-tauri/target/release/framebridge-rust-studio` | 14,240,088 B (~13.58 MiB) | `ldd` clean: zero `.sysroot` or missing `.so` paths |
| `dist/assets/index-*.js` (main bundle) | 345.58 kB (103.59 kB gzip) | Vite 6 + React 19 + EN/VI i18n + chat-first composer + upward virtualized comboboxes |
| `dist/assets/index-*.css` | 15.04 kB (3.67 kB gzip) | 3-layer Light Washi & Dark Sumi tokens + Fuji Wisteria semantic accents, zero blur/gradients |
| `dist/assets/StudioDashboard-*.js` (lazy) | 6.13 kB (1.66 kB gzip) | Loaded only on Dashboard tab |
| `dist/assets/ScriptStudio-*.js` (lazy) | 6.52 kB (2.22 kB gzip) | Loaded only on Script Studio tab |
| `dist/assets/TerminalDrawer-*.js` + `css` (lazy) | 6.02 kB + 4.11 kB (+ `xterm` 293.54 kB) | Loaded only when PTY terminal is opened |
| `dist-packages/framebridge-rust-studio_1.0.0_amd64.deb` | 6,267,554 B (~5.98 MiB) | Verified with `dpkg-deb --info` & `dpkg-deb -c`; zero `.db`/secrets |
| `dist-packages/framebridge-rust-studio-1.0.0-1.x86_64.rpm` | 6,273,528 B (~5.98 MiB) | Verified `RPM v3.0 bin` |
| `dist-packages/framebridge-rust-studio_1.0.0_amd64.AppImage` | 87,222,776 B (~83.18 MiB) | Exact binary SHA256 match verified via `--appimage-extract`; zero `.db`/secrets |

---

## 2. Final Visual Refinement Verification (`DISPLAY=:0`)

Verified native Tauri WebKitGTK screenshots (1440×900):
- **Active Studio Dark EN + Expanded Terminal**: [final_dark_en_active.png](screenshots/final_dark_en_active.png)
- **Active Studio Light VI + Expanded Terminal**: [final_light_vi_active.png](screenshots/final_light_vi_active.png)
- **Empty States Dark EN**: [final_dark_empty_states.png](screenshots/final_dark_empty_states.png)
- **Empty States Light VI**: [final_light_empty_states.png](screenshots/final_light_empty_states.png)
- **Earlier Historical Baseline**: [before_dark.png](screenshots/before_dark.png), [after_compact_1024.png](screenshots/after_compact_1024.png)

Key UI/UX improvements confirmed visually:
1. **Chat-First Agent Panel**: Conversation feed sits directly beneath the header; **Engine**, **Agent** (`+ Add`, `Edit`), **Model** (virtualized 580+ search + Refresh + manual ID), and **Skills** (searchable upward popover + token estimate) are grouped cleanly inside the unified bottom `.composer-card` with upward-opening menus (`open-up`).
2. **Simplified Top Toolbar (`42px`)**: Removed the redundant topbar `RUST EDITION` pill; clean underline active workspace tab indicator and borderless `.ghost-btn` theme, `EN/VI`, `Terminal`, and `Settings` actions.
3. **Japanese Editorial / Anime Flat-Vector Identity**: Refined static `<1.8 KB` theme-aware SVG illustrations (`CUT 01` clapperboard, cel pegbar viewfinder, storyboard panel + G-pen nib, film + audio reel) using semantic `--ink-stroke`, `--cel-paper`, `--cel-fill`, `--cel-accent`, `--cel-stamp`, and `--wisteria` tokens.
4. **Timeline & Waveform Polish**: HiDPI (`devicePixelRatio`) peak-normalized symmetric waveform bars (clearly visible even for quiet audio/sine sources), subtle vertical ruler guide lines, `3px` left accent bars on every clip, synced left track-label vertical scroll, and zero-re-render `rAF` playhead/timecode/auto-follow sync.
5. **Actionable Empty States & Clear Visual Hierarchy**: Single primary `New Project` CTA in the center preview stage (secondary in sidebar & agent panel), clickable starter prompt chips when a project is open, `Render Draft` + `Open Terminal` inside empty preview, and `Import Assets` inside empty media.
6. **Integrated PTY Terminal**: Refined full 16-color ANSI Light Washi (`#FAF8F3`) and Dark Sumi (`#101216`) palettes with clean ghost tab/launcher controls.
7. **Vietnamese-Compatible Fonts**: Uses installed Linux fonts verified via `fc-list :lang=vi` (`Noto Sans Display`, `Noto Sans`, `Noto Sans Mono`, `DejaVu Sans`).

---

## 3. Automated Test Suites Executed (Fresh Verification Gate)

### Frontend Typecheck & Unit Tests (`pnpm typecheck && pnpm test`)

```text
tsc --noEmit: 0 errors
vitest run: 3 test files, 7/7 tests passed in 394ms
  ✓ src/components/ui/selectHelpers.test.ts (2 tests)
  ✓ src/lib/format.test.ts (4 tests)
  ✓ src/i18n/translations.test.ts (1 test) — 100% EN/VI key parity
```

### Rust Backend Unit & E2E Acceptance Tests (`cargo test --all-targets`)

**13/13 library unit/integration tests passed (0.36s)** + **2/2 E2E acceptance tests passed (1.69s)**:

- `paths::tests::rejects_path_traversal` — ok
- `paths::tests::enforces_root_containment` — ok
- `paths::tests::secret_store_permissions_are_0600` — ok
- `db::tests::migrations_project_crud_and_crash_recovery` — ok
- `commands::system::tests::reads_self_pss_and_rss_cleanly` — ok
- `agents::models::tests::parses_opencode_models_without_noise` — ok
- `agents::models::tests::unsupported_discovery_returns_honest_status_and_manual_models` — ok
- `agents::runner::tests::permission_and_unchanged_source_detection` — ok
- `skills::tests::parses_skill_frontmatter_and_limits_prompt_context` — ok
- `terminal::tests::real_pty_echo_resize_and_shutdown` — ok
- `watcher::tests::watcher_detects_new_media_file_with_debounce` — ok
- `media_protocol::tests::serves_206_range_and_blocks_outside_files` — ok
- `engines::media_probe::tests::probes_real_ffmpeg_generated_video_and_waveform` — ok
- `e2e_acceptance::e2e_project_persistence_engines_timeline_media_and_cancel` — ok
- `e2e_acceptance::e2e_host_agents_models_skills_and_raea_probe` — ok

---

## 4. Packaging, Integrity & Host Independence

- **Host Independence**: `/usr/share/applications/dev.hyperframes.desktop.desktop`, `/usr/bin/hyperframes`, and `/home/tho/.local/bin/raea` remain intact and unmodified.
- **Release Binary Linking**: `ldd src-tauri/target/release/framebridge-rust-studio` reports zero `.sysroot` or missing shared libraries.
- **Staged Release Checksums (`dist-packages/SHA256SUMS` — 3/3 OK via `sha256sum -c`)**:
  - `framebridge-rust-studio_1.0.0_amd64.AppImage`: `bf423e07e1778a2418b814074f52cc47ebd0db2ef7719c7db24e7d8e4435d5cd`
  - `framebridge-rust-studio_1.0.0_amd64.deb`: `74031aa0a7d0ed09a00c73edb09ac89eb7427190ed22c19262bb43783d0bfe9f`
  - `framebridge-rust-studio-1.0.0-1.x86_64.rpm`: `329c014eb6074fce0135ae69a211a82967b7a735ee1373c99d2b4312298fd972`
- **AppImage Binary Match**: Extracted `squashfs-root/usr/bin/framebridge-rust-studio` SHA256 matches compiled release binary (`4afbe35ec8768c9d1157aa9572797e94daa1f80563412a9a41651b64b628d5ea`); zero `.db` or `secrets.json` files inside DEB or AppImage.

---

## 5. Disk Usage, Binary Size & Build Hygiene Audit (Separated Metrics)

To avoid conflating unrelated footprints, **development disk usage**, **installed/distribution package size**, and **runtime RAM/performance** are tracked separately below.

### A. Development Workspace Disk Usage (`du -sb`)

| Path | BEFORE Optimization | AFTER Build (Debug + Release) | AFTER `pnpm clean:build` |
|---|---:|---:|---:|
| **Total Project Directory** | **7,081,744,183 B** (`7.08 GB` / `6.60 GiB`) | ~4.25 GB | **246,205,438 B** (`246.2 MB` / `234.8 MiB`, **-96.5%**) |
| `src-tauri/target/` | 6,826,738,279 B (`6.83 GB`) | 3,999,497,748 B (`4.00 GB`, **-41.4%**) | **0 B** (removed safely) |
| `src-tauri/target/debug/` | 4,807,625,759 B (`4.81 GB`) | 2,325,706,199 B (`2.33 GB`, **-51.6%**) | **0 B** |
| `src-tauri/target/release/` | 2,019,111,076 B (`2.02 GB`) | 1,673,790,105 B (`1.67 GB`, **-17.1%**) | **0 B** |
| `node_modules/` | 136,708,191 B (`136.7 MB`) | 136,708,191 B | 136,707,912 B (`136.7 MB`, preserved) |
| `dist-packages/` (authoritative) | 99,764,184 B (`99.8 MB`) | 93,809,648 B | 93,809,648 B (`93.8 MB`, preserved & verified) |
| `.sysroot/` | 15,304,261 B (`15.3 MB`) | 15,304,261 B | 13,171,489 B (`13.2 MB`, `debs/` cleaned) |
| `dist/` | 718,787 B | 718,787 B | **0 B** (reproducible) |
| Source, docs, scripts, design | ~1.6 MB | ~1.6 MB | ~2.4 MB (`docs/` 1.26 MB, `src-tauri/` 0.83 MB, `src/` 0.33 MB) |

### B. Installed Binary & Distribution Package Sizes

Optimizations applied in `src-tauri/Cargo.toml`: `crate-type = ["rlib"]` (dropped unused `staticlib` `.a` and `cdylib` `.so`), trimmed `tokio`/`reqwest`/`chrono`/`regex` features, `debug = "line-tables-only"` for dev, and `opt-level = "s"`, `lto = true`, `codegen-units = 1`, `strip = "symbols"`, `panic = "abort"`, `debug = false` for release.

| Artifact | BEFORE | AFTER | Delta |
|---|---:|---:|---:|
| Release binary (`framebridge-rust-studio`) | 14,240,088 B (`13.58 MiB`) | **8,758,392 B (`8.35 MiB`)** | **-38.5%** |
| DEB `Installed-Size` (control metadata) | 14,221 KB | **8,868 KB** | **-37.6%** |
| `framebridge-rust-studio_1.0.0_amd64.deb` | 6,267,554 B (`5.98 MiB`) | **4,203,782 B (`4.01 MiB`)** | **-32.9%** |
| `framebridge-rust-studio-1.0.0-1.x86_64.rpm` | 6,273,528 B (`5.98 MiB`) | **4,205,484 B (`4.01 MiB`)** | **-33.0%** |
| `framebridge-rust-studio_1.0.0_amd64.AppImage` | 87,222,776 B (`83.18 MiB`) | **85,400,056 B (`81.44 MiB`)** | **-2.1%** *(includes required WebKitGTK/ICU/GTK3 libs)* |

### C. Runtime RAM, Startup & FPS (`opt-level = "s" + lto = true` Verification, `DISPLAY=:0`)

| Active Scenario (+ Expanded PTY Terminal) | Backend Init | Main Rust PSS (RSS) | Core PSS (`Main + WebKit`) | Total Tree PSS | Real `rAF` Frame Timing (90 samples) |
|---|---:|---:|---:|---:|---|
| Dark EN (`opt-level = 3`, thin LTO) | 147 ms | 69.13 MiB (189.00 MiB) | 248.76 MiB | 255.24 MiB | `16.11 ms` avg · `17.0 ms` p95 · **62.1 FPS** · `0` dropped |
| **Dark EN (`opt-level = "s"`, fat LTO)** | **141 ms** | **65.57 MiB (185.54 MiB)** | **243.87 MiB** | **250.47 MiB** | `16.10 ms` avg · `17.0 ms` p95 · **62.1 FPS** · `1` dropped |
| Light VI (`opt-level = 3`, thin LTO) | 129 ms | 68.72 MiB (188.67 MiB) | 245.57 MiB | 252.03 MiB | `16.01 ms` avg · `17.0 ms` p95 · **62.5 FPS** · `0` dropped |
| **Light VI (`opt-level = "s"`, fat LTO)** | **136 ms** | **65.68 MiB (185.63 MiB)** | **245.31 MiB** | **251.90 MiB** | `16.04 ms` avg · `17.0 ms` p95 · **62.3 FPS** · `0` dropped |

*Zero runtime regressions — main Rust process PSS dropped by ~3.0–3.6 MiB!*

### D. Automated Safe Cleanup Commands (`scripts/clean.mjs`)

- `pnpm clean:cache [--dry-run]`: removes `target/debug/`, `target/release/incremental/`, `target/release/bundle/`, `target/tmp/`, `.sysroot/debs/`, `node_modules/.vite/`, `node_modules/.cache/`. Keeps release binary, `dist/`, `dist-packages/`, `node_modules/`, `.sysroot/usr/`.
- `pnpm clean:build [--dry-run]`: removes `src-tauri/target/`, `dist/`, `.sysroot/debs/`, and Vite caches. Keeps source, lockfiles, `node_modules/`, `.sysroot/usr/`, `docs/`, and `dist-packages/`.
- `pnpm clean:all [--dry-run] [--yes]`: also removes `node_modules/` and `.sysroot/` (requires interactive confirmation or `--yes`). Never deletes source, lockfiles, `docs/`, or `dist-packages/`.

### Honest Scope Limitations

1. **HyperFrames CLI rendering**: `/usr/bin/hyperframes` on this machine is the Studio desktop symlink to `/opt/hyperframes/HyperFrames` (no separate headless CLI in `PATH`), so `HyperFramesAdapter` reports `installed=false` without launching the Studio GUI unexpectedly.
2. **System-wide DEB/RPM installation**: Because `sudo` required an interactive password in this environment, `.deb` and `.rpm` artifacts were verified via `dpkg-deb --info`, `dpkg-deb -c`, `file`, and `sha256sum`.
3. **AppImage FUSE execution**: Verified payload via `--appimage-extract`; running the AppImage directly requires `libfuse2` on the target desktop.
4. **Idle PSS under WebKitGTK**: Total idle PSS (`225.83 MiB`) sits slightly above the aspirational `200 MiB` mark because of WebKitGTK's ~158 MiB baseline renderer footprint on Linux.
