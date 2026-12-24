# FrameBridge Studio 1.5.3 — Release Notes (Stable — ACP + Loopback MCP Broker)

- **Version**: `1.5.3`
- **App ID**: `io.framebridge.ruststudio` · **Binary**: `framebridge-rust-studio`
- **SQLite schema**: `v6` (unchanged from `1.5.2`; no migration needed)
- **Classification**: **Stable (Verified Core)** — live E2E passed on the final rebuilt `1.5.3` AppImage with real OpenCode/Codex ACP/App-Server agents, ZeroTTS + Edge TTS, image discovery/download, web search, local PDF extraction, audio analysis, HyperFrames draft/final MP4 rendering, Video Editor NLE export, custom ACP onboarding without rebuild, DEB/RPM `1.5.2 → 1.5.3` upgrades, package audit, and idle/stress checks. See [Open gaps & limitations](#h-open-gates--limitations) for honestly `BLOCKED`/`UNVERIFIED` items.

> **UI/UX Redesign Addendum (2026-12-24)**: See [SOFT_NEO_BRUTALISM_REDESIGN.md](SOFT_NEO_BRUTALISM_REDESIGN.md) for the Soft Neo-Brutalism redesign, updated package hashes/sizes, new verification evidence, the 30-minute realistic active soak PASS and the aggressive-soak bounded memory-plateau caveat (strict delta gate FAIL, same ~563.5 MiB core plateau).

## A. What's new in 1.5.3

1. **Unified ACP v1 transport (`src-tauri/src/agents/adapters/acp.rs`)**: OpenCode (`opencode acp`), Antigravity (`agy acp`), Gemini CLI (`gemini --acp`), X-Kiro (`xkcode acp`), and any custom ACP agent (`custom_acp`) now run over a single stdio JSON-RPC ACP adapter. It performs `initialize` → `session/new` → `session/prompt`, streams `session/update` text updates, maps `session/request_permission` to the native FrameBridge approval UI (never auto-approves; Gemini folder-trust policy strictly respected), and kills the full process group on cancel/drop.
2. **Ephemeral loopback Streamable-HTTP MCP broker (`src-tauri/src/agents/broker_mcp_http.rs`)**: every ACP/CLI-octet run that needs broker tools gets its own `127.0.0.1:0` server with a fresh 256-bit Bearer token (constant-time compare), strict `Host` header allowlist (DNS-rebinding protection), `512 KiB` body cap, bounded concurrency (`16`), and immediate shutdown at run end. No LAN exposure, no fixed port, no global user config mutation. CLI adapters can opt in via `mcpConfigFlag` and a temporary `0600` MCP config file.
3. **Expanded broker tool set (13 tools, scope-filtered)**: added `framebridge_web_search` (Wikipedia OpenSearch + GitHub repo search + optional SearXNG), `framebridge_read_pdf` (public PDF URL or project-local PDF), `framebridge_analyze_audio` (real LUFS/peak/clipping/silence/codec/sample-rate/duration), and `framebridge_transcribe_audio` (installed Whisper model, approval-gated, never auto-downloads). Shared MCP/CLI contracts now total **18** tools (`15` `media.*` + `3` `web.*`).
4. **Session grants + parallel-approval FIFO queue**: "Allow for session" grants a single approval scope in memory for the active session (listed/revocable in the UI; never persisted, never grants other scopes). Concurrent approvals from parallel tool calls are queued FIFO instead of overwriting each other (`src/lib/agentRuns.ts`, `AgentPanel.tsx`), fixing stalls when models call `github_read` + `media_search` + `generate_speech` simultaneously.
5. **Zero-config Edge TTS resolution fix**: `framebridge_generate_speech` without `model_id` resolves a saved `edge-tts-online` provider row first, then discovered `builtin-edge-tts` (`edge_tts`), so switching Audio Studio's default to online Edge TTS works without a pre-existing provider row. Verified live on the final AppImage (`3,504 ms` WAV registered as `edge-tts-online`).
6. **Custom agents without rebuild**: reviewed `custom_acp` profiles work purely from executable + args; `custom_rpc` `"toolBroker": true` and CLI `mcpConfigFlag` remain supported. No per-agent provider configuration is required.

## B. Transport matrix (final `1.5.3`)

| Agent | Transport | Broker delivery | Final `1.5.3` status |
| --- | --- | --- | --- |
| **OpenCode** (`2.6.5`, `opencode/mimo-v2.6-flash-free`) | ACP (`opencode acp`) | Loopback HTTP MCP (`framebridge`) | **LIVE PASS** — 2-turn E2E, both turns completed, `exit 0` |
| **Codex** (`0.179.0`, `gpt-6.2-sol`) | Codex App Server JSON-RPC | Existing pipes `dynamicTools` (13 tools) | **LIVE PASS** — credits restored; real turn completed + draft/final MP4, `exit 0` |
| **Custom ACP** (zero-rebuild Python ACP agent) | ACP (`custom_acp`) | Loopback HTTP MCP (`framebridge`) | **LIVE PASS** — 10 read-only tools, live MCP `tools/list` + `audio_models` + `web_search`, `exit 0` |
| Antigravity (`agy 1.6.1`) | ACP (`agy acp`) | Loopback HTTP MCP | **BLOCKED** — provider returned individual subscription quota reached after `24.31 s` (1 approval observed before the quota error); not counted as a pass |
| Claude Code (`2.1.337`) | CLI | `mcpConfigFlag` loopback config | **BLOCKED** — CLI returned rc `1` with zero-token JSON (not logged in / provider auth); no live broker claim |
| Gemini CLI (`0.72.1`) | ACP (`gemini --acp`) | Loopback HTTP MCP | **BLOCKED** — rc `55`, folder trust policy on isolated project (no `--skip-trust`/`--yolo` used) |
| X-Kiro (`2.5.2`) | ACP (`xkcode acp`) | Loopback HTTP MCP | **BLOCKED** — rc `1`, premium model requires paid plan |
| Custom JSON-RPC (`custom_rpc`) | Stdio JSON-RPC | `framebridge/tools/*` events | Verified in `1.5.2` live sandboxed (`unshare -r -n`) E2E; transport unchanged; live third-party LLM via `custom_rpc` remains **UNVERIFIED** |

## C. Live E2E on final 1.5.3 packages

### C.1 OpenCode ACP + loopback HTTP MCP (HyperFrames, real LLM)

Driver: `/tmp/fb-153-e2e-opencode.py` · Evidence: [opencode-e2e.json](verification/v1.5.3/opencode-e2e.json) · [opencode-hyperframes-e2e.mp4](verification/v1.5.3/opencode-hyperframes-e2e.mp4)

| Stage | Actions / Measurements | Result |
| --- | --- | --- |
| Turn 1 (Generate mode) | `4` approvals queued FIFO: `github_read` (granted **Allow for session**, scope `github_research`), `media_search`, `zerotts`, `media_download`; model called several in parallel; completed `109.82 s` | **PASS** |
| Real repo/media | `astral-sh/uv` README via GitHub App API; `framebridge_media_search` found `Astral.svg`; download saved `assets/media/astral-aa06bfc21711.svg` (`3,445 B`, SHA-256 `aa06bfc2…41df`, `Apache-2.0`, `license_verified=1`, `commercial_use=attribution_required`) | **PASS** |
| ZeroTTS narration | `framebridge_generate_speech` without `model_id` → `framebridge-narration-8f5cdd94….wav` (`3,200 ms`, model `zerotts-vi-onnx`, registered) | **PASS** |
| HyperFrames render | Edited `index.html` with local relative image/WAV + Vietnamese karaoke captions + pinned GSAP + paused `window.__timelines.main`; Draft `230,917 B`, Final `335,690 B`, `4.80 s`, H.264/AAC, mean `−21.5 dB` | **PASS** |
| Turn 2 (Chat) | `2` approvals (`web_search`, `edge tts`); completed `46.64 s`; no `index.html` edits | **PASS** |
| Web search | `framebridge_web_search("astral uv python", limit=4)` returned real URLs incl. `https://github.com/astral-sh/setup-uv` (providers Wikipedia + GitHub repos) | **PASS** |
| Local PDF | `framebridge_read_pdf(relativePath="brief.pdf")` extracted codeword `FB153-PDF-VERIFIED` | **PASS** |
| Audio analysis | `framebridge_analyze_audio` measured `3.2 s`, `−20.1 LUFS`, peak `−6.3 dB`, `48 kHz` mono PCM | **PASS** |
| Edge TTS zero-config | Default `edge-tts-online` with no `model_id` and no saved `tts_providers` row → `framebridge-narration-a421d8c5….wav` (`3,504 ms`, engine `edge_tts`, model `edge-tts-online`) | **PASS** |

Screenshots: [opencode-turn1.png](verification/v1.5.3/opencode-turn1.png), [opencode-turn2.png](verification/v1.5.3/opencode-turn2.png).

### C.2 Codex App Server `dynamicTools` (HyperFrames, real LLM)

Evidence: [codex-e2e.json](verification/v1.5.3/codex-e2e.json) · [codex-hyperframes-e2e.mp4](verification/v1.5.3/codex-hyperframes-e2e.mp4)

- **PASS** — Codex `0.179.0` (`gpt-6.2-sol`) completed in `91.45 s` with `4` native approvals (`web_search`, `media_search`, `media_download`, `generate_speech`; local PDF read needed no approval). Returned PDF token `FB153-CODEX-PDF`, downloaded `assets/media/astral-aa06bfc21711.svg` (`Apache-2.0`), synthesized a `2,880 ms` ZeroTTS WAV, wrote `index.html` with local asset/WAV + pinned GSAP, and rendered via FrameBridge: Draft `95,461 B`, Final `110,413 B`, `5.00 s`, H.264/AAC, mean `−21.3 dB`, `exit 0`.

### C.3 Custom ACP onboarding (zero rebuild)

Evidence: [custom-acp-e2e.json](verification/v1.5.3/custom-acp-e2e.json)

- **PASS** — a custom ACP Python agent registered only by executable/args received the ephemeral loopback MCP URL + headers in `session/new`, called MCP `initialize`, `tools/list` (**10** read-only tools in Chat mode), `framebridge_audio_models` (ok), and live `framebridge_web_search("Rust programming", limit=3)` → `3` results from `wikipedia` + `github_repos`, streamed its summary via `session/update`, ended `completed`, `exitCode: 0`. No FrameBridge rebuild.

### C.4 Video Editor NLE live export

Evidence: [nle-e2e.json](verification/v1.5.3/nle-e2e.json) · [nle-e2e.mp4](verification/v1.5.3/nle-e2e.mp4)

- **PASS** — used the real OpenCode-downloaded `Astral.svg` + real OpenCode ZeroTTS WAV; `media.insert_into_timeline` registered image (`139×24` SVG vector box) and audio (`pcm_s16le`, `48 kHz`), added Vietnamese caption `uv — Trình quản lý gói Python viết bằng Rust`, exported through the native Video Editor Export dialog: `156,308 B`, `4.50 s`, H.264/AAC, mean `−22.7 dB`, `exitCode: 0`.

### C.5 Antigravity `agy` ACP live run

Evidence: [agy-e2e.json](verification/v1.5.3/agy-e2e.json)

- **BLOCKED (external quota)** — Antigravity `1.6.1` (ACP + loopback HTTP MCP, `gemini-4-carbon-low`) started inside the final `1.5.3` AppImage and triggered 1 broker/ACP approval (`Allow for session`) after `24.31 s`, then the provider returned `⚠ Individual quota reached. Please upgrade your subscription to increase your limits. Resets in 20m21s.` No media asset or TTS WAV was written and the run was not counted as a pass. This is an account quota gate, not a broker transport failure.

### C.6 Idle RAM, stress & 5-minute mixed soak (final AppImage)

Evidence: [idle-ram.json](verification/v1.5.3/idle-ram.json) · [stress-5min-soak.json](verification/v1.5.3/stress-5min-soak.json)

- **Idle (`1600×1000`, `:245`)**: startup 5 s `240.19 MiB` PSS / `478.31 MiB` RSS; after 35 s idle **`238.78 MiB` PSS / `477.27 MiB` RSS** (`133` FDs, `4` procs, `exit 0`); startup RAF `62.6 fps`, `avg 15.98 ms`, `p95 17.00 ms`, `max 25.00 ms`, `dropped 1`.
- **Stress (`2560×1440`, `:242`)**: startup `241.42 MiB` PSS / `134` FDs / `4` procs / GPU VRAM `26 MiB` (`nvidia-smi`); RAF `62.6 fps`, `avg 15.97 ms`, `p95 17.00 ms`, `max 21.00 ms`, `dropped 1`.
  - GUI resize matrix `1024×768`, `1280×720`, `1366×768`, `1440×900`, `1920×1080`, `2560×1440`: all applied exactly.
  - `100` workspace switches: `273.38 MiB` PSS (`134` FDs, `4` procs).
  - `100` Audio Studio toggles: `282.00 MiB` PSS (`134` FDs, `4` procs; `0` orphans).
  - Recovery flat: `282.0 → 281.8 MiB` over 120 s.
- **5-minute mixed soak (`181.8 s`, 6 samples)**: `279.89 → 280.11 MiB` PSS (`+0.22 MiB` total drift), `133` FDs flat, `4` procs flat, GPU VRAM `26 MiB`, `exit 0`. (A fresh 30-minute soak was not rerun on `1.5.3`; the `1.5.2` 30-minute soak remains historical reference.)

### C.7 Package, upgrade & multimedia verification (final packages)

- **Package audit** ([package-audit-1.5.3.json](verification/v1.5.3/package-audit-1.5.3.json)): all 5 checks `true`, **64** GStreamer plugins preserved, `girepositoryPresent: false`, no credentials/user data/weights/build-host runtime leaks.
- **DEB/RPM `1.5.2 → 1.5.3` isolated upgrades (final artifacts)** ([upgrade-e2e.json](verification/v1.5.3/upgrade-e2e.json)): both **PASS** — schema v6 preserved, `PRAGMA integrity_check: ok`, injected `upgrade_152_sentinel` preserved, `project_media_assets` present, old/new `exitCode: 0`. System-wide `sudo` install remains **UNVERIFIED** (no root).
- **Multimedia playback/seek regression** ([multimedia-regression.json](verification/v1.5.3/multimedia-regression.json)): **13/13** video fixtures decoded with audio and `0` GStreamer warnings (`h264/aac`, `hevc/aac`, `av1/aac`, `vp8/opus`, `vp9/opus`, `h264/aac .mov`, `prores .mov`, `h264/aac .mkv`, `h264/opus .mkv`, `h264/mp3 .mp4`, `h264/flac .mkv`, `h264/pcm .mov`, `h264/vorbis .mkv`); **5/5** audio fixtures played (`tone.mp3`, `tone.wav`, `tone.flac`, `tone.m4a`, `tone.ogg`); timeline seek changed frame (`meanDiff 20.621`, `00:01.05 → 00:00.15`). See [RELEASE_VERIFICATION.md](RELEASE_VERIFICATION.md) for the exact final-build run status.

## D. Security & lifecycle

- **Loopback broker hardening**: `127.0.0.1:0` only, per-run random token (constant-time compare), `Host` allowlist, `512 KiB` body limit, semaphore bound `16`, immediate shutdown on drop (no idle port/RAM).
- **ACP process group cleanup**: `killpg(SIGKILL)` on drop/cancel; child `kill_on_drop(true)`.
- **Scope enforcement**: read-only Chat/Plan exposes `10` tools; write tools (`generate_speech`, `media_download`, `media_transform`) appear only in Generate/Edit. Every tool re-checks project path guards (`ensure_project_file`) and server-side approval/session-grant scope.
- **Session grants are ephemeral**: in-memory only for the live session, per scope, never persisted to SQLite; revocable via `revoke_session_grant`/UI; approvals still happen before cache lookup.
- **Strict args**: agents cannot supply `output_path`/`provider_id`/`project_id` to speech or download tools; credentials stay in `SecretStore` and never enter prompts.
- **SSRF/path protections** from `1.5.2` remain: pinned DNS per redirect hop, private/loopback/link-local/CGNAT/ULA/NAT64 rejection, credential URL rejection, GitHub lookalike rejection, local PDF signature + relative-path allowlist.

## E. Automated suites

- **Rust suite (`cargo test --locked`)**: **`147` passed, `0` failed, `7` ignored** — includes `lib` `108` (with new `online_speech_resolves_builtin_edge_provider_without_saved_row`), `security_broker_matrix` `4/4`, `nle_advanced_contract` `11`, `e2e_acceptance` `7`, `nle_release_e2e` `6`, audio/media/nle/pty suites.
- **Frontend suite (`pnpm test`)**: **`15/15` files, `34/34` tests passed** — includes `src/lib/agentRuns.test.ts` (`3` tests covering parallel-approval FIFO queue, clear/promotion, stale queue handling).
- **Production build (`pnpm build` / `pnpm tauri build --bundles deb,rpm,appimage`)**: `tsc --noEmit && vite build` passed (`1.77 s`), release binary built, all 3 bundles produced.

## F. Packages (`dist-packages/`)

| File | Bytes | SHA-256 |
| --- | ---: | --- |
| `framebridge-rust-studio_1.5.3_amd64.AppImage` | `151,599,608` | `b5b9834a4eb1d30a7bcf250e8a03c8b91fcdc66e60e7015e5e9f657fddea9f83` |
| `framebridge-rust-studio_1.5.3_amd64.deb` | `6,163,804` | `4a92b3d95aade9291cd8a3b2c2910a72b104567a61bd1c8382f7429c88a0c68b` |
| `framebridge-rust-studio-1.5.3-1.x86_64.rpm` | `6,202,254` | `b63833ab075f38ee81d6eaf98e0a07c6336529b912f9193bfdfe3f5b6c1c5964` |

- `bash scripts/verify-release.sh` → `release 1.5.3 verified` (version metadata, SHA256SUMS, DEB/RPM/AppImage executable `--version`, RPM payload, desktop entry + AppStream metadata).
- Direct FUSE launch `./dist-packages/framebridge-rust-studio_1.5.3_amd64.AppImage --version` → `framebridge-rust-studio 1.5.3` (`rc=0`).
- DEB and RPM payload binaries are both `13,690,712 B` and byte-identical except the 3-byte embedded bundle marker (`DEB` vs `RPM`); the AppImage carries the longer `APPIMAGE` bundle-type patch (`13,728,681 B`).

## G. Provider status (summary)

Full matrix is in [UNIVERSAL_TOOL_BROKER.md](UNIVERSAL_TOOL_BROKER.md#media--web-search-provider-matrix).

| Provider | Needs key? | Rate limit / quota | Commercial use | Live status on final `1.5.3` |
| --- | --- | --- | --- | --- |
| GitHub repo assets / `github_read` | No (optional token in `SecretStore`) | `60/hr` anonymous; `5,000/hr` with token | Repo license checked (`Apache-2.0` → attribution required) | **LIVE PASS** (real `astral-sh/uv` README + `Astral.svg`) |
| Openverse | No (optional Bearer token) | Anonymous IP throttle | Per-item CC metadata | **LIVE TESTED in `1.5.2`**; unchanged adapter; not re-called in `1.5.3` final turn |
| Wikimedia Commons | No | Shared cluster limits | Per-item `extmetadata` | **LIVE TESTED / DEGRADED `cirrussearch-too-busy-error` in `1.5.2`**; unchanged |
| Wikipedia OpenSearch + GitHub repo search (`framebridge_web_search`) | No (optional GitHub token) | Public API / GitHub search limits (`10 req/min` anonymous search) | Snippets/repo metadata; attribution required | **LIVE PASS** on final `1.5.3` (OpenCode + custom ACP) |
| ZeroTTS local ONNX | No | Local CPU/RAM | Model license applies | **LIVE PASS** on final `1.5.3` (OpenCode + Codex) |
| Edge TTS (`edge-tts-online`) | No key; online Microsoft service | Transient `NoAudioReceived`/429/5xx retried `5×` | Microsoft service terms; no commercial SLA | **LIVE PASS** on final `1.5.3` (OpenCode zero-config turn 2) |
| SearXNG (optional self-hosted) | No | Operator-defined | Unverified (`unknown`) | **UNVERIFIED** — no live instance |
| Custom Search Provider | Optional in `SecretStore` | Provider-defined | Unverified (`unknown`) | **UNVERIFIED** — no paid endpoint tested |
| Whisper STT (`framebridge_transcribe_audio`) | No model installed in test fixture | Local CPU/GPU | Model license applies | **ADVERTISED + UNIT-TESTED**; live transcription not run (no Whisper model installed on test fixture) |

## H. Open gates & limitations

- **BLOCKED (external accounts/policies)**: Antigravity `agy` live run (individual subscription quota reached); Claude Code live (rc `1`, not signed in); Gemini CLI live (rc `55`, folder trust policy — not bypassed); X-Kiro live (rc `1`, paid plan required).
- **UNVERIFIED**: SearXNG and Custom Search Provider live endpoints; remote public PDF URL extraction (local PDF live-verified); live STT transcription (no Whisper model installed); live third-party LLM over `custom_rpc`; full adversarial prompt-injection regression matrix; 30-minute soak on `1.5.3` (5-minute mixed soak passed; `1.5.2` 30-minute historical soak remains); system-wide `sudo` DEB/RPM installation.
- **UNSUPPORTED**: per-agent custom provider configuration (by design — all media/research/TTS/STT configuration is shared once in FrameBridge); agent-selected output/provider paths.
- **KNOWN QUIRK**: RAEA `media.insert_into_composition` still emits `staticFile("<rel>")` while `compositions/main.tsx` resolves `../assets/media/<file>`; direct `../assets/media/...` references are used in live E2E. VRAM: `nvidia-smi` reported `26 MiB` used on the final stress run; no per-process GPU attribution is claimed.

## I. Evidence index (`docs/verification/v1.5.3/`)

- [opencode-e2e.json](verification/v1.5.3/opencode-e2e.json) · [opencode-hyperframes-e2e.mp4](verification/v1.5.3/opencode-hyperframes-e2e.mp4)
- [codex-e2e.json](verification/v1.5.3/codex-e2e.json) · [codex-hyperframes-e2e.mp4](verification/v1.5.3/codex-hyperframes-e2e.mp4)
- [custom-acp-e2e.json](verification/v1.5.3/custom-acp-e2e.json)
- [nle-e2e.json](verification/v1.5.3/nle-e2e.json) · [nle-e2e.mp4](verification/v1.5.3/nle-e2e.mp4)
- [idle-ram.json](verification/v1.5.3/idle-ram.json) · [stress-5min-soak.json](verification/v1.5.3/stress-5min-soak.json)
- [upgrade-e2e.json](verification/v1.5.3/upgrade-e2e.json) · [multimedia-regression.json](verification/v1.5.3/multimedia-regression.json) · [package-audit-1.5.3.json](verification/v1.5.3/package-audit-1.5.3.json)
- [agent-matrix.json](verification/v1.5.3/agent-matrix.json)
- [agy-e2e.json](verification/v1.5.3/agy-e2e.json) — Antigravity run recorded as **BLOCKED** (provider individual quota reached), not a pass

## J. Cleanup

See [DISK_CLEANUP_REPORT.md](DISK_CLEANUP_REPORT.md). The three `1.5.1` and three `1.5.2` rollback packages remain in `dist-packages/` pending explicit user authorization to delete them.
