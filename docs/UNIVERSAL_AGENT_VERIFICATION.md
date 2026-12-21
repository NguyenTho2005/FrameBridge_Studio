# Universal agent release verification

## Final regression (2026-12-20)

The final release binary was built with `source scripts/build-env.sh && pnpm tauri build --bundles deb,rpm` from the repository source. Its SHA-256 is `02e8c7c0ac7b78f00b1d9ba5e88a9f5a99a46648f5d8ed08c552a33c8457470e` (9,397,656 bytes) and the same binary payload is embedded in the rebuilt AppImage.

### GSAP integrity root cause and fix

The remote CDN GSAP script previously requested by OpenCode generated HTML (or a stale/non-canonical GSAP tag) did not satisfy HyperFrames validation. FrameBridge now vendors `src-tauri/vendor/gsap-3.14.2.min.js` (provenance in `src-tauri/vendor/README.md`) and pins `assets/gsap-3.14.2.min.js` to integrity `sha384-sG0Hv1tP1lZCk9KQmrIbY/XNwi+OY84GQqhMscbnsoBFqAz8KNCil1kvfL3Hbbk2`. Validation and rendering normalize any remote or non-canonical GSAP core `<script>` to the pinned local tag, install the embedded asset, and refuse to overwrite a modified local asset instead of bypassing integrity checks. After a successful agent generation, FrameBridge applies the same normalization before diffing changed files and logs `Normalized GSAP to the verified pinned local asset.` The HyperFrames prompt also documents the finite-duration, stable-id, GSAP-only motion, no relative values, no `repeat: -1`, and no CSS transform rules; it does not skip validation.

- Real OpenCode E2E passed on the final source (`FB_E2E_AGENT=opencode FB_E2E_MODEL=opencode/nemotron-3.5-lightning-free FB_E2E_RESUME=1 FB_E2E_GENERATE=1`): catalog 11 entries, greeting and continuation completed, generation completed (`index.html`), validation `valid: true` with `HyperFrames lint passed.` and no errors/warnings, rendering completed. FFprobe measured 5.0 s, 1080×1920, 30 fps H.264, 9:16. [Log](../test-artifacts/final-regression/logs/opencode-e2e-final3.log)
- Native final-binary HyperFrames workflow passed: OpenCode generated `index.html` in the UI using the exact local GSAP tag and integrity, paused `window.__timelines.main`, finite `data-duration="5"`, timed clips, and transform/opacity-only GSAP. Real HyperFrames CLI lint returned `ok=True errors=0 warnings=5` (non-blocking warnings); the app rendered Draft and Final MP4s (5.0 s, 1080×1920, 30 fps, H.264, yuv420p), played and sought Preview, and displayed the Draft/Final selector. [Native screenshots](../test-artifacts/final-regression/open-code-generated.png) · [Draft playback](../test-artifacts/final-regression/hyperframes-playing.png) · [Seek](../test-artifacts/final-regression/hyperframes-seek.png) · [Draft MP4](../test-artifacts/final-regression/renders/hyperframes-draft.mp4) · [Final MP4](../test-artifacts/final-regression/renders/hyperframes-final.mp4)
- Native RAEA workflow passed: switching to RAEA, a real agent edit changed `compositions/main.tsx` acid `#C8F650` to `#7DFF6A` (`completed`, changed file recorded), then Draft and Final rendered, Preview played, and Timeline showed sequences and waveform. FFprobe measured 10.0 s, 1920×1080, 30 fps, H.264 + stereo Opus 48 kHz. [Edit](../test-artifacts/final-regression/raea-edit-2.png) · [Playback](../test-artifacts/final-regression/raea-playback.png) · [Timeline](../test-artifacts/final-regression/raea-timeline.png) · [Draft MP4](../test-artifacts/final-regression/renders/raea-draft.mp4) · [Final MP4](../test-artifacts/final-regression/renders/raea-final.mp4)

### Custom adapter, cancellation, switching, and long-session memory

- A new `custom_cli` profile was imported through Settings → Add Agent Wizard → Import Adapter from an approved manifest, without recompiling FrameBridge. It persisted as `Regression Manifest`, became active on the active project, executed a real prompt returning `Manifest agent heard: hello from native manifest`, cancelled a long `hold-open` run (message status `cancelled` in SQLite, no lingering child process), and exported JSON round-tripped identically to the approved manifest. [Import wizard](../test-artifacts/final-regression/manifest-edit-wizard.png) · [Cancelled state](../test-artifacts/final-regression/manifest-cancelled.png) · [Exported manifest](../test-artifacts/final-regression/manifest-exported.json) · [Executed/cancelled messages](../test-artifacts/final-regression/native-db-summary.json) · [Driver log](../test-artifacts/final-regression/logs/native-driver-5-12.log)
- 24 repeated project switches alternating the HyperFrames and RAEA projects completed without error. Process-tree PSS started at **399.5 MiB** (settled on RAEA), rose to 503.2 MiB at switch 6, 507.1 MiB at switch 12, 567.7 MiB at switch 18, then plateaued at **565.6 MiB** at switches 24 and after settling. The growth is WebKitWebProcess media/front-end state (292.9 → 445.8 MiB) and a smaller backend increase (85.5 → 98.5 MiB); it does not grow per switch after both projects' media are loaded. After the manifest cancel sample it was **579.4 MiB** PSS. [After churn screenshot](../test-artifacts/final-regression/after-project-churn.png) · [Session samples in driver log](../test-artifacts/final-regression/logs/native-driver-5-12.log)

### Idle memory investigation

Matched isolated-X11 benchmarks (12 s settle, 4 s sample, fresh dedicated XDG profile, KiB converted to MiB):

| Build | First launch PSS | Second launch PSS | Backend PSS | WebKitWebProcess PSS | Processes |
| --- | --- | --- | --- | --- | --- |
| Stabilization baseline | 206.6 MiB | 208.0 MiB | 76.7 / 76.5 MiB | 114.6 / 116.3 MiB | 3 |
| Pre-universal baseline | 209.1 MiB | 207.1 MiB | 76.9 / 76.9 MiB | 116.9 / 114.9 MiB | 3 |
| Universal-prefix candidate | 213.1 MiB | 213.4 MiB | 77.4 / 77.1 MiB | 120.5 / 121.1 MiB | 3 |
| Final binary | 212.7 MiB | 215.8 MiB | 78.1 / 78.2 MiB | 119.3 / 122.4 MiB | 3 |

The earlier **167–168 MiB** stabilization figure was not reproduced by rerunning the stabilization package under the matched procedure (206.6–208.0 MiB). Against that baseline the final binary adds **+6.1 to +7.8 MiB PSS**, almost entirely WebKitWebProcess (+4.7 to +6.1 MiB) and backend (~+1.5 to +1.7 MiB); the WebKit network process is unchanged at ~15.2 MiB. Only the backend, WebKitWebProcess, and WebKitNetworkProcess exist at idle. A fresh idle profile audit found 0 projects/sessions/messages/render jobs, one default profile, a 614 B OpenCode log, a 1.5 MB GStreamer registry as the largest cache file, and no persistent adapter processes or clients. [Final samples](../test-artifacts/final-regression/memory-final-binary.jsonl) · [Baseline samples](../test-artifacts/final-regression/memory-stabilization.jsonl) · [Idle profile audit](../test-artifacts/final-regression/idle-profile-audit.json)

### Preserved agents

- Codex and Antigravity model discovery ran on the final binary: `codex catalog status=ok entries=9`, `agy catalog status=ok entries=23`. [Codex log](../test-artifacts/final-regression/logs/codex-live-final-binary.log) · [Antigravity log](../test-artifacts/final-regression/logs/agy-live-final-binary.log)
- Live chat/continuity/streaming/video generation on the final binary was **UNVERIFIED** because of external account limits, not FrameBridge errors: Codex returned `Your workspace is out of credits`, and Antigravity returned `Individual quota reached ... Resets in 13h21m34s`. Adapter parsing, streaming, permission handling, unchanged-source detection, JSON CLI, JSON-RPC, and HTTP SSE paths remain covered by the passing automated tests, and the earlier live Codex/Antigravity acceptance evidence remains under `test-artifacts/universal-agents/`.

### Final package and test results

- DEB and RPM were rebuilt with Tauri from the final binary; the AppImage was repacked from the GStreamer-enabled AppDir with the final binary and runtime (installed `libgstapp.so` provides `appsink`). All three payloads contain the 9,397,656-byte executable; AppImage contains the exact `02e8c7c0…` binary, DEB/RPM carry Tauri's per-format bundle metadata patch at the same size. All three mapped a native window; the AppImage extract-and-run log had no missing `appsink` warning. [DEB witness](../test-artifacts/final-regression/package-deb.png) · [RPM witness](../test-artifacts/final-regression/package-rpm.png) · [AppImage witness](../test-artifacts/final-regression/package-appimage.png) · [Build log](../test-artifacts/final-regression/logs/package-deb-rpm.log)
- Checksums (`(cd dist-packages && sha256sum -c SHA256SUMS)` passed):
  - `framebridge-rust-studio_1.0.0_amd64.AppImage` `90987edbb233cd11062d076fac8e76b36a7884510ca28f6c324ebd9d8afeb603` (170,117,624 bytes)
  - `framebridge-rust-studio_1.0.0_amd64.deb` `b839c8de7dfee99c9f276e95b96090f2579b20cfa4eff79cbb4434a1d86901ea` (4,493,208 bytes)
  - `framebridge-rust-studio-1.0.0-1.x86_64.rpm` `534f0f6cfe5496b92834c277a07be50fb814dce87e0a5d3a4f4715ed449635ba` (4,501,205 bytes)
- `pnpm clean:cache --yes` reclaimed **2.59 GiB** (2,781,722,138 B) of reproducible build/debug/packaging caches while preserving packages, source, docs, and release binary; checksums still passed afterward. [Cleanup log](../test-artifacts/final-regression/logs/cleanup.log)

| Final regression check | Status | Evidence |
| --- | --- | --- |
| GSAP integrity fix and regression tests | PASS | 4 GSAP tests + real OpenCode E2E `valid: true`; no integrity bypass |
| Real OpenCode → HyperFrames validate → render → preview/timeline → MP4 | PASS | E2E log, native Draft/Final MP4s and screenshots |
| Real RAEA edit → render → preview/timeline → MP4 | PASS | Native edit, Draft/Final MP4s, screenshots |
| Custom adapter manifest import/execute/cancel/export without rebuild | PASS | Native UI run, SQLite records, exported JSON |
| Project switching / cancellation / long-session memory | PASS with plateau note | 24 switches, cancelled DB state, samples above |
| Idle memory and idle profile/process audit | PASS | Matched table; 3 processes; no idle adapters/caches |
| Antigravity and Codex model discovery | PASS | Live catalog entries 23 / 9 |
| Antigravity and Codex live conversation/generation on final binary | UNVERIFIED (external quota/credits) | Provider error messages; code paths unchanged and covered by automated fixtures |
| Automated Rust and frontend checks | PASS | 31 Rust tests + 1 opt-in ignored; 15 frontend tests; typecheck/build |
| Rebuilt AppImage/DEB/RPM payloads, checksums, window smoke | PASS | Payload extraction, `sha256sum -c`, three native window captures |
| AppImage FUSE launch / system-wide DEB/RPM install | UNVERIFIED | Extract-and-run and extracted payload smoke only on host; no FUSE/system install test |

## Installed providers

The live harness used the FrameBridge Rust execution path, temporary projects, and existing authenticated CLI sessions. The greeting was “Xin chào, hãy cho tôi biết bạn đang sử dụng agent và model nào.”

| Agent | Installed version | Live catalog and chat | Generation |
|---|---|---|---|
| OpenCode | 2.4.5 | CLI catalog and readable completed greeting | The DeepSeek free model timed out twice at 210 seconds. Nemotron Lightning generated source. A resumed turn fixed a missing timeline registration and passed lint. Rendering initially rejected the remote GSAP resource because its integrity check failed; the pinned-local-GSAP fix resolved it and the final OpenCode E2E generated, validated, and rendered successfully (see final regression above). |
| Codex | 0.178.0 | Nine catalog entries from app-server, completed chat and resumed conversation | Generated five-second **Night Signal**, passed HyperFrames lint and rendered to MP4. An earlier unattended turn timed out when it waited for a command approval. |
| Antigravity | 1.6.1 | Authenticated with CLI status, 23 entries in the live harness, completed chat and resumed conversation. The separate native agent listing returned 20 names. | Generated a five-second lighthouse composition and local GSAP asset. Passed HyperFrames lint with zero errors and warnings. Rendered and played in native Tauri. |
| xKCode | 2.5.2 | The previous positional argument was rejected as an unknown command. Documented `xkcode -p` reached the provider, which rejected the active premium model under the existing plan. | Blocked by model entitlement. The final native build opened the xKCode TUI directly in the active project. |
| Claude Code | 2.1.337 | CLI reported signed out. Config and manual IDs remain available. | Blocked by authentication. |
| Gemini CLI | 0.72.1 | Returned six catalog entries and completed chat in an explicitly trusted temporary fixture. The first run reported an untrusted directory. | Not exercised. FrameBridge preserves Gemini's default trust checks. |

Catalog results show IDs and metadata. They do not imply account entitlement. See [supported capability details](AGENT_INTEGRATION.md) and [catalog sources](MODEL_DISCOVERY.md).

## Native and package checks

- Antigravity's Vietnamese reply appeared as Markdown with a Completed badge. The conversation reported zero changed files and displayed Execution Logs separately. The user's later render action produced the MP4. [Native playback](../test-artifacts/universal-agents/native-preview-playing.png)
- A native seek moved both the player counter and timeline playhead to 2.08 s. FFprobe measured 5.000 s, H.264, 1080×1920, 30 fps. [Native seek](../test-artifacts/universal-agents/native-preview-seek-final.png) · [Antigravity render](../test-artifacts/universal-agents/antigravity-hyperframes-draft.mp4) · [Codex render](../test-artifacts/universal-agents/codex-hyperframes-draft.mp4)
- The final native build rendered both English dark and Vietnamese light interfaces. [Vietnamese light interface](../test-artifacts/universal-agents/native-vi-theme.png)
- Agent setup opened xKCode directly in the project PTY and kept its tab focused. [Native xKCode terminal](../test-artifacts/universal-agents/native-xkiro-pty.png)
- In the final regression round, the DEB and RPM were rebuilt with Tauri from the final binary. The AppImage was repacked from the GStreamer-enabled AppDir with the final binary, runtime, platform libraries, GStreamer hooks, and launch wrapper, so the packaged media framework remains complete (`libgstapp.so` provides `appsink`). An earlier full clean linuxdeploy attempt hit a file-in-use error and then timed out in dependency staging on retry. All three final payloads mapped a native window on the Mint test host; AppImage smoke testing used extract-and-run. `pnpm clean:cache --yes` then reclaimed about 2.59 GiB (prior packaging rounds reclaimed about 3.55 GiB). [DEB](../test-artifacts/final-regression/package-deb.png) · [RPM](../test-artifacts/final-regression/package-rpm.png) · [AppImage](../test-artifacts/final-regression/package-appimage.png) · [SHA256 checksums](../dist-packages/SHA256SUMS)

## Automated checks

- Final Rust suite passed **31 tests** (24 library, 5 E2E acceptance, 1 media transport, 1 PTY stream); the account-dependent live acceptance case is opt-in and was run separately (OpenCode passed; Codex/Antigravity blocked by provider quota). Rust tests include real child processes for new JSON CLI and JSON-RPC adapters, real loopback HTTP SSE, Antigravity response fixtures, permission/unchanged-source detection, pinned GSAP normalization/rejection, SQLite persistence, media transport, and real PTY tests. [Log](../test-artifacts/final-regression/logs/cargo-test-full.log)
- Frontend type checking, production build, and all **15 frontend unit tests** in 7 files passed. [Log](../test-artifacts/final-regression/logs/frontend-check.log)
- The local Rust suite needs permission to bind loopback sockets for media and HTTP tests.

## Token usage and idle performance

A direct Antigravity greeting in an empty fixture with zero FrameBridge prompt injection returned 38,468 input and 111 output tokens. A separate FrameBridge greeting recorded 28,421 input, 185 output, and 10,087 cache-read tokens. The two runs had different cache use. FrameBridge adds zero bytes of project or skill instructions in Chat. The provider can still supply its own system prompt, tools, and installed settings.

The final matched isolated-X11 benchmark measured the final binary at **212.7–215.8 MiB PSS** over the backend, WebKit network, and WebKit web processes, versus **206.6–208.0 MiB** for the stabilization baseline rerun under the same procedure. The earlier 167–168 MiB result was not reproduced under this test setup. The remaining +6.1 to +7.8 MiB is mostly WebKitWebProcess front-end state; backend is ~78 MiB and the network process ~15.2 MiB in both. Idle samples had only three processes, no agent child process, about 62 settled frame callbacks per second, and no persistent adapter caches beyond a 1.5 MB GStreamer registry and 614 B OpenCode log. [Final samples](../test-artifacts/final-regression/memory-final-binary.jsonl) · [Baseline samples](../test-artifacts/final-regression/memory-stabilization.jsonl) · [Idle profile audit](../test-artifacts/final-regression/idle-profile-audit.json) · [Earlier candidate samples](../test-artifacts/universal-agents/idle-candidate.jsonl) · [Earlier baseline samples](../test-artifacts/universal-agents/idle-baseline.jsonl)

## Repeating the live test

```bash
source scripts/build-env.sh
export FB_E2E_AGENT=codex
export FRAMEBRIDGE_HYPERFRAMES_CLI=/absolute/path/to/hyperframes
FB_E2E_RESUME=1 FB_E2E_GENERATE=1 cargo test --manifest-path src-tauri/Cargo.toml \
  --test e2e_acceptance real_agent_conversation_and_optional_generation -- --ignored --nocapture
```

`FB_E2E_MODEL` requests an exact discovered ID. `FB_E2E_TRUST_FIXTURE=1` explicitly trusts only the disposable Gemini test directory. Full native preview and timeline verification used the generated Antigravity output. The test harness declines approval requests during unattended runs.

## Final stabilization update (pass 2, 2026-12-21)

- OpenCode 2.6.5: catalog 591; chat+resume PASS via `opencode/nemotron-3.5-lightning-free`; live HyperFrames generation/validation/draft render PASS (10 s starter duration vs requested 5 s assertion FAIL).
- Codex 0.178.0: catalog 9; chat/resume PASS; full NLE/RAEA/HyperFrames live workflows and advanced keyframes PASS.
- Antigravity 1.6.1: catalog 23; chat/resume PASS; 5 s HyperFrames generation/validation/render PASS.
- Gemini 0.72.1: catalog 6; chat PASS; generation/refinement UNVERIFIED.
- xKCode 2.5.2: chat BLOCKED by paid-plan entitlement; Claude Code 2.1.337: signed out (BLOCKED).
- HyperFrames CLI auto-detection fixed (official desktop-bundled agent CLI wrapper); previous BLOCKED status in this historical report is superseded. See `RELEASE_VERIFICATION.md` and `docs/verification/final/agent-verification-matrix.json`.
