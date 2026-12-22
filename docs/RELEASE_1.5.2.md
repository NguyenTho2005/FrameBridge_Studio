# FrameBridge Studio 1.5.2 — Release Notes (Stable — Verified Core)

- **Version**: `1.5.2`
- **App ID**: `io.framebridge.ruststudio` · **Binary**: `framebridge-rust-studio`
- **Classification**: **Stable (Verified Core)** — all core sandbox-safe execution, ZeroTTS/Edge TTS host execution, bounded research caching, NLE narrated export, HyperFrames/RAEA/Aeri narrated MP4s, `DEB`/`RPM` `1.5.1 → 1.5.2` isolated upgrades, multimedia playback/seek (`0` GStreamer warnings), package audit, and 30-min soak gates passed on the final rebuilt `1.5.2` packages. See [Remaining limitations](#k-open-gates--remaining-limitations) for honestly `BLOCKED`/`UNSUPPORTED`/`UNVERIFIED` items.

## A. Root causes fixed in 1.5.2

1. **Sandbox `AppPaths` / SQLite isolation failure**: Legacy `--audio-*` and `--tts-*` commands resolved XDG paths and opened SQLite inside the agent subprocess (failing in read-only sandboxes), and also ran startup crash recovery that could mark live desktop jobs as `interrupted`. Fixed by routing compatible adapters through the in-process Universal Tool Broker over existing JSON-RPC pipes and introducing `Database::open_for_tools` (no crash recovery) for legacy CLI tools.
2. **NLE attachment codec omission (missing audio in exported MP4)**: `attachments.rs::probe_details` probed only `duration`, `width`, and `height`, leaving `audio_codec`, `video_codec`, `sample_rate`, and `channels` as `None` on linked assets; `render/mod.rs` skipped assets without `audio_codec`. Fixed by extending `MediaDetails` + `probe_details`, bumping the preview metadata cache key (`b"v2"`), adding `NleMediaAsset::has_audio_stream()` (`self.audio_codec.is_some() || self.kind == "audio"`) across all 5 callers (`render/mod.rs`, `commands/mod.rs`, `review/inspect.rs`, `review/observe.rs`), and inferring `ClipKind` from the registered asset when `add_clip` omits `kind`.
3. **Intermittent Edge TTS `NoAudioReceived` failures**: Microsoft Edge TTS (`edge-tts 7.3.1`) intermittently returns `NoAudioReceived` on short Vietnamese phrases and `wait_cancellable_child` previously discarded `stderr`. Fixed by capturing a bounded 1 KiB stderr tail in `wait_cancellable_child` and adding a bounded 5-attempt cancellable retry loop (`350ms * attempt` backoff, `10..=60s` per-attempt timeout) in `synth_edge_tts`.
4. **Uncached public research requests**: Repeated broker research calls hit upstream rate limits directly. Fixed by adding a bounded in-process cache (`32` entries max, `120s` TTL, expired-then-oldest eviction, errors never cached) with `watch::channel` single-flight deduplication and variant-preserving `CachedErr` (`PermissionDenied`, `Validation`, `Conflict`, `Unavailable`) in `src-tauri/src/agents/broker_research.rs`.

## B. Architecture

The Video Studio runner connects Codex App Server (`dynamicTools`) and reviewed streaming JSON-RPC custom adapters (`"toolBroker": true`) to the application-owned tool registry over existing child-process pipes. No listener port is opened and agents never receive DB/model/runtime filesystem paths. Research and speech generation require a fresh desktop approval per call (approval executes before consulting the research cache). See [UNIVERSAL_TOOL_BROKER.md](UNIVERSAL_TOOL_BROKER.md).

## C. Live agent matrix

Earlier on the initial `1.5.2` build (before OpenAI workspace credits ran out), Codex CLI `0.179.0` (`gpt-6.2-sol`) completed native UI broker runs:

| Artifact | Native case | Result |
| --- | --- | --- |
| DEB | Read actual README from `astral-sh/uv` | PASS |
| DEB | Deny `example.com` read in FrameBridge | PASS |
| DEB | Local ZeroTTS, registered Vietnamese WAV | PASS, `4.32 s` at `−14.6 dB` mean |
| DEB | Online Edge TTS, registered Vietnamese WAV | PASS, `3.77 s` at `−19.2 dB` mean |
| DEB | Sandbox `curl` DNS denied vs approved FrameBridge web read | PASS |
| RPM | Local ZeroTTS with default Audio Studio model | PASS, `3.68 s` at `−19.3 dB` mean |
| AppImage | GitHub → ZeroTTS → captioned HyperFrames draft/final MP4 & playback | PASS, [github-to-video-zerotts.mp4](verification/v1.5.2/github-to-video-zerotts.mp4) (`5.0 s`, H.264/AAC) |
| AppImage | GitHub → Edge TTS → captioned HyperFrames draft/final MP4 & playback | PASS, [github-to-video-edge-tts.mp4](verification/v1.5.2/github-to-video-edge-tts.mp4) (`5.0 s`, H.264/AAC) |
| AppImage | RAEA Vietnamese composition + ZeroTTS + draft/final MP4 | PASS, [raea-zerotts.mp4](verification/v1.5.2/raea-zerotts.mp4) (`4.0 s`, H.264/Opus) |
| AppImage | Isolated six-scene Aeri fixture + 6 ZeroTTS WAVs + draft/final MP4 | PASS, [aeri-six-scenes-zerotts.mp4](verification/v1.5.2/aeri-six-scenes-zerotts.mp4) (`7.77 s`, H.264/AAC) |

Post-fix Codex check (`0.179.0`, `gpt-6.2-sol`): **BLOCKED** (`Your workspace is out of credits. Ask your workspace owner to refill in order to continue.`). Post-fix broker checks on the final rebuilt `1.5.2` AppImage therefore used the native `custom_rpc` (`toolBroker: true`) transport.

| Other agent | Version | Native chat result | Broker transport |
| --- | --- | --- | --- |
| Antigravity | `1.6.1` | PASS | Unsupported |
| OpenCode | `2.6.5` | PASS | Unsupported |
| Claude Code | `2.1.337` | Blocked by missing login | Unsupported |
| Gemini | `0.72.1` | Blocked by CLI trust policy on isolated project | Unsupported |
| X-Kiro | `2.5.2` | Blocked by provider paid-model requirement | Unsupported |

## D. Custom adapter & final 1.5.2 AppImage broker E2E

- **Aeri 6-scene Edge TTS (final `1.5.2` AppImage, `custom_rpc` `toolBroker: true`)**: **PASS** — all `6/6` exact Vietnamese lines synthesized via `edge-tts-online` (`pcm_s16le`, `24 kHz`, `−18.5` to `−20.2 dB`), approved natively (`6` dialogs), `12.936 s` total, Draft (`334,092 B`) and Final (`325,445 B`, `12.97 s`, H.264/AAC) rendered cleanly (`exit 0`). [aeri-six-scenes-edge-tts.mp4](verification/v1.5.2/aeri-six-scenes-edge-tts.mp4)
- **Broker load (final `1.5.2` AppImage, 80 approved calls)**: `framebridge_generate_speech` **`20/20`** valid ZeroTTS WAVs (`pcm_s16le`, `48 kHz`, `−15.2` to `−19.3 dB`), `framebridge_web_read` **`30/30`** PASS, peak PSS `1,601,159 KiB` while ZeroTTS ONNX model loaded, `0` orphan workers, `exit 0`. `framebridge_github_read` returned HTTP `403` because this host IP had already exhausted GitHub's unauthenticated rate limit (`x-ratelimit-limit: 60`, `x-ratelimit-remaining: 0`, `x-ratelimit-used: 60`, `x-ratelimit-reset: 1797915551`); errors are intentionally not cached.
- Live inference from an independent third-party LLM over `custom_rpc` remains **UNVERIFIED**.

## E. Security and lifecycle

- Tests cover SSRF blocking (`127.0.0.1`, `169.254.169.254`, `100.64.1.2`, IPv6 loopback/ULA/NAT64), DNS pinning per redirect hop, credentialed URL & GitHub lookalike rejection, strict structured speech args (rejecting agent-supplied `output_path`/`provider_id`/`project_id`), explicit user refusal, and `CachedErr` variant preservation.
- Stopping a real ZeroTTS job terminated its worker and published no partial WAV or asset record. Edge intermediates use a `0700` temp directory dropped on exit.
- The full adversarial prompt-injection regression matrix remains open.

## F. Cross-workspace verification (final 1.5.2 packages)

- **NLE Video Editor narrated MP4 export**: **PASS** — dragged `motion.mp4` + real ZeroTTS Vietnamese `sound.wav` via Nemo into Video Editor; verified `audio_codec == "pcm_s16le"`, `sample_rate == 48000`, `channels == 1` in `nle.db`; committed `editor.apply_transaction` with `kind` omitted on audio (`audioClipKindInferred: "audio"`); exported [nle-narrated.mp4](verification/v1.5.2/nle-narrated.mp4) (`47,940 B`, `1.77 s`, H.264/AAC, mean `−21.6 dB`, `exit 0`).
- **Script Studio**: native document attachment delivery passed (`FBR-065fd81f`).
- **Playback & seek (final `1.5.2` AppImage)**: `verify-multimedia-native.py` — `hyperframes_preview.mp4` `decoded=True`, `audio=True`, `codecErrorInUi=False`, `gstreamerWarnings=[]`, `exit=0`; timeline seek `videoFrameChanged=True`, `frameMeanDiff=20.621`, `timeAfter=["00:01.05", "00:00.15"]`, `exit=0`.

## G. Performance & 30-minute soak

See [MEMORY_PROFILE.md](MEMORY_PROFILE.md) and [soak-30m.json](verification/v1.5.2/soak-30m.json).
- `1.5.2` startup: `239.92 MiB` PSS (`+4.15 MiB` vs matched `1.5.1` `235.77 MiB`), `134` FDs, `4` procs, `62.5 FPS` startup RAF (`avg_ms=16.00`, `p95_ms=17.00`, `dropped=2`).
- `100` workspace switches: `300.37 MiB` PSS (`−10.76 MiB` vs `1.5.1` `311.13 MiB`).
- `100` Audio Studio toggles peak: `429.17 MiB` PSS (`198` FDs, `7` procs; transient workers exited cleanly).
- **30-minute idle soak (`1,800 s`, 32 samples)**: `341.55 → 341.93 MiB` PSS (`+0.38 MiB` total, min `341.52`, max `341.96`), RSS `585.21 → 585.98 MiB`, FDs flat `137 → 137`, flat `4` procs (`0` orphans), `exitCode: 0`.
- Xephyr DRI3 did not supply a VRAM reading. 120-minute extended soak was **not run**.

## H. Regression

- **Rust suite (`cargo test --locked`)**: **`134` passed, `0` failed, `7` ignored** (`lib` `99`, `main` `1`, `audio_studio_e2e` `3`, `e2e_acceptance` `7`, `media_pipeline_regression` `1`, `media_transport` `1`, `nle_advanced_contract` `11`, `nle_agent_onboarding` `3`, `nle_e2e_acceptance` `1`, `nle_release_e2e` `6`, `pty_stream` `1`; `live_review_e2e` `3` ignored).
- **Frontend suite (`pnpm test`)**: **`15/15` files, `33/33` tests passed** (includes `scripts/*.test.mjs` and `release-metadata.test.mjs`).
- **Production build (`pnpm build`)**: `tsc --noEmit && vite build` passed (`1.74 s`).
- **Package audit ([package-audit-1.5.2.json](verification/v1.5.2/package-audit-1.5.2.json))**: all 5 checks `true`, **64** GStreamer plugins preserved, `girepositoryPresent: false`, zero credentials/user data/weights/build-host runtime leaks.
- **DEB & RPM `1.5.1 → 1.5.2` isolated upgrade smoke (v5→v6)**: both **PASS** (`pre_v6_*.db` backup created, `PRAGMA integrity_check == "ok"`, `audio_settings` sentinel preserved, `project_media_assets` table present, `exitCode: 0`). System-wide `sudo` install is **UNVERIFIED** (no root used).

## I. Packages (`dist-packages/`)

| File | Bytes | SHA-256 |
| --- | ---: | --- |
| `framebridge-rust-studio_1.5.2_amd64.AppImage` | `151,509,496` | `820b16284d454c3d836d4a256944834a416bc51137368032d9e03c0ca9fd956d` |
| `framebridge-rust-studio_1.5.2_amd64.deb` | `6,074,914` | `7d9fdd052b3c1846e95689c06fe0895eed00ec468e095dddb42e8ec5cb9a8449` |
| `framebridge-rust-studio-1.5.2-1.x86_64.rpm` | `6,112,134` | `c3b1b7eff637040032f90d8862fd1c919be9bc29b37311880e9e4170b08adbe4` |

Normalized binary parity across all three formats (`13,438,296 B`): `221ca7c410f07a38a9d8a08c6a8ceec850ef6d2ec06d27b57c8567c91b1f80c4`. Direct FUSE launch returned `framebridge-rust-studio 1.5.2`. Raw evidence: [native-e2e.json](verification/v1.5.2/native-e2e.json).

*(Note: copying the DEB-patched binary into the repacked AppImage emits one benign `tauri_utils` WARN about `APPDIR`/`APPIMAGE` not matching the DEB marker; all AppImage features and FUSE execution pass.)*

## J. Cleanup

See [DISK_CLEANUP_REPORT.md](DISK_CLEANUP_REPORT.md). The three `1.5.1` rollback packages remain in `dist-packages/` pending explicit user authorization to delete them.

## L. Universal Image Search & Media Asset Discovery (`v1.5.2`)

Extended the Universal Tool Broker (`9` broker tools total, `15` `media.*` MCP/CLI contracts, schema v6 `project_media_assets` with automatic `pre_v6_*.db` backup, `Settings → Media Search` backed by `SecretStore`, compact Media Panel license readout) without redesigning the Neo-Brutalist UI.

- **Sandboxed (`unshare -r -n`) `custom_rpc` HyperFrames live E2E**: **PASS** (`directInternetBlocked: true`, `8` native approvals, real `astral-sh/uv` README + `Astral.svg` Apache-2.0 + Openverse CC BY-SA 2.0 JPEG `1024×530`, SHA-256 `deduplicated: true`, resize `360×186` `5,392 B` preserving original, ZeroTTS WAV `48 kHz −17.0 dB`, [hyperframes-media-search-e2e.mp4](verification/v1.5.2/hyperframes-media-search-e2e.mp4) `310,755 B`, `6.40 s`, H.264/AAC, `−17.3 dB`, native GStreamer playback `decoded=True`, `audio=True`, `gstreamerWarnings=[]`, `exitCode: 0`).
- **RAEA live E2E**: **PASS** (`media.import_asset`, local `../assets/media/` + ZeroTTS WAV, [raea-media-search-e2e.mp4](verification/v1.5.2/raea-media-search-e2e.mp4) `316,519 B`, `6.40 s`, H.264/Opus, `−16.8 dB`, `exitCode: 0`).
- **Video Editor NLE live E2E**: **PASS** (`media.insert_into_timeline` JPEG `360×186` + ZeroTTS WAV `48 kHz pcm_s16le` + Vietnamese caption, [nle-media-search-e2e.mp4](verification/v1.5.2/nle-media-search-e2e.mp4) `270,234 B`, `6.00 s`, H.264/AAC, `−20.0 dB`, `exitCode: 0`).
- **CLI `--media-tools`**: **PASS** (15 `media.*` tools discovered without rebuilding).
- **Idle RAM check (`display :232`, `30 s` idle)**: `242.26 MiB` PSS (`+6.49 MiB` vs matched `v1.5.1` `235.77 MiB`, `4` procs, `exitCode: 0`).
- **Provider Matrix**: full API-key, rate-limit, commercial-use, and live-test status table lives in [UNIVERSAL_TOOL_BROKER.md](UNIVERSAL_TOOL_BROKER.md#media-search-provider-matrix).

## K. Open gates & remaining limitations

- **BLOCKED (external)**: Codex post-fix runs (`out of credits`), Claude Code (not logged in), Gemini CLI (folder trust policy), X-Kiro (paid plan required).
- **UNSUPPORTED (no broker transport yet)**: Antigravity, OpenCode, Claude Code, Gemini, X-Kiro built-in adapters.
- **UNVERIFIED / known quirks**: SearXNG and Custom Search Provider live endpoints; Wikimedia search under `cirrussearch-too-busy-error` load; RAEA `media.insert_into_composition` emitting `staticFile("<rel>")` while `compositions/main.tsx` resolves `../assets/media/<file>`; live third-party LLM inference via `custom_rpc`; STT/custom audio synthesis; PDF reading; persistent session-scoped permission grants; render/timeline broker callbacks; full adversarial prompt-injection matrix; 120-min extended soak; VRAM telemetry under Xephyr DRI3; and system-wide `sudo` DEB/RPM installation.
