# Changelog

All notable changes to FrameBridge Studio Rust Edition are documented here.
Application ID, executable name, custom adapter
manifest version 1, and the `framebridge-rust-studio` XDG data/config
directories remain unchanged.


## 1.9.0 — 2027-01-02 (Release Candidate — Linux x86_64)

- **Script Studio pre-production**: Script Studio stores production briefs, sources and plans for individual scenes.
- **Review before apply**: AI results can be reviewed in Script Studio before applying changes. The selected FrameBridge agent handles these requests.
- **Autosave, recovery & snapshots**: Script revisions support autosave, recovery and snapshots. Video Studio handoff references a versioned production manifest.
- **Shared media & voice controls**: Script Studio uses the shared project media and voice controls.
- Verified with `82` Vitest tests, `216` Rust tests (`7` ignored), TypeScript/Vite build, SQLite v7 → v8 upgrades on AppImage/DEB/RPM, and native Script Studio pre-production E2E. See [v1.9.0 verification](docs/verification/v1.9.0/README.md).

## 1.8.0 — 2026-12-30

- **Informational Question Intent Fix**: Detects Vietnamese/English informational queries without `?` (e.g. `"có bao nhiêu"`, `"liệt kê"`, `"how many"`) as `Chat` so answers never trigger false `source_unchanged` warnings. Also skips `source_unchanged` in Full Access when an informational question produces a reply.
- **Auto-Synced Built-in ZeroTTS Voices in Audio Studio**: `audio_list_voices` and `audio.list_voices` now merge built-in ZeroTTS voices (`maichi`, `baotrang`, `kimoanh`, `giahuy`, `huuduc`, `quangminh`, `tiendat`, `hamy`) with saved Voice Library profiles, show descriptions and `built-in` badges, prevent accidental deletion of built-ins, and add 1-click **Set Default / ★ Default** persistence. Shared `discover_zerotts_builtin_voices` with ToolBroker.
- **Live Render Progress & Automatic RAEA x264 CRF 8 Fallback**: Parses live frame/chunk/percentage progress and ETA into the Preview render badge, and automatically retries RAEA Final exports via chunked PNG (250 frames/chunk) + FFmpeg `libx264 -crf 8` when Master fails solely on dark-region compression `blocks` errors.
- **Context Window Indicator, `H:MM:SS` Timer & Desktop Notifications**: Displays live `% ctx` token usage badges on assistant messages, formats multi-hour run timers cleanly as `H:MM:SS`, and fires native desktop notifications (`notify-send` / `osascript`) when long (`>= 60s` or background) agent/render jobs complete or fail.
- **RAEA Quick Single-Frame Still Preview**: Added `render_preview_frame` (`raea render --frame N`) with a compact Camera button in the bottom transport bar and empty-preview card so frames can be inspected in seconds without exporting a full MP4.
- **Long-Session Memory Hygiene**: Memoized `AgentMarkdown` to avoid re-parsing completed chat turns during streaming, kept rendered chat slices bounded to 40 messages, and reclaimed idle memory after failed/long renders.

## 1.7.1 — 2026-12-30

- **Unlimited Multi-Hour Runs in Full Access Mode**: Full Access removes total task deadline, idle timeout, and `framebridge_render_video` duration ceilings (unless an explicit policy cap like `Standard`, `Extended`, or `Custom` is set on the agent profile), enabling uninterrupted 5-hour+ / overnight autonomous runs while keeping startup handshake timeouts, process crash/EOF detection, and Stop cancellation active. Also treats `ParsedAgentLine::Usage` as progress.
- **Heavier RAEA Validation Budgets**: Raised `framebridge_validate_composition` timeout from `30s` to `180s` and `RaeaAdapter::validate_project` from `30s` to `150s`.
- **Settings UI Polish**: Fixed horizontal row alignment (`flexDirection: "row"`) for the Full Access toggle button inside **Settings → Agents** and updated EN/VI descriptions.

## 1.7.0 — 2026-12-30

- **Full Access Mode (`agent_full_access`, default ON)**: Autonomous zero-prompt execution across ACP (`agy`, `opencode`, `gemini`, `xkiro`, `custom_acp`), Codex RPC/CLI, Claude CLI, Gemini CLI, and ToolBroker. Adds persistent toggle in Settings → Agents and a compact header pill (`Full`/`Safe`) in the Agent panel while preserving explicit `Plan`/`Review`/read-only guards, `custom_cli` Bubblewrap sandbox isolation, and all security unit tests.
- **Full Voice & TTS Broker Access**: `framebridge_audio_models` now discovers and exposes all built-in ZeroTTS voices from `<install_path>/voices/index.json` (plus directory scan fallback) and all Voice Library voices (preset, cloned, designed, imported) with no filesystem paths leaked. `framebridge_generate_speech` adds optional `voice` (built-in name/display name, library preset/cloned voice, or Edge TTS voice) and `speed` (`0.5–2.0`, FFmpeg `atempo` post-processing for ZeroTTS) parameters, plus `clone_synthesize` support for cloned voices and automatic Edge TTS model inference.
- **Agent Intent, ACP & Follow-up Stability**: Strips prompt markdown headers, narrows question-mark read-only guards so multi-line script dialogue stays actionable, supports natural Vietnamese/English follow-up continuations, resets sticky ACP `plan` mode on `session/load`, forwards `thought_level`, supports `agy` `call_mcp_tool` wrappers, resolves parallel queued session approvals atomically, and adds a compact task-mode selector in `.panel-header`.
- **RAEA Review-Copy Preservation**: Preserves playable MP4 review copies and full diagnostics when RAEA fails post-render checks.

## 1.6.2 — 2026-12-27

- RAEA Final uses Master encoding. If RAEA writes a readable MP4 before returning an error, FrameBridge preserves that file and its diagnostics for review while keeping the job failed.

- Linux Custom CLI runs and metadata probes use Bubblewrap. Read-only modes can read the project, and edit modes can write to it. Each run uses a private home and temporary directory.
- Custom CLI processes start with a minimal environment for execution and metadata probes. Profiles can still explicitly map credentials required by their tools.

- Custom HTTP filters the configured credential from provider output, including across SSE text deltas, and from prior text sent back to that provider.
- Preview routes serve recognized media and WebVTT. Content sniffing and script execution from media responses are disabled.
- Project watchers coalesce changes with bounded path retention while preserving media invalidation.
- Linux profiling distinguishes anonymous, file-backed and shared PSS where available. Release evidence is in `docs/verification/v1.6.2/`.

## 1.6.1 — 2026-12-27 (Release Candidate — Linux x86_64; Experimental — Windows/macOS)

- **P0-1 Adaptive Agent Deadlines & Resilience**: Resolved `deadline_policy=None` to `Adaptive` (`>= 7200s` production / `>= 1800s` non-production), added RAII `BrokerToolWait` to pause idle timeouts during bounded broker calls (`STT`, `AUDIO`, `MEDIA_DOWNLOAD`, `VALIDATE_COMP`, `INSPECT_PREVIEW`), added per-profile circuit breaker (3 failures/60s → 30s cooldown), bumped Codex handshake `8s → 15s` with jittered pre-turn retries, and emitted streaming `Progress` deltas.
- **P0-2 HyperFrames Safe Private Browser Cache**: Added `HyperFramesCacheReport`, `resolve_private_cache_dir`, `repair_private_cache_dir` (`0700` only on FrameBridge-owned dirs, never touching `/home`/`$HOME`/`~/.cache` or disabling Chromium sandbox), `HYPERFRAMES_CACHE_DIR` propagation, and `hyperframes_cache_status`/`repair_hyperframes_cache` IPC commands.
- **P0-3 WebKitGTK `MemoryPressureSettings` & Bounded UI Caches**: Moved `MemoryPressureSettings` init before `tauri::Builder::default()` with `set_strict_threshold(0.75)` before `set_conservative_threshold(0.55)` (`0` CRITICAL logs across DEB/RPM/AppImage), bounded chat paging (`40` msgs), added LRU caps with `URL.revokeObjectURL` in `PreviewCompositor`, and released empty/unmounted waveform canvas buffers.
- **Auto-Intent Routing Fix**: Narrowed English negation matching in `src/lib/studioIntent.ts` so tool/style prohibitions (e.g. `"(do NOT run hyperframes CLI via shell)"`) no longer downgrade explicit video-creation prompts to read-only `chat`, and added resolution/FPS/orientation qualifiers (`640x360`, `30fps`, `vertical`, `9:16`, etc.).
- **Packaging & Verification Hardening**: Rebuilt Linux release via `pnpm tauri build --no-bundle -- --locked` (and Windows cross-build with `--features tauri/custom-protocol`, `WIN_ASSETS_COUNT=22`) so embedded `dist/` assets are always bundled, added `uniqueColors >= 1000` / non-white `bgPixel` assertions to `scripts/verify-soft-neo-packages-ui.py`, and widened OCR sidebar bounds in `scripts/verify-concurrent-production.py`.
- **Verified**: `187` Rust tests (`0` failed, `7` ignored), `67/67` Vitest tests, `7/7` `v1.5.5 → v1.6.1` & `7/7` `v1.6.0 → v1.6.1` upgrades, `3/3` WAL v6→v7 migrations, active-job guard **PASS**, `0` WebKitGTK CRITICAL logs, `14/14` GUI, `17/17` deletion, `13/13` video + `5/5` audio + seek, NLE, Remotion, TTS/subtitles + Edge TTS + libass MP4, `4/4` concurrency suites, **Live Codex + HyperFrames + ZeroTTS full-video E2E PASS (`73.16s`, `4.00s` `h264`/`aac`, `-14.9 dB`)**, **ZeroTTS offline (`unshare -r -n`, `6.08s`, `-14.7 dB`) PASS**, **Faster Whisper live STT (`whisper-tiny-ct2`, `428 ms`, SRT+ASS) PASS**, `idle-bench` `277.07 / 275.09 MiB` (`61.8 FPS`, `0` dropped), `soak-ui` **PASS**, 15-min `soak-prod` (`22` cycles, `16` exports, `idle_delta +49.28 MiB`, `slope 2.27 MiB/min`, Rust `-2.01 MiB`, FDs `116 → 123`), `9.63 GiB` reclaimed, and post-cleanup verification **PASS** (`v1.6.0` rollback retained). See [v1.6.1 verification report](docs/verification/v1.6.1/README.md).

## 1.6.0 — 2026-12-27 (Release Candidate — Linux x86_64; Experimental — Windows/macOS)

- Add cross-platform **Platform Abstraction Layer** (`src-tauri/src/platform/mod.rs`) covering OS-native paths (XDG / LocalAppData / Application Support), `cap-std` confined file writes replacing `/proc/self/fd`, `PATHEXT` agent discovery, cross-platform shells & process-tree cancellation, `trash` crate fallback on Windows/macOS (XDG Trash preserved on Linux), `http://fbmedia.localhost` media URL support on Windows WebView2, DirectML/CoreML/Metal audio accelerator probing, and NVENC/AMF/QSV/VideoToolbox HW encoder discovery.
- Add platform manifests (`platform_supported`, `platform_status`, `supported_platforms`, `managed_size_bytes`, `license`, `dependencies`) to Engine Manager and an active-render-guarded `update` action for managed engines.
- Add portable cross-platform project export/import (`src-tauri/src/portable.rs`, `.fbportable` bundles with POSIX relative paths, SHA-256 verification, and secret/executable/runtime/symlink exclusion).
- Reduce memory growth and package sizes: WebKitGTK `MemoryPressureSettings` + `CacheModel::DocumentViewer`, SQLite `cache_size = -8000` + `maintenance_reclaim()`, rate-limited `reclaim_idle_memory`, bounded render/agent UI caches, `optimize-appimage.py` doc/locale pruning (keeping all 64 GStreamer plugins), and `-Zxz` DEB compression (`DEB 6.22 → 4.77 MiB`, `AppImage 144.9 → 144.4 MiB`).
- Add `.github/workflows/release-cross-platform.yml` build matrix for Linux x86_64, Windows x64 (`NSIS EXE`/`WiX MSI`), macOS arm64 (`DMG`), and macOS x64 (`DMG`) with pinned lockfiles and honest unsigned/unnotarized status reports.
- Verified: `183` Rust tests (`0` failed, `7` ignored), `66/66` Vitest tests, `x86_64-pc-windows-gnu --release --locked` cross-build (`EXIT 0`), `7/7` `v1.5.5 → v1.6.0` upgrades, `3/3` WAL v6→v7 migrations, `14/14` GUI, `17/17` safe deletion, `13/13` video + `5/5` audio + seek, NLE live export, Remotion lifecycle, `4/4` concurrency suites, UI stress soak **PASS**, 15-min production soak (`idle_delta +55.16 MiB` vs `+200.56 MiB` in `v1.5.5`, `slope 2.93` vs `5.65 MiB/min`, Rust PSS `+0.83 MiB`), `9.50 GiB` total reclaimed (`1.04 GiB` repo post-cleanup incl. `.git` and `v1.5.5` rollback), and post-cleanup package launch + read-only DB parity. See [v1.6.0 verification report](docs/verification/v1.6.0/README.md).

## 1.5.5 — 2026-12-26 (Release Candidate)

- Guard desktop crash recovery against a second instance using the same profile, including Linux upgrades from a running 1.5.4 desktop. Broker tools can still connect.
- Reject unsupported or unreadable schema versions before initialization. Keep schema 7, application identity, profiles and existing data paths.
- Add native upgrade checks across AppImage, DEB and RPM payloads. See [verification](docs/verification/v1.5.5/README.md).

## 1.5.4 — 2026-12-25 (Stable — Adaptive Agent Runtime, Safe Project & Media Lifecycle)

- Replace the shared agent turn's default 300-second wall-clock cutoff with independent initial-response, inactivity, and total deadlines across ACP, CLI, RPC, and HTTP. Add **Adaptive** (30 min regular, 2 h Generate/Edit), **Standard**, **Extended**, **Custom**, and **Unlimited** controls in Agent Profile, plus `mm:ss` elapsed timer and stick-to-bottom scroll preservation.
- Bound ACP initialization and HTTP connection establishment at 30 seconds, preserve partial output and session IDs on timeout, and allow cooperative cancel before process/broker cleanup.
- Add SQLite schema **v7** (`deadline_policy_json` + `removed_library_projects`) with a WAL-consistent `pre_v7_*.db` backup snapshot prior to migration.
- Add **Safe Project Deletion & Multi-Select** with FreeDesktop XDG Trash Spec v1.0 (`trash_util.rs`, symlink refusal, atomic `.trashinfo`, `EXDEV` `gio trash` fallback, restore), active render/agent/watcher guards, Open Folder & Trash actions, multi-select batch bar, `Delete` key shortcut, Undo toast, and 3-mode modal (Remove from Library / Move to Trash / Permanently Delete Files requiring exact name).
- Add **Studio & NLE Media Lifecycle Management** (`Unused`/`Duplicates`/`Missing` filters, multi-select batch delete, reference badges, Replace, Relink, Remove Missing, Delete modal, Undo toast) and Tool Broker contracts (`media.list_assets`, `media.find_unused_assets`, `media.find_duplicates`, `media.replace_asset`, `media.remove_asset`, `framebridge_media_cleanup`).
- Fix `1440×900` topbar `Audio Studio` right-edge clipping, dark-on-dark selected Media row contrast, and `Delete` key handling inside sidebar project buttons; update native E2E scripts to use OCR selectors.
- Verified on final rebuilt `1.5.4` packages (`AppImage` `151,734,776 B`, `DEB` `6,306,018 B`, `RPM` `6,343,294 B`): `158` Rust tests passed (`0` failed, `7` ignored, isolated XDG), `34/34` Vitest tests, `release 1.5.4 verified`, package audit `5/5` (`64` GStreamer plugins), ELF `.text` parity, isolated `v1.5.3 → v1.5.4` DEB/RPM/AppImage upgrades, live Antigravity (`440.27 s`) and resumed OpenCode (`320.96 s`) 30 s HyperFrames productions, targeted native render/cancel/trash probe, `13/13` video + `5/5` audio + seek playback checks, paired idle benchmark (`400.71` vs `406.91 MiB` PSS), and 30-min active soak (`core +16.79 MiB`, `148→148` FDs, `0` orphans, `exit 0`). See [RELEASE_1.5.4.md](docs/RELEASE_1.5.4.md) for explicit `BLOCKED`/`FAIL`/`UNVERIFIED` items.

## 1.5.3 — Soft Neo-Brutalism UI/UX Redesign Override (2026-12-24, same package version)

- Redesigned all 5 workspaces and shared components with the **Soft Neo-Brutalism + Bento Grid + Soft Tactile Motion** design system: warm-paper light palette (`#F8EFDF` / `#FFFCF7` / `#171717`) and layered graphite dark palette (`#19191F` / `#26262F` / `#34333E` / `#080809`), pastel categories (`#D5F68A` primary, `#D8CAFF` video, `#BDEEE8` audio, `#FFD581` script, `#BDD4FF` media, `#F7AFD3` effects), panels `3px` border / `16px` radius / `5px 5px 0` shadow, buttons `2px` / `10px` / `3px 3px 0`, modals `3px` / `18px` / `7px 7px 0`.
- Added persisted motion modes **Full / Reduced / Off** (`layout.motionMode`), shared **TooltipLayer**, pastel bento dashboard blocks, category-colored panel headers, timeline clips and NLE toolbar, soft drag/drop feedback, responsive topbar rules down to `1024×768`, and overflow hardening.
- Preserved lazy-loaded workspaces, no Rust business-logic changes, and no new animation framework. Verified on final rebuilt `1.5.3` packages (`AppImage` `151,611,896 B`, `DEB` `6,171,512 B`, `RPM` `6,209,269 B`): UI E2E 14/14 PASS, scaling 100–200% PASS, live OpenCode + ZeroTTS + image download + Draft/Final MP4 with audio PASS, live NLE export with Edge TTS PASS, Codex/Antigravity/Gemini + Custom CLI/RPC/HTTP PASS (X-Kiro/Claude blocked externally), two 30-min active soaks completed with no crashes/orphans: realistic-cadence soak **PASS** (`+51.71 MiB` PSS, core FDs `154→152`, 4 procs); aggressive high-churn soak recorded **FAIL on its strict delta threshold** (`+193.43 MiB` PSS) but converged to the same bounded ~563.5 MiB core plateau; see [SOFT_NEO_BRUTALISM_REDESIGN.md](docs/SOFT_NEO_BRUTALISM_REDESIGN.md).

## 1.5.3 — 2026-12-22 (Stable — Verified Core, ACP + Loopback MCP Broker)

- Add a unified **ACP v1 stdio transport** (`src-tauri/src/agents/adapters/acp.rs`) for OpenCode (`opencode acp`), Antigravity (`agy acp`), Gemini CLI (`gemini --acp`, strictly preserving folder-trust policy and never passing `--skip-trust`/`--yolo`), X-Kiro (`xkcode acp`), and any custom ACP agent registered as `custom_acp` by executable/args with no rebuild. Performs `initialize` → `session/new` → `session/prompt`, streams `session/update` text, maps `session/request_permission` into the native approval UI, and kills the full process group on cancel/drop.
- Add an **ephemeral loopback Streamable-HTTP MCP broker** (`src-tauri/src/agents/broker_mcp_http.rs`): binds only `127.0.0.1:0`, per-run 256-bit Bearer token (constant-time compare), `Host` header allowlist, `512 KiB` body cap, concurrency bound `16`, immediate shutdown at run end. ACP agents receive the URL in `session/new.mcpServers`; CLI adapters opt in with `mcpConfigFlag` and a temporary `0600` MCP config deleted after the run.
- Expand broker tooling from 9 to **13 scope-filtered tools** (10 read-only in Chat/Plan, 13 in Generate/Edit): add `framebridge_web_search` (Wikipedia OpenSearch + GitHub repository search + optional SearXNG), `framebridge_read_pdf` (public PDF URL or project-local `relativePath`), `framebridge_analyze_audio` (measured LUFS/peak/clipping/silence/codec/sample-rate/duration), and `framebridge_transcribe_audio` (installed Whisper model, approval-gated, never auto-downloads). Shared MCP/CLI contracts grow to **18 tools** (`15` `media.*` + `3` `web.*` via `--media-tools`/`--media-exec`/`--media-skill`).
- Add **FIFO parallel-approval queue** in `src/lib/agentRuns.ts` / `AgentPanel.tsx` so concurrent broker approval requests from parallel tool calls queue in arrival order instead of overwriting each other, plus in-memory per-scope **"Allow for session" grants** that are listed/revocable in the UI, never persisted, and never grant other scopes; approvals still run before research-cache lookup.
- Fix **zero-config Edge TTS resolution** in `tool_broker.rs::resolve_online_tts_provider`: `framebridge_generate_speech` without `model_id` uses a saved `edge-tts-online` provider first, then falls back to discovered built-in `builtin-edge-tts`, so Audio Studio's online default works without a pre-existing TTS provider row (unit test `online_speech_resolves_builtin_edge_provider_without_saved_row`).
- Update docs: [UNIVERSAL_TOOL_BROKER.md](UNIVERSAL_TOOL_BROKER.md), [CUSTOM_AGENT_ADAPTERS.md](CUSTOM_AGENT_ADAPTERS.md), and [RELEASE_1.5.3.md](RELEASE_1.5.3.md).
- Verified on final rebuilt `1.5.3` packages (`AppImage` `151,599,608 B`, `DEB` `6,163,804 B`, `RPM` `6,202,254 B`): `147` Rust tests passed (`0` failed, `7` ignored), `34/34` Vitest tests passed, live OpenCode ACP + loopback HTTP MCP 2-turn HyperFrames E2E (real `astral-sh/uv` README/`Astral.svg`, ZeroTTS + zero-config Edge TTS, web search, local PDF, audio analysis, Final MP4 `335,690 B`, `4.80 s`, H.264/AAC, `−21.5 dB`), live Codex App Server E2E (Final MP4 `110,413 B`, `5.00 s`, H.264/AAC, `−21.3 dB`), zero-rebuild custom ACP E2E, Video Editor NLE live export (`156,308 B`, `4.50 s`, H.264/AAC, `−22.7 dB`), `18` CLI media/web tools, DEB/RPM `1.5.2 → 1.5.3` schema-v6 upgrades, package audit (64 GStreamer plugins), `13/13` video + `5/5` audio playback/seek regression, idle RAM `238.78 MiB` PSS, 5-minute mixed soak `279.89 → 280.11 MiB` PSS. Antigravity `agy` live run was blocked by individual subscription quota; Claude Code/Gemini/X-Kiro live runs blocked by auth/folder-trust/paid-plan gates; SearXNG, Custom Search Provider, remote PDF, live STT, third-party LLM `custom_rpc`, and sudo install remain unverified (see [RELEASE_VERIFICATION.md](RELEASE_VERIFICATION.md)).

## 1.5.2 — 2026-12-22 (Stable — Verified Core)

- Route approved Video Studio speech and public research through the application-owned tool broker (Codex App Server dynamic tools and reviewed custom streaming JSON-RPC adapters with `"toolBroker": true`).
- Use the installed ZeroTTS model or Edge TTS, validate generated WAV files and register them as project audio assets; isolate Edge TTS intermediate files in a `0700` staging directory.
- Add bounded 5-attempt cancellable retry (`350 ms * attempt` backoff, `10–60 s` per-attempt timeout) and a 1 KiB `stderr` tail in `synth_edge_tts` / `wait_cancellable_child` to handle transient Edge TTS `NoAudioReceived` failures (`6/6` Aeri Vietnamese lines passed on final `1.5.2` AppImage).
- Add bounded public research cache (`32` entries, `120 s` TTL, expired-then-oldest eviction, errors never cached) with `watch::channel` single-flight coalescing and `AppError` variant preservation (`CachedErr`).
- Fix NLE attachment codec probing (`attachments.rs::probe_details` + cache key `b"v2"`), add `NleMediaAsset::has_audio_stream()` across all 5 callers (`render`, `commands`, `review`), and infer `ClipKind` from the registered asset when `add_clip` omits `kind`.
- Keep legacy CLI tool discovery from interrupting active desktop jobs by opening SQLite via `Database::open_for_tools` (skipping startup crash recovery).
- Add **Universal Image Search & Media Asset Discovery** inside the Universal Tool Broker (`9` broker tools total, `15` shared `media.*` MCP/CLI contracts via `--media-tools`, `--media-exec`, `--media-skill`): Openverse (no key), Wikimedia Commons (no key), Public GitHub Repo Assets (no key / optional token), optional SearXNG, and optional Custom Search Provider configured once in Settings → Media Search (`SecretStore`).
- Upgrade SQLite schema to **v6** (`project_media_assets` table with automatic `pre_v6_<ts>.db` backup) tracking source URL, resolution, MIME, SHA-256 content hash, author, license, verification flag, and commercial-use status; add streaming downloads (max `2` concurrent, `128 MiB` disk reserve preflight, per-chunk cancel, SHA-256 deduplication, `/proc/self/fd` atomic publish, SVG script stripping, `ffprobe` validation) and local `resize`/`convert`/`optimize` preserving originals.
- Add Neo-Brutalist `MediaSearchSettingsTab.tsx` (lazy-loaded) and compact Media Panel license/author/resolution metadata readout (EN/VI).
- Verified on rebuilt `1.5.2` packages: `134` Rust tests passed (`0` failed, `7` ignored), `33/33` Vitest tests passed, `DEB`/`RPM` `1.5.1 → 1.5.2` v5→v6 upgrades (`pre_v6_*.db`, `integrity: ok`), sandboxed (`unshare -r -n`) `custom_rpc` HyperFrames live E2E (`h264`/`aac`, `−17.3 dB`, GStreamer playback `0` warnings), RAEA live E2E (`h264`/`opus`, `−16.8 dB`), Video Editor NLE live E2E (`h264`/`aac`, `−20.0 dB`), CLI `--media-tools` (`15` tools), idle RAM `242.26 MiB` PSS (`+6.49 MiB` vs `v1.5.1`), plus prior `20/20` ZeroTTS + `30/30` web broker load and 30-min soak (`341.55 → 341.93 MiB`, FDs flat `137 → 137`, `0` orphans).

## 1.5.1 — 2026-12-22 (Stable Release Gate)

### Fixes & Verification
- Added **shared voice discovery cache & single-flight deduplication** in `TtsManager` (`discovery_sem = 2`, configurable `FRAMEBRIDGE_VOICE_CACHE_TTL_SECS` default `300s`, invalidation on save/delete/import, manual Refresh Voices button in `TtsView.tsx`, `.kill_on_drop(true)` on CLI discovery probes, `SecretStore: Clone`).
- Cached static hardware accelerator probes (`nvidia-smi`/`vulkaninfo`/`rocm-smi`/CUDA) for `15s` inside `spawn_blocking`, invalidated on model download/delete/force-refresh while keeping `/proc` RAM/PSS reads live.
- Fixed AppImage `apprun-hooks/linuxdeploy-plugin-gstreamer.sh` so `APPDIR` resolves before exporting `GST_PLUGIN_SCANNER_1_0`/`GST_PLUGIN_SCANNER` — **0 `GST_PLUGIN_SCANNER` warnings** with all **64** GStreamer plugins preserved.
- Verified **stress plateau** (`100` switches + `100` Audio toggles + `30` refreshes + PTY): peak PSS dropped from `1,159.43 MiB` (`19` procs) to `390.14 MiB` (`5` procs), plateauing flat at `312.31 MiB` (`4` procs, `0 edge-tts` orphans).
- Completed real **30-minute soak test** (`245.72 → 302.93 MiB`, max `313.87 MiB`, flat `3` procs, `72 → 76` FDs, `0` panics, `0` `GST_PLUGIN_SCANNER` warnings).
- Verified **19/19** native codec/seek checks, **1366x768 / 2560x1440 / 1.25x / 1.5x** native GUI checks, and live narrated MP4 renders on HyperFrames, RAEA (`Noto Sans`, `0` errors), and NLE (`sidechaincompress` ducking).

## 1.5.0 — 2026-12-22 (Stabilized)

### Final Stabilization (Refined Neo-Brutalism + AURA Clash UI & Zero-Config Audio)
- Unified **4-layer depth system** across all 5 workspaces (`Dashboard`, `Video Studio`, `Script Studio`, `Video Editor`, `Audio Studio`) with refined **Washi Light** (`#EDEAE1`/`#FAF8F0`/`#171717`) and **Sumi Dark** (`#171817`/`#242624`/`#A3A597`/`#080908` + subtle top inner highlight) palettes.
- Unified top navigation active pill across all 5 tabs (removed legacy `.workspace-tab.audio-active` override) with responsive compact rules down to `1024x768` and `GDK_SCALE=2`.
- Fixed Audio Studio UX honesty & polish: grouped left rail (`Creation` / `Management`), removed fake sine-wave placeholder from `AudioTransportBar` when no audio is loaded, added explicit disabled reason under Generate Speech, translated remaining hardcoded English UI strings (46 new EN/VI keys).
- Refined Dashboard (`Recent Outputs` raised media cards + Audio Studio shortcut) and Script Studio (grouped toolbar + taller writing area).
- Added **Zero-Configuration Universal Audio** defaults: `audio.list_engines` returns configured `defaults`; `audio.generate_speech`/`audio.regenerate_segment` auto-resolve `default_tts_model`/`default_voice_id`, map saved Voice Library profiles, and explicitly reject deleted/missing local models (never auto-downloading or falling back to cloud); `build_selective_tts_prompt_hint` surfaces configured defaults only on audio prompts.
- Verified real WebKitGTK H.264/AAC playback on the packaged `v1.5.0` AppImage (`verify-appimage-playback.py`: timecode `00:01.05 → 00:03.01 → 00:04.00`, pixel diffs `13.26` / `15.737`, 0 GStreamer errors).

### Universal AI Audio Studio & Model Manager

- Added **Audio Studio / Xưởng Âm thanh** as the 5th lazy-loaded workspace (`src/features/audio-studio/`, `src-tauri/src/audio_studio/`, Neo-Brutalism + AURA Clash UI with acid-lime `#D5FF49` CTAs, full EN/VI & Light/Dark/System themes).
- Added **Universal AI Model Manager** with verified official catalog (ZeroTTS ONNX, Edge TTS, Faster-Whisper Tiny/Base, whisper.cpp GGML, Kokoro 82M, OmniVoice, Qwen3-TTS, Fun-CosyVoice3), preflight disk/hardware/license confirmation, resumable HTTPS Range downloads (pause/resume/cancel/retry), SHA-256 verification, isolated opt-in `uv` Python runtimes, local import (link default / copy), integrity checks, shared workspace reference tracking, and **real disk deletion** returning exact reclaimed bytes while preserving user audio/voices/projects.
- Added **Storage Manager** (inode-deduplicated breakdown, `statvfs` free space, dry-run cleanup, atomic storage migration) and **Hardware & Worker Lifecycle** (real `/proc` & `nvidia-smi` probing, `low_memory`/`balanced`/`keep_warm` idle reaper, zero startup model loading/workers, strict GPU safety without silent CPU fallback).
- Added **Voice Library**, zero-shot **Voice Cloning** (ZeroTTS with explicit consent), honest **Voice Design** capability reporting, **Speech-to-Text** (`whisper_worker.py` with PyAV 19.x-safe stdlib WAV loader & real `asr_alignment` word timestamps, SRT/ASS/VTT/TXT export), **non-destructive FFmpeg Audio Editor** (trim/fade/gain/speed/loudnorm/silence-trim/denoise/compressor/limiter + `sidechaincompress` music ducking), and **Custom Audio Engine Manifests**.
- Added **Universal AI Agent Audio Bridge** (`audio.*` schema 1.0, 29 tools) via CLI (`--audio-tools`, `--audio-exec`, `--audio-skill`, `--audio-capabilities`), stdio MCP, and selective prompt hints — enforcing approval gates on model download, model/voice deletion, storage migration, and voice cloning without consent.
- Upgraded SQLite schema to **v5** (`audio_models`, `audio_model_refs`, `audio_voices`, `audio_assets`, `audio_settings`) with automatic pre-migration backup.
- Fixed RAEA starter template `Inter` font warning/regression by explicitly declaring `fontFamily: '"Noto Sans", sans-serif'`.
- Added "Send to Audio Studio" handoff in Script Studio and "Send audio to Timeline" / "Send to Video Studio" actions in Audio Studio transport bar.

## 1.4.0 — 2026-12-22

- Added lightweight **Universal TTS Manager** (`src-tauri/src/tts/`) with zero bundled model weights, lazy on-demand initialization, SQLite schema v4 (`tts_providers`, `project_voiceover_settings`), SHA-256 audio caching, bounded concurrency (max 2 workers), cancellation, `SecretStore` credential isolation, and honest local provider discovery (ZeroTTS, Edge TTS, Piper, Kokoro, Custom CLI/HTTP, Skill manifests).
- Added versioned provider manifest import/export (`<config_dir>/tts-providers/*.json`) so compatible providers work without recompiling FrameBridge.
- Added **direct subtitle clipboard paste (`Ctrl+V`), raw SRT/ASS text paste, and native drag-and-drop** (`SubtitleStudioPanel.tsx`) with content-based format detection, UTF-8/BOM/UTF-16 decoding, line-level errors, and automatic timeline clip creation.
- Upgraded ASS parser & `libass` burn-in pipeline to preserve `[Script Info]`, `PlayResX`/`PlayResY`, `[V4+ Styles]`, event layers, override tags (`\pos`, `\move`, `\fad`, `\kf`, etc.), drawing/duplicate-layer detection, and `fc-list` missing-font fallback without mutating original ASS files.
- Added **Subtitle-to-Voice engine** (`sub_to_voice.rs`) supporting Timing Modes A/B/C (bounded pitch-preserving `atempo`), clean spoken-text extraction (no spoken ASS tags/duplicates), real FFprobe/`volumedetect` non-silence validation, synchronized SRT/ASS export, and honest alignment reporting (`alignment_mode`).
- Integrated **Voice Studio UI** (`VoiceSettingsTab.tsx`, `CompactVoiceBar.tsx`) across Settings, Script Studio, Video Studio, and NLE Video Editor with EN/VI localization, Light/Dark/System themes, and Soft Neo-Brutalism design tokens.
- Added 27 versioned `tts.*`/`subtitle.*` AI agent tools, CLI bridges (`--tts-tools`, `--tts-exec`, `--tts-skill`), MCP routing (152 tools), selective prompt hints, `studio.attach_voiceover` / `studio.burn_subtitles_post`, NLE `sidechaincompress` music ducking, and `nle_burn_subtitles_and_voice`.
- Hardened `media_transport.rs` and `video_editor/media/transport.rs` (HTTP/1.1 keep-alive, CORS/`Cross-Origin-Resource-Policy`, OPTIONS preflight, 32 permits) and surfaced real `HTMLMediaElement.error` diagnostics with Retry in `VideoPreview.tsx`.

## 1.3.1 — 2026-12-21

- Added native clipboard image and file-reference paste, external file-manager drops, and a shared attachment tray for studio, script, editor, and review prompts.
- Added scoped draft storage, bounded background import, project-relative asset references, NLE linked-media registration, and selected-attachment manifests.
- Added declared HTTP image-part delivery and JSON-RPC attachment parameters for custom adapters.

## [1.3.0] - 2026-12-21

### Added

- **NLE AI Visual Review, QA and Self-Refinement (`video_editor/review/`)**:
  - Real preview observation engine rendering the current timeline through the existing single-FFmpeg
    composer at bounded low resolution; content-addressed, revision-scoped cache; frames, frame
    sequences, contact sheets, segments, final-export frame inspection and before/after comparison.
  - Technical inspection: timeline gaps/overlaps/missing media, text safe-area layout metrics,
    subtitle timing/overflow, mask feather/bounds, effect/color extremes, keyframe motion jumps,
    speed-curve abruptness, rendered black frames/exposure/saturation/clipping, mixed-timeline PCM
    audio clipping/RMS/loudness/envelope/balance, consecutive-frame motion analysis and OCR
    (tesseract when installed).
  - Versioned `QualityReport` schema 1.0 with objective/subjective classification, no fabricated
    confidence or aesthetic scores, honest limitations, resource usage and budgets.
  - `review.*` Tool API (29 tools) exposed in the `editor.*` registry, CLI bridge (`--nle-exec`,
    `--nle-tools`, `--nle-skill`, `--nle-mcp`) and MCP; contextual skill routing keeps review tools
    out of ordinary chat.
  - Validated refinement plans through the existing `EditorTransaction` API (pre-refinement
    checkpoints, optimistic revision checks, oscillation guard, atomic apply, re-render verification
    with metric checks, revert/accept, revision comparison, persisted history).
  - New transaction operations/tools: `update_text`, `update_subtitle`, `crop`, `freeze_frame`,
    `reverse_clip`, `apply_lut`, extended `set_transform` (`scale_x/scale_y/anchor`).
  - NLE collapsible **AI Review** panel (lazy-loaded) with real sampled frames, severity filters,
    click-to-seek findings, mode/budget controls, before/after side-by-side and split comparison,
    history, revert/accept, EN/VI and light/dark/system themes.
- **Model-specific multimodal capability detection (`modality.rs`)**: conservative model-family
  image heuristics combined with actual adapter attachment transports (OpenCode `-f`, Codex `-i`,
  xKiro `--attach`, custom CLI `attachmentArgs`), explicit `model-capabilities.json` overrides,
  text-only fallback that never claims visual inspection, and a new `agent_model_capabilities`
  command.
- **Multimodal reviewer adapter for NLE**: real image attachments, structured JSON findings,
  prompt/response evidence recorded in reports, cancellation, mode A single-agent, dual-agent and
  technical-only support.
- **Video Studio (HyperFrames / RAEA) visual review and source refinement (`studio_review/`)**:
  - Automatic render artifact registry keyed to lightweight source-only snapshots (media binaries,
    `node_modules`, build outputs, `.git` excluded).
  - Scene-aware frame/contact-sheet/segment extraction from actual rendered artifacts; engine
    validation; audio/motion/black-frame/color/OCR analysis; versioned `StudioQualityReport` 1.0.
  - 32 `studio.*` tools, `--studio-tools` / `--studio-exec` / `--studio-capabilities` /
    `--studio-skill` CLI bridges, automatic contextual review tool injection for Video Studio.
  - Engine-aware coding-agent refinement loop: source checkpoint -> agent edits existing source ->
    source diff -> existing engine validation (GSAP integrity/RAEA check preserved) -> draft render
    via existing render pipeline -> after review -> targeted verification -> bounded controller,
    conflict detection, undo/restore/accept.
  - Lazy-loaded **AI Review & Auto-Refine** panel in Video Studio near preview/render controls with
    real observations, reviewer/coding agent/model selection, findings, source diff, before/after
    compare, undo/accept, EN/VI and budget controls.
- **SQLite schema v3** additive tables for studio render artifacts, source revisions, review reports
  and refinement records; existing v2 databases are backed up before migration.

### Optimized & stabilized (final release candidate, pass 2)

- Rust release profile `opt-level = "z"` (fat LTO, codegen-units 1, strip symbols, panic abort
  preserved): release binary 12,796,952 → **11,664,376 B** (−8.85%).
- AppImage optimizer `scripts/optimize-appimage.py`: keeps a curated **64-plugin** local playback
  GStreamer subset (H.264/openh264, AAC/faad, **H.265/de265, AV1/aom, ProRes/libgstlibav + full
  libav closure** and `debugutilsbad`/fakevideosink restored after native regression testing showed
  black video without them), removes 211 non-playback plugins + GIR typelibs, symlinks 13 duplicate
  libraries, prunes 117 unreferenced libraries (34,345,676 B), canonicalizes the desktop entry and
  installs AppStream metainfo, repacks zstd level 22. AppImage 170,985,976 (stock build; baseline
  RC 171,424,248) → **150,813,176 B** (−11.80% vs stock / −12.02% vs baseline); extracted
  497,388,942 → **421,380,083 B** (−15.28%).
- DEB/RPM metadata finalizer `scripts/finalize-linux-packages.py`: canonical desktop entry
  `io.framebridge.ruststudio.desktop` (matching AppStream launchable), removes legacy
  `FrameBridge Studio.desktop`, preserves package name `frame-bridge-studio`, dependencies and
  upgrade path. Final DEB **5,297,662 B** (stock 5,490,326); RPM **5,330,849 B** (stock 5,495,126).
- Final checksums: AppImage `bbe4247e1bea9d27de82b03ac44f865b978a7897ec29d86586408166312741be`,
  DEB `de245b11f55e0c10f54990e0a48848cc9564780282e438ec9858d0a9fd2c75d4`, RPM
  `ca93bfb73e5066f838be3f1fb420cd849d5305adc9a2938360ee9b638e7b9823`.
- HyperFrames headless CLI recovered without touching GUI `/usr/bin/hyperframes`: auto-detect
  official desktop-bundled wrapper `~/.config/HyperFrames/agent-cli/bin/hyperframes` (v0.10.28)
  plus enriched child PATH; live Codex E2E PASS (AI generation → lint validation → draft render →
  preview → multimodal review → agent source refinement #FF00FF→#D651D6, saturation 0.9553→0.7061
  → revised render → comparison 37.258 mean abs pixel diff / 91.8% pixels changed → final MP4 →
  revert).
- Multimedia regression fixed and audited natively: all 13 requested video format/container fixtures
  (H.264/AAC, HEVC, AV1, VP8/VP9+Opus, MOV, MKV, WebM, MP4, ProRes, MP3/FLAC/PCM/Vorbis audio in
  video), 5 audio-only formats, preview, audio playback (PulseAudio streams), native seek,
  import/probe, thumbnails, waveform, proxy/reverse proxy, frame extraction, software export and
  real NVENC hardware export PASS; screen/webcam/mic recording UNSUPPORTED (not implemented).
- Live agent retest: Codex verified all workflows and advanced keyframes; OpenCode 2.6.5 catalog
  591 + chat/resume + valid HyperFrames generation/lint/draft render (agent kept 10 s starter
  duration vs requested 5 s); Antigravity 1.6.1 catalog 23 + chat/resume + valid 5 s generation/
  lint/draft render; Gemini 0.72.1 catalog 6 + chat; xKCode blocked by paid-plan entitlement;
  Claude Code signed out; OpenRouter-direct quota not retested.
- Verification: `verify-release.sh` and `audit-linux-packages.py` PASS; DEB/RPM/AppImage native
  review smokes PASS; AppImage direct FUSE launch PASS; `gtk-launch io.framebridge.ruststudio`
  launcher PASS for DEB/RPM; isolated-root dpkg/rpm 1.2.0→1.3.0 upgrade PASS; 91 Rust tests + 29
  frontend tests PASS; short 144 s soak clean with no crash (2-hour soak UNVERIFIED). Details:
  `docs/PACKAGE_SIZE_OPTIMIZATION.md`, `docs/RELEASE_VERIFICATION.md`.

### Verified

- Live Codex (`gpt-6.2-sol`) NLE: randomized visual review recognized colors/shape/clipping from
  real frames and completed verified technical refinement + MP4 export + revert (16.28 s).
- Live Codex RAEA: multimodal review recognized magenta fixture; coding-agent edit
  `compositions/main.tsx` (`#FF00FF`→`#C64CC6`); saturation 0.9439→0.6825; all targeted findings
  resolved; final MP4; revert restored source (142.16 s).
- Live Codex HyperFrames: full generation → validation → draft render → preview → multimodal review
  → source refinement → revised render → comparison → final MP4 → revert PASS (154.92 s).
- HyperFrames CLI detection, multimedia pruning parity, desktop metadata identity and isolated
  package upgrades are verified; external account limits are reported honestly in
  `docs/RELEASE_VERIFICATION.md`.

## [1.2.0] - 2026-12-21

### Added

- **Independent Professional Video Editor Workspace (NLE)**:
  - Fourth top-bar workspace tab (`Video Editor` / `Chỉnh sửa Video`) placed
    immediately after Script Studio, lazy-loaded as its own frontend chunk
    (`134.25 kB` JS / `38.66 kB` gzip; main bundle `346.03 kB` / `105.79 kB` gzip).
  - Universal Agent Auto-Onboarding (`AgentCompatibilityWizard.tsx`,
    `onboarding.rs`), live `UniversalCapabilityRegistry`, and auto-generated
    versioned Editor Skill (`Minimal` / `Contextual` / `Full`) covering **91**
    live `editor.*` tools, CLI flags (`--nle-capabilities`, `--nle-skill`),
    Vietnamese greeting routing fix, `normalize_op` transaction unwrapping, and
    layout clipping fixes verified in native Xephyr Dark & Light captures.
  - Verified live `codex` full E2E (Scenario A short + follow-up + Scenario B
    deterministic `$ref:tail` + undo + real MP4 exports), 63 automated Rust
    tests, 25 frontend tests, matched `v1.1.0` vs `v1.2.0` idle PSS
    (`+1.57 MiB` cold / `+0.39 MiB` warm), and `AppImage`/`DEB`/`RPM` packages
    with `SHA256SUMS` (`5.74 GiB` cache reclaimed post-cleanup).
  - Completely isolated Rust backend under `src-tauri/src/video_editor/` with
    lazy `OnceLock` initialization (`NleLazyState`), separate SQLite database
    (`<data_dir>/video-editor/nle.db`), separate project storage, and separate
    XDG cache directories (`thumbnails`, `waveforms`, `previews`, `proxies`).
  - Runtime disable switch `FRAMEBRIDGE_DISABLE_VIDEO_EDITOR=1` (reported via
    `AppInfoPayload.videoEditorEnabled`) leaving Dashboard, Video Studio, and
    Script Studio fully operational when disabled.
  - Integer microsecond (`TimeUs`) timeline engine with rational FPS math,
    multi-track editing (Video/Overlay/Audio/Text/Subtitle/Sticker/Adjustment),
    split/trim/ripple/roll/slip/slide edits, snapping, markers, grouping,
    compound clips, and bounded 200-entry undo/redo history.
  - Real-time Canvas 2D compositor with bounded HTML5 `<video>`/`<audio>`/`<img>`
    pool, Web Audio API multi-track mixer (3-band EQ, compressor, pan, fades,
    master VU meter), before/after color split, Histogram/Waveform/Vectorscope
    scopes, preview quality (`Full`/`Half`/`Quarter`), snapshot, and fullscreen.
  - 6 keyframe easing curves (including Newton-Raphson cubic Bezier), loop &
    ping-pong modes, piecewise speed ramp integration, 15 transitions with clip
    handle validation, 23 parameterized effects, color grading + `.cube` 3D LUT
    validation, masks/chroma key/luma key, Vietnamese UTF-8 SRT/VTT/ASS parsing
    and `libass` burn-in, 7 original vector graphics, and 10 original templates.
  - Single-FFmpeg `filter_complex` export engine supporting MP4, MOV, WebM, MKV,
    GIF, audio-only, image sequences, transparent alpha (VP9 / ProRes 4444),
    runtime HW encoder verification with automatic software fallback, staging
    directory atomic publish, mandatory `ffprobe` validation, and clean cancel.
  - Built-in local FFmpeg smart tools (silence detect, scene cut detection, beat
    detection, LUFS loudness measurement), honest optional AI Model Manager
    (never auto-downloads or bundles models), narrow versioned Universal Agent
    command bridge (`NleEditOperation`), and plugin manifest v1 validator.
  - Optional explicit `"Open in Video Editor"` handoff buttons from Media Panel
    and Script Studio without sharing mutable state or modifying source files.
- **Documentation**: `docs/NLE_ARCHITECTURE.md`, `docs/NLE_PROJECT_SCHEMA.md`,
  `docs/NLE_MEDIA_ENGINE.md`, `docs/NLE_AI_AND_PLUGINS.md`,
  `docs/NLE_FEATURE_MATRIX.md`, `docs/RELEASE_1.2.0.md`, and
  `design-system/framebridge-studio/pages/video-editor.md`.

### Preserved

- Application ID (`io.framebridge.ruststudio`), executable name
  (`framebridge-rust-studio`), XDG paths, existing SQLite database, Video
  Studio, Script Studio, Production Hub, HyperFrames/RAEA/Mech Pixel engines,
  Universal Agent Manager, terminal, themes, shortcuts, and v1.1.0 rollback
  packages.

## [1.1.0] - 2026-12-20

### Added

- **About dialog** in the top bar (version, application ID, executable name,
  XDG data/config directories, detected render engines, license notice).
- **Version display in Settings → Storage** (`App Version: v1.1.0`).
- **Read-only CLI introspection**: `framebridge-rust-studio --version` and
  `--help` print the package identity/version without opening a desktop window.
- **Release verification suite** under `test-artifacts/v1.1.0/` covering the
  packaged 1.0.0 → 1.1.0 data upgrade, package content/secret audit, native
  package matrix, real OpenCode → HyperFrames and RAEA workflows, live agent
  adapters, UI responsiveness/theme/locale checks, and matched performance
  benchmarks.
- **Release documentation**: `docs/RELEASE_1.1.0.md`,
  `docs/RELEASE_VERIFICATION.md`, and refreshed installation/performance docs.

### Fixed

- **Clean shutdown with active work.** Closing the main window while an agent
  run, render job, or PTY terminal was active could leave the child process
  alive. Application exit now cancels all registered agent runs, cancels active
  renders, shuts down every PTY tab, stops the project watcher, and briefly
  waits for process-group teardown before exiting. Regression tests cover the
  three manager cleanup paths.
- **AppImage child Python environment.** Tauri's AppRun launcher exports
  `PYTHONHOME`/`PYTHONPATH` pointing into the mounted AppDir, which broke
  external Python-based custom CLI and JSON-RPC agents launched from the
  AppImage. Startup now scrubs only AppImage-polluted Python variables so
  child agents and terminal processes inherit the host Python configuration;
  DEB/RPM and user-provided environments are unaffected. A regression test
  covers the scrub predicate.

### Changed

- Bumped the application version to **1.1.0** in `package.json`,
  `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` (local package entry only),
  `src-tauri/tauri.conf.json`, and the AppStream metainfo release list. The
  historical 1.0.0 AppStream release entry is preserved.
- Updated Linux installation/package documentation and package filenames to
  version 1.1.0 while keeping the independent `io.framebridge.ruststudio`
  identity, binary name `framebridge-rust-studio`, and existing XDG storage
  paths.
- Kept all existing features, UI design, themes, EN/VI dictionaries, GSAP
  integrity pinning, GStreamer media bundling, and dependency lockfiles
  intact.

### Security

- Packages were audited for databases, credentials, secrets, project files,
  development caches, debug symbols, and non-runtime artifacts. No user data,
  API keys, or private configuration are bundled. SQLite secrets remain `0600`.

## [1.0.0] - 2026-12-19

Initial public Rust/Tauri Linux edition with Production Hub, Video Studio,
Script Studio, dynamic agent/model discovery, custom CLI/JSON-RPC/HTTP/PTY
adapters, integrated PTY terminal, HyperFrames and RAEA integrations, timeline
preview, GSAP integrity pinning, and AppImage/DEB/RPM packaging. See
`docs/STABILIZATION_REPORT.md`, `docs/EDITORIAL_RELEASE_REPORT.md`, and
`docs/UNIVERSAL_AGENT_VERIFICATION.md` for the historical 1.0.0 evidence.
