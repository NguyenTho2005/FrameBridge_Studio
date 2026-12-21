# Release Verification — FrameBridge Studio `v1.3.0` (Release Candidate, stabilization pass 2)

Application ID `io.framebridge.ruststudio`, executable `framebridge-rust-studio`, existing XDG
paths unchanged. **Classification: Release Candidate** — all previously blocking in-repo paths
(HyperFrames headless CLI, multimedia pruning regressions, desktop identity) are fixed and verified,
but some external integrations remain blocked by provider accounts/entitlements (xKCode paid plan,
Claude signed out, OpenRouter-direct quota not retested) and real system-wide root installation was
not performed (no passwordless sudo authorization). Details below.

## Final artifacts (`dist-packages/`)

| Artifact | Size | SHA-256 |
| --- | ---: | --- |
| `framebridge-rust-studio_1.3.0_amd64.AppImage` | 150,813,176 B (143.83 MiB) | `bbe4247e1bea9d27de82b03ac44f865b978a7897ec29d86586408166312741be` |
| `framebridge-rust-studio_1.3.0_amd64.deb` | 5,297,662 B (5.05 MiB) | `de245b11f55e0c10f54990e0a48848cc9564780282e438ec9858d0a9fd2c75d4` |
| `framebridge-rust-studio-1.3.0-1.x86_64.rpm` | 5,330,849 B (5.08 MiB) | `ca93bfb73e5066f838be3f1fb420cd849d5305adc9a2938360ee9b638e7b9823` |

- Final Rust release binary: **11,664,376 B** (`opt-level="z"`, fat LTO, codegen 1, strip symbols,
  panic abort). AppImage extracted payload: **421,380,083 B** (401.86 MiB; 908 regular files, 64
  GStreamer plugins). DEB `Installed-Size`: **11,706 KiB**; DEB/RPM regular-file payload:
  **11,909,319 B**.
- `SHA256SUMS` / `SHA256SUMS.1.3.0` verified; rollback packages v1.0.0–v1.2.0 preserved.
- `bash scripts/verify-release.sh` **PASS**: version metadata/identity, checksums, DEB/RPM/AppImage
  `--version` = 1.3.0, plugin tool counts (29 `review.*`, 32 `studio.*`), canonical desktop entry
  in all 3 packages, no legacy desktop entry, `desktop-file-validate` clean, `appstreamcli validate
  --no-net` successful for all 3 packages.
- `python3 scripts/audit-linux-packages.py` **PASS**: no user data/credentials/private media/AI
  weights/test fixtures/build caches; no build-host RPATH/RUNPATH (AppImage uses relative
  `$ORIGIN/../lib`; Rust panic-location strings reference `~/.cargo/registry` diagnostics only);
  canonical desktop/AppStream metadata present; required codec plugins present in AppImage.

## HyperFrames headless CLI recovery — PASS

- Root cause: FrameBridge only searched `PATH`/`FRAMEBRIDGE_HYPERFRAMES_CLI`/project
  `node_modules/.bin`; the official desktop installation exposes its headless CLI wrapper at
  `~/.config/HyperFrames/agent-cli/bin/hyperframes` (v0.10.28), which was absent from desktop
  `PATH`. `/usr/bin/hyperframes` is the Electron GUI `/opt/hyperframes/HyperFrames` and remains
  untouched and distinct (`studio_gui_path`, still used only by explicit “open external studio”).
- Fix: `HyperFramesAdapter` now checks the official agent-cli wrapper path and joins that directory
  to the enriched child PATH; `--version` probe returns `0.10.28`; explicit env override and
  project-local CLI precedence preserved. Unit regression test
  `bundled_agent_cli_wrapper_is_discovered_outside_gui_launcher` PASS; production live E2E detected
  CLI automatically with no env override.
- **Live HyperFrames E2E (Codex `gpt-6.2-sol`) — PASS** (154.92 s; evidence
  `docs/verification/v1.3.0/live-hyperframes-generation-review-refinement.json`):
  1. **AI generation** (`TaskMode::Generate`, real Codex CLI): modified `index.html`, 2 s 640×360
     24 fps magenta composition with mustard rectangle/title, pinned local GSAP (`assets/gsap-3.14.2.min.js`
     integrity preserved).
  2. **Validation**: `HyperFramesAdapter::validate_project` → real `hyperframes lint` passed, 0
     errors/warnings; composition metadata 640×360, 24 fps, 2.0 s.
  3. **Draft render**: registered real artifact `srender_5032b64e…`, MP4 640×360 2.0 s H.264.
  4. **Preview**: verified through the actual FUSE-launched final AppImage with real HyperFrames
     output (`docs/verification/final/fuse-hyperframes-preview/`): preview frames rendered
     (non-black, 7.75 mean diff vs poster), seek moved UI timecode to `00:01.04`/`00:02.00`.
  5. **Actual multimodal review**: Codex received 1 contact sheet + 6 real JPEG frames via `-i`;
     description recognized “vivid magenta background, solid mustard-gold rectangle near the
     upper-left corner, bold white uppercase FRAMEBRIDGE title centered horizontally in the lower
     portion”; 2 reviewer findings recorded; `visual_review_status=multimodal_completed`.
  6. **Agent source refinement**: Codex `TaskMode::Edit` changed `index.html` `#FF00FF` → `#D651D6`;
     unified diff captured; HyperFrames lint validation passed after edit; draft re-render produced
     a new artifact.
  7. **Verification**: mean HSV saturation **0.9553 → 0.7061**; targeted findings
     `rendered_saturation` + reviewer finding resolved (`remainingKeys=[]`), `objectiveVerified=true`,
     status `accepted`.
  8. **Before/after comparison**: real frame comparison at 1.0 s → mean absolute pixel diff
     **37.258/255**, max channel diff 107, **91.8%** changed pixels; before/after JPEGs saved.
  9. **Final MP4 export**: 2.0 s, 640×360, 24 fps, H.264, 10,223 B; saved as evidence.
  10. **Revert**: restored the generated pre-refinement source byte-identically.
- Packaged AppImage binary independently ran `--studio-exec studio.get_engine_capabilities` (cliPath
  agent-cli wrapper, version 0.10.28), `studio.validate_composition` (lint passed), and
  `studio.request_draft_render` (real MP4 produced) with no env override.

## Multimedia capability regression audit — PASS after restoring required codecs

Original full-bundle baseline (`framebridge-rust-studio_1.2.0_amd64.AppImage`, 275 GStreamer
plugins) vs final optimized AppImage driven natively in Xephyr with isolated profiles; all tests use
the real application preview/audio UI (pixel-verified decoded frames, live PulseAudio/PipeWire sink
streams, native inline `<audio>` progress, native seek).

- **Regression found and fixed**: first optimization removed `libgstlibav`/libav closure + `aom` +
  `de265`; HEVC, AV1 and ProRes previews became black in the optimized native AppImage while the
  original played them. Restored `libgstde265.so`, `libgstaom.so`, `libgstlibav.so` + full ELF
  closure, and `libgstdebugutilsbad.so` (`fakevideosink` used by WebKit audio-only preview);
  AppImage grew 90 MB → 150.8 MB (still 12% smaller than full 171 MB baseline) and all features work.
- **Final native matrix — PASS** (`docs/verification/final/multimedia-native-report.json`):
  - 13/13 video format/container fixtures decoded frames AND played audio: H.264/AAC MP4,
    HEVC/AAC MP4, AV1/AAC MP4, VP8/Opus WebM, VP9/Opus WebM, H.264/AAC MOV, ProRes MOV, H.264/AAC
    MKV, H.264/Opus MKV, H.264/MP3 MP4, H.264/FLAC MKV, H.264/PCM MOV, H.264/Vorbis MKV.
  - Real HyperFrames-rendered MP4 preview decoded frames in native app.
  - 5/5 audio-only inline fixtures: MP3, WAV, FLAC, M4A/AAC, OGG/Vorbis — progress advanced and
    PulseAudio stream created; no UI codec errors; zero missing-plugin warnings.
  - Native preview seek: frame changed (mean diff 18.36) and transport time advanced to `00:01.05`.
- **Media pipeline backend (real FFmpeg, final source)** — PASS
  (`docs/verification/final/media-pipeline-regression.log`): media import/probe (h264/aac metadata
  1.5 s 640×360), thumbnail JPEG cache, 240-peak waveform cache, H.264 proxy + reverse proxy,
  frame extraction JPEG, MP4 export with H.264/AAC + Vietnamese text (136,240 B), capability probe
  (containers mp4/mov/webm/mkv/gif/mp3/wav/aac/opus/flac/png_seq/jpg_seq, encoders libx264,
  h264_nvenc verified, libx265, hevc_nvenc verified, libvpx-vp9, libsvtav1, prores_ks; VAAPI/AV1
  NVENC not runtime-verified on host), **real NVENC hardware export completed** (h264_nvenc,
  217,659 B).
- **Screen/webcam/microphone recording: UNSUPPORTED** — not implemented as features; capability
  probe only lists devices/sources/screen availability.

## Desktop integration metadata — PASS

- Tauri 2.13.1 names desktop entries after `productName` (`FrameBridge Studio.desktop`, with space,
  mismatching AppStream launchable `io.framebridge.ruststudio.desktop`). Fix: post-bundle
  `scripts/finalize-linux-packages.py` (DEB/RPM) and `scripts/optimize-appimage.py` (AppImage)
  install canonical `/usr/share/applications/io.framebridge.ruststudio.desktop` and remove the
  legacy entry; AppImage also ships AppStream metainfo. Package/product/binary/application IDs and
  package name `frame-bridge-studio` are unchanged.
- Desktop entry normalized: `Name=FrameBridge Studio`, `Exec=framebridge-rust-studio %U`,
  `Icon=framebridge-rust-studio`, `StartupWMClass=framebridge-rust-studio`,
  `Categories=AudioVideo;Video;` (duplicate main-category hint removed).
- Validation: `desktop-file-validate` clean (all 3 packages); `appstreamcli validate --no-net`
  successful (one info `developer-info-missing`); canonical desktop present + legacy absent in all
  3 packages (`docs/verification/final/package-audit.json`).
- Launcher behavior: `gtk-launch io.framebridge.ruststudio` in isolated Xephyr with extracted DEB
  and RPM `usr/share` + `usr/bin` launched the real binary, mapped the native window and logged
  `FrameBridge Studio initialized` (`docs/verification/final/desktop-launcher/`).
- Upgrade compatibility: isolated-root dpkg and rpm install of v1.2.0 followed by upgrade to final
  v1.3.0 removed `FrameBridge Studio.desktop`, installed `io.framebridge.ruststudio.desktop`, and
  kept package name/version/executable (`docs/verification/final/isolated-upgrade-test.log`).

## Live agent retesting — matrix

Full machine-readable matrix: `docs/verification/final/agent-verification-matrix.json`; raw logs:
`docs/verification/final/agent-verification/`. No authentication/quota restrictions were bypassed.

| Agent | Auth / catalog | Chat+resume | Skill loading | HyperFrames gen/refine | RAEA gen/refine | NLE edit / advanced | Multimodal review | Auto self-refine | Status |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Codex CLI 0.178.0 | ChatGPT authenticated; 9 models | PASS / PASS | PASS | **PASS / PASS** | gen UNVERIFIED / **PASS** | **PASS / PASS** | **PASS** | **PASS** | Verified primary live agent (NLE 16.28 s, RAEA 142.16 s, HF 154.92 s, onboarding 22.17 s, advanced 36.83 s) |
| OpenCode 2.6.5 | provider auth; 591 models | PASS / PASS | PASS | **PASS with issue** / UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | Chat/resume + HF generation valid lint + draft MP4 PASS; requested 5 s but agent produced 10 s (starter duration) → test duration assertion FAIL; refinement not repeated |
| Antigravity (`agy`) 1.6.1 | Google OAuth signed in; 23 models | PASS / PASS | PASS | **PASS** / UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | Generated 5.0 s 1080×1920 H.264, lint valid, draft rendered |
| Gemini CLI 0.72.1 | API-key settings; 6 models | PASS / UNVERIFIED | — | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | Chat verified; resume/generation not exercised |
| xKCode 2.5.2 | provider config; catalog unsupported | **BLOCKED** | — | BLOCKED | BLOCKED | UNVERIFIED | UNVERIFIED | UNVERIFIED | Provider entitlement error: premium model requires paid plan/deposit |
| Claude Code 2.1.337 | **signed out** (`loggedIn=false`) | BLOCKED | — | BLOCKED | BLOCKED | UNVERIFIED | UNVERIFIED | UNVERIFIED | Auth blocked; config-only model IDs |
| OpenRouter direct | quota/401/402 history | UNVERIFIED | — | — | — | — | — | — | Not retested to avoid bypassing provider quotas; OpenCode verified through its configured model |

Skill loading: `discover_skills` + `build_skill_prompt_context` injected the installed HyperFrames
skill into the live OpenCode and Antigravity generation tests; tests verify engine-aware routing
and GSAP integrity normalization. NLE timeline editing and advanced natural-language keyframes
verified live with Codex. xKCode provider error and Claude signed-out state are external-account
blockers, reported honestly; they do not indicate FrameBridge adapter failures.

## Automated tests

- Rust default suite **91 passed / 0 failed / 7 ignored** (`docs/verification/final/rust-test-default.log`):
  61 lib (incl. new HyperFrames wrapper detection test), 1 main, 5 e2e_acceptance, 1
  media_pipeline_regression (new), 1 media_transport, 11 nle_advanced_contract, 3
  nle_agent_onboarding, 1 nle_e2e_acceptance, 6 nle_release_e2e, 1 pty_stream. Ignored: 3 live
  review tests (all 3 run separately PASS) + 4 historical live agent tests.
- Live `live_review_e2e -- --ignored`: NLE **PASS** 16.28 s; RAEA **PASS** 142.16 s; HyperFrames
  **PASS** 154.92 s. Live NLE onboarding edit/rollback **PASS** (Codex 22.17 s). Live advanced
  natural-language keyframes **PASS** (Codex 36.83 s). Live agent chat tests: Codex 8.89 s,
  OpenCode 6.55 s, Antigravity 30.22 s, Gemini 6.07 s PASS; xKCode 3.39 s FAIL (paid-plan
  entitlement); OpenCode generation app pipeline PASS but 10 s vs 5 s assertion FAIL.
- Frontend: **13 files / 29 tests passed**, `pnpm typecheck` PASS, `pnpm build` PASS; production
  bundle unchanged (1,007,109 B raw / 276,968 B gzip).

## Packaging, FUSE, performance & soak

- All 3 final packages independently passed native Xephyr review-panel smoke (`studio project,
  Studio AI Review panel, Dashboard, Script Studio, NLE lazy init + AI Review, EN/VI switch, clean
  exit, no panic`): `docs/verification/final/native-{deb,rpm,appimage}/` (7 screenshots each;
  mapped 109/109/373 ms).
- **AppImage direct FUSE launch** (no `APPIMAGE_EXTRACT_AND_RUN`): mapped 272 ms, HyperFrames
  preview playback/seek and clean exit PASS; packaged `--studio-exec` HyperFrames validation/render
  PASS (`docs/verification/final/fuse-hyperframes-preview/`). Extract-and-run also verified.
- System-wide apt/dnf install with root was **not performed** (no passwordless sudo); isolated-root
  install/upgrade tested for DEB and RPM instead (clearly distinguished; not equivalent to full
  system dependency resolution).
- Matched idle performance (final DEB vs v1.2.0 DEB, Xephyr 1600×1000×24, fresh XDG; raw JSON
  `docs/verification/final/performance-final.json`): mapped 110/113 ms (v1.3) vs 111/110 ms
  (v1.2); backend setup 158/176 ms vs 155/138 ms; total PSS **216.81/216.91 MiB** vs
  218.88/216.29 MiB (no regression); rAF 62.5 fps, p95 17 ms, 1 dropped/90; NLE uninitialized and
  no `nle.db` at idle. Final AppImage FUSE: mapped 271/271 ms, 250.55/254.32 MiB PSS, 3 processes;
  extract-run: 374/328 ms mapped, 257.59/254.02 MiB PSS, 4 processes.
- Active workspace PSS (final DEB): Video Studio 374.54 MiB, + AI Review 383.15; Script Studio
  309.51; Video Editor 326.81, + Review 315.86; Dashboard 316.10; clean exit 0
  (`docs/verification/final/workspace-pss-final.json`; values vary with WebKit renderer cache).
- Long-session practical soak: see `docs/verification/final/long-session-soak.json` and
  `PERFORMANCE_BENCHMARKS.md` (repeated tab/workspace switching; no crash/panic/early exit; 2-hour
  soak and GPU utilization remain UNVERIFIED).

## Remaining blockers / unverified / unsupported

- **BLOCKED:** xKCode provider paid-plan entitlement; Claude Code signed out; OpenRouter-direct
  provider quota not retested (OpenCode overall verified via its configured free model).
- **UNVERIFIED:** Antigravity HyperFrames refinement/multimodal/RAEA/NLE; OpenCode refinement /
  NLE / RAEA / advanced editing / multimodal; Gemini resume/generation/refinement; 2-hour mixed
  soak; GPU utilization measurement; preview/4K long-project seek latency; system-wide root
  package installation with dependency resolution; direct OpenRouter endpoint calls.
- **UNSUPPORTED:** screen recording, webcam recording, microphone recording (not implemented;
  only capability probing exists); automatic post-generation continuation in ordinary chat
  (explicit Improve/Auto-Refine actions exist).
- **Release Candidate**: these external-account/host-authorization limits remain; do not claim
  stable production readiness until they are resolved or explicitly accepted.
