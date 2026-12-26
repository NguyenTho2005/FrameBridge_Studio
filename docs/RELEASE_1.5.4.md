# FrameBridge Studio 1.5.4 — Release Notes (Release Candidate)

> **Release Candidate.** See the [current 47-item audit](verification/v1.5.4/master/README.md) for live provider results, package hashes and open gates. The earlier soak showed WebKit PSS growth. Claude and xKiro are outside this acceptance run.

- **Version**: `1.5.4`
- **App ID**: `io.framebridge.ruststudio` · **Binary**: `framebridge-rust-studio`
- **SQLite schema**: `v7` (migrates cleanly from `v6` with WAL-consistent `backups/pre_v7_*.db` snapshot)
- **Classification**: **Release Candidate**

## A. Key Changes in 1.5.4

1. **Project & Media Deletion Ownership Fix** (`src-tauri/src/commands/projects.rs`, `media.rs`, `db/production.rs`, `video_editor/commands/mod.rs`, `ProjectSidebar.tsx`, `MediaPanel.tsx`, `LeftResourceRail.tsx`):
   - Fixed root cause where missing managed directories (e.g. `.../projects/test`) were misclassified as `External`: separated `ownership` (`managed`/`external` via longest-existing-ancestor canonicalization) from `directory_status` (`present`/`missing`/`symlink`/`not_directory`/`inaccessible`).
   - Enabled all 3 modes (**Remove from Library**, **Move to Trash**, **Permanently Delete**) for valid managed projects, plus opt-in physical deletion for safe external projects (defaulting to `Remove from Library`, explicit warning + opt-in checkbox + exact project name confirmation for permanent delete).
   - Blocked protected OS/home/XDG/app dirs, symlinks, unwritable parents, shared references, and active Agent/Render/TTS jobs (`Database::has_active_production`). No silent Trash → Permanent fallback.
   - Reported accurate file count, allocated disk bytes (`blocks() * 512`), reclaimable storage, snapshots, active jobs, dependencies, and offered `cleanup_missing` for stale metadata.
   - Applied parity to Media Library and NLE `LeftResourceRail`, plus custom Neo-Brutalist radio CSS fixing the WebKitGTK dark-theme white dot.
2. **Multi-Project Production, Circular Export Progress & SQLite Lock Fix**:
   - Independent per-project sessions, task queues, cancellation, resource-aware scheduler, background job manager, circular SVG progress rings (real renderer events; indeterminate when unknown; `100%` only after completion & verification).
   - Decoupled `last_opened_at` write from `openProject` so switching projects never fails with `"Không thể tải dự án"` during SQLite write locks.
   - Optional Remotion `4.0.551` runtime adapter verified in isolated profile (`257 MiB` Webpack cache eliminated via disabled bundle cache; [report](verification/v1.5.4/remotion/README.md)).
3. **Adaptive Agent Runtime, Tool Broker & Storage/Memory Hardening**:
   - Progress-aware adaptive deadlines across ACP/CLI/RPC/HTTP, SQLite `v7` (`deadline_policy_json`, `removed_library_projects`).
   - Bounded caches & memory hardening: `StudioStage` and `<video>` element reuse across project switches (removed `key`), cache-bust only on same-path force refresh, SQLite cursor paging (80 messages per page plus a lookahead row), mount-only TTS provider discovery in `CompactVoiceBar`, `TimelinePanel` selection reset, bounded thumbnail (`160`/`48 MiB`), TTS preview (`24`/`64 MiB`), stale `.render-*` staging cleanup, DB message log caps (`120` lines / `32 KiB`), and `dirs = "7"` deduplicating `dirs v6.0.0`.
   - Cut Rust backend PSS growth ~70% (`+12.02 MiB` over 32.4 min soak) and `WebKitWebProcess` early slope ~42% (`+4.16 → +2.41 MiB/min` at cycle 21).

## B. Linux packages

[Checksums](../dist-packages/SHA256SUMS) · [Executable section parity](verification/v1.5.4/master/text-hashes.txt) · [Package audit](verification/v1.5.4/master/audit.json) · [Native startup and WAL upgrade](verification/v1.5.4/packages-ui/packages-ui.json)

| File | Bytes | SHA-256 |
| --- | ---: | --- |
| framebridge-rust-studio_1.5.4_amd64.AppImage | 151910904 | `59763b26bc9e5f8134e0c548f37c85812087f6dd43b42a31e98e086c0adc1a3d` |
| framebridge-rust-studio_1.5.4_amd64.deb | 6515418 | `0c94765327524223e8845c396649bcce3cad1835d8b7f14dff5c49389f4212ba` |
| framebridge-rust-studio-1.5.4-1.x86_64.rpm | 6553834 | `3ea6eed186635a46b9eb24987c86bd91ffc876ca461ab3763dfebdb695e4a922` |

The previous RC is retained under `dist-packages/rollback-0ea453f0/`. The AppImage reuses its verified runtime and media libraries. Only the application binary changed in the payload. No system packages were installed.

## C. Historical verification of the previous RC (`final-gate/`)

| Gate | Status | Evidence / Detail |
| --- | --- | --- |
| `pnpm typecheck` & `pnpm build` | **PASS** | `tsc --noEmit` + Vite `1.66 s` (`index-CWmqCTQt.js` `459.00 kB` / `138.34 kB` gzip; heavy workspaces lazy-loaded) |
| `pnpm test` (Vitest) | **PASS** | `18/18` files, `59/59` tests |
| `cargo test --locked` (isolated XDG) | **PASS** | `14` suites, `170` passed, `0` failed, `7` ignored |
| Native project/media deletion E2E | **PASS** | `17/17`, `sqliteIntegrity: "ok"` ([report.json](verification/v1.5.4/final-gate/deletion/report.json)) |
| Native GUI & motion suite | **PASS** | `14/14` dark/light/motion/script/NLE/live ZeroTTS/playback, `0` failures ([ui-e2e.json](verification/v1.5.4/final-gate/ui-e2e.json)) |
| Paired idle benchmark (rollback vs final) | **PASS** | `274.72` → `276.57 MiB` PSS (`+1.85 MiB`), `114` FDs, `3` procs, `61.6 fps` (`avg 16.24 ms`, `p95 17.00 ms`, `dropped=0`) ([idle-benchmark.json](verification/v1.5.4/final-gate/idle-benchmark/idle-benchmark.json)) |
| Concurrent 3-agent CLI fixture | **PASS** | 3 overlapping processes, isolated dirs, `integrity_check: ok` |
| Parallel ZeroTTS + image + 2× MP4 (RPC) | **PASS** | Distinct SHA-256 outputs ([broker-verified.json](verification/v1.5.4/final-gate/broker-verified.json)) |
| Mixed-engine HyperFrames + RAEA | **PASS** | Overlapped `1.13 s`, both decoded, `sqliteIntegrity: "ok"` ([mixed-engines.json](verification/v1.5.4/final-gate/mixed-engines.json), [screenshot](verification/v1.5.4/final-gate/mixed-engines-running.png)) |
| Live 2-provider concurrent (`agy` + `gemini`) | **PASS** | `overlapObserved: true`, isolated `AERI_OK`/`CAPCRAFT_OK`, `sqliteIntegrity: "ok"` ([live-concurrent.json](verification/v1.5.4/final-gate/live-concurrent.json)) |
| Live adapter smoke matrix | **MIXED** | `PASS`: `agy`, `gemini`, `codex`, `custom_cli`, `custom_rpc`, `custom_http` · `BLOCKED`: `claude` (not logged in), `xkiro` (paid plan required) ([agents.json](verification/v1.5.4/final-gate/agents.json)) |
| Multimedia playback & seek (final AppImage) | **PASS** | `13/13` video codecs/containers, `5/5` audio formats, seek `diff=18.337`, `err=False`, `exit=0` ([multimedia-native-report.json](verification/v1.5.4/final-gate/multimedia-native-report.json)) |
| Isolated `v6 → v7` upgrades (DEB/RPM/AppImage) | **PASS** | `3/3` schema `6→7`, WAL-consistent `backups/pre_v7_*.db`, `integrity: ok`, prefs/profiles/projects preserved, `exitCode: 0` ([upgrade-checks.json](verification/v1.5.4/final-gate/upgrade-checks.json)) |
| 30-min active soak + 120 s idle recovery | **PARTIAL** | `64` cycles, `44` exports, `22` cancels, `1946.54 s`, `0` orphans, `FDs 115→118`, `exitCode: 0`; `FB_PSS +12.02 MiB`, `NET +0.32 MiB`, `WebKitWebProcess +94.75 MiB` post-warmup (`-8.01 MiB` reclaimed idle) ([soak-30m-summary.json](verification/v1.5.4/final-gate/soak-30m-summary.json)) |

## D. Remaining Items Before `Stable`

- Investigate/contain residual `WebKitWebProcess` bmalloc/JSC monotonic retention (`+94.75 MiB` / 30 min under continuous export/message churn).
- Run 120-minute extended soak test (`UNVERIFIED`).
- Complete full parallel live `agy` + `opencode` 30 s video production.
- System-wide `sudo` DEB/RPM install check and GPU VRAM profiling (`UNVERIFIED` on host without active NVIDIA driver).
