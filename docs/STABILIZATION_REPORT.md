# FrameBridge Studio functional stabilization

Testing ran against the native Linux Tauri/WebKitGTK application in isolated XDG directories on X11. The desktop workflow used the normal project dialog, composer, model and skill menus, render buttons, Preview, timeline and integrated terminal. The production frontend was embedded in the native acceptance binary. Empty-window performance was measured separately on an optimized release build.

## Root causes and fixes

- **HyperFrames discovery and invocation.** The installed `/usr/bin/hyperframes` points to the standalone desktop application. Discovery now continues past the launcher, recognizes a separately installed headless CLI, and supports the explicit `FRAMEBRIDGE_HYPERFRAMES_CLI` path. Rendering passes the project directory to the CLI and selects an alternate HTML entry through its supported composition option. [HyperFrames CLI documentation](https://github.com/heygen-com/hyperframes/blob/main/docs/packages/cli.mdx)
- **OpenCode.** The installed version rejects `run --dir`. The adapter now invokes it with the canonical project directory as the process working directory and `PWD`. Provider errors appear in the conversation. Quick probes drain both output streams while the process runs so a large model list cannot fill a pipe and stall discovery. The first configured model returned `provider.no-route`. The discovered `opencode/deepseek-v4.1-flash-free` model ran successfully.
- **Linux playback.** The original native WebKitGTK session rejected the custom scheme in the media pipeline even though the host could decode the H.264/AAC file. Rust now serves video and audio through a token-protected loopback listener with canonical path checks, MIME types, HEAD and byte ranges. The original bytes go to the native decoder. [WebKitGTK custom media schemes](https://bugs.webkit.org/show_bug.cgi?id=301092)
- **AppImage media plugins.** The prior AppImage contained the GStreamer core and app library and omitted the loadable `appsink` plugin. The build now requests the Tauri-bundled media framework. A packaged playback test is required to confirm the resulting runtime. [Tauri Linux bundle configuration](https://tauri.app/reference/config/)
- **Render lifecycle.** A render returns its real cancellable job ID immediately. FrameBridge stages each output, requires a video stream and positive duration from FFprobe, and publishes it under a distinct pathname only after the engine exits successfully. Engine error output remains visible. A stale draft cannot make a subsequent empty render pass.
- **Timeline and terminal.** HyperFrames timing recognizes attributes spanning multiple lines and uses declared track indexes. RAEA can read numeric composition constants and runtime dimensions. Ruler dragging uses pointer capture, and the terminal shows the active tab’s working directory and can expand for larger terminal interfaces.

## HyperFrames evidence

The first OpenCode attempt failed on the unsupported flag. A second attempt exposed the unavailable configured model. After switching to the discovered free model, the full original prompt streamed and the agent authored `index.html`, three scene HTML files, audio synthesis code and the original WAV. The initial agent wrapper reached its existing 300-second timeout after producing those files. Both browser-based engine checks report `ok: true`. FrameBridge then rendered a real draft directly from those files.

The revision prompt completed in the same project. OpenCode modified the four existing HTML files and the audio asset remained outside the changed-file list. FrameBridge’s **Export Final** action rendered a separate, revised output and automatically loaded it. FFprobe reported **10.000 seconds, 1920×1080, 30 FPS, H.264 and stereo AAC at 48 kHz** for both files. Native playback showed the lavender revision, and the audio server reported a live, unmuted stereo stream.

- [Original native draft playback](../test-artifacts/stabilization/36-hyperframes-native-playing.png)
- [Native seek into the second scene](../test-artifacts/stabilization/37-hyperframes-seek-forward.png)
- [Revised native final playback](../test-artifacts/stabilization/61-hyperframes-revised-native-playing.png)
- [Draft MP4](../test-artifacts/stabilization/hyperframes/agent-generated-draft.mp4)
- [Revised final MP4](../test-artifacts/stabilization/hyperframes/agent-revised-final.mp4)
- [FFprobe metadata](../test-artifacts/stabilization/hyperframes/final-ffprobe.json)
- [Agent logs and generated file list](../test-artifacts/stabilization/hyperframes/agent-log-selected.txt)
- [Native render job records](../test-artifacts/stabilization/hyperframes/native-render-jobs.json)
- [Audio playback evidence](../test-artifacts/stabilization/hyperframes/audio-sink-selected.txt)

## Performance and regression

On the isolated X11 run, the optimized build used **167.1–167.5 MiB PSS** and **465.3–465.5 MiB summed RSS** in an empty studio. (The later matched benchmark did not reproduce that 167–168 MiB figure; see the final regression follow-up and the universal verification report.) A warm launch mapped after **73 ms** and logged **163 ms** of backend setup. The two timestamps measure different stages. Settled frame callbacks measured **61.9–62.2 FPS** with **17 ms p95** intervals. The four-second idle samples recorded **0.0%** process-tree CPU at sampling precision. These are desktop samples from this release candidate, with no machine cache flush between launch measurements.

During two agents running concurrently with a debug Tauri build, the application process tree used **404.2 MiB PSS**. External descendants added **116.5 MiB PSS**. This mixed active case is not directly comparable to the earlier **266.3 MiB** active baseline. A separate optimized sample with the revised video loaded measured 348.6 MiB PSS and 0.0% CPU while paused. Interaction frame times and matched playback samples are still needed to quantify the cost of playback.

- [Empty release benchmarks](../test-artifacts/stabilization/empty-release-benchmark.jsonl)
- [Concurrent debug workload process tree](../test-artifacts/stabilization/native-process-memory.txt)
- [PTY resize at 1280×720](../test-artifacts/stabilization/88-terminal-cols-after-window-resize.png)

The stabilization suite passed 13 frontend tests and 22 Rust tests, including real loopback byte ranges, FFmpeg media and waveform probing, a real PTY stream, early render cancellation, stale render rejection, and SQLite restart recovery. The final regression suite later passed 15 frontend tests and 31 Rust tests (see the final regression follow-up). The automated agent fixtures test failure paths separately from the native provider runs.

## RAEA evidence

OpenCode authored the RAEA composition, three motion sequences and the original score. A first pass returned a timeout after source changes. The selected RAEA skill was applied during the follow-up. RAEA’s full-render readability gate refused small labels that its sampled check did not flag as blocking. FrameBridge withheld those rejected renders. Two targeted agent corrections removed the undersized labels, and the actual native **Render Draft** and **Export Final** actions both succeeded. Supplemental CLI diagnostics were written outside the project and excluded from the acceptance outputs.

FFprobe verified both successful files as **10.000 seconds, 1920×1080, 30 FPS, H.264 and stereo Opus at 48 kHz**. Native playback advanced in Preview, with an active audio stream, waveform and timeline seek. Optional RAEA scene recognition and transcript checks reported waiting for services unavailable in this Linux environment.

- [Native RAEA draft playback and waveform](../test-artifacts/stabilization/108-raea-native-play.png)
- [Native RAEA timeline seek](../test-artifacts/stabilization/109-raea-native-timeline-seek.png)
- [Native RAEA final playback](../test-artifacts/stabilization/117-raea-final-playing.png)
- [Final RAEA MP4](../test-artifacts/stabilization/raea/agent-generated-final.mp4)
- [Final RAEA FFprobe metadata](../test-artifacts/stabilization/raea/final-ffprobe.json)
- [RAEA agent logs](../test-artifacts/stabilization/raea/agent-log-selected.txt)
- [RAEA engine validation](../test-artifacts/stabilization/raea/native-render-validation.json)
- [Native RAEA render jobs](../test-artifacts/stabilization/raea/native-render-jobs.json)

## Final regression follow-up (2026-12-20)

The OpenCode HyperFrames render failure was traced to a remote CDN GSAP reference whose integrity did not match the verified pinned distribution. FrameBridge now vendors `src-tauri/vendor/gsap-3.14.2.min.js` (documented in `src-tauri/vendor/README.md`) and pins `assets/gsap-3.14.2.min.js` to `sha384-sG0Hv1tP1lZCk9KQmrIbY/XNwi+OY84GQqhMscbnsoBFqAz8KNCil1kvfL3Hbbk2`. Validation and rendering normalize remote, stale, or non-canonical GSAP core script tags to the pinned local tag, refuse to overwrite a modified local asset, and keep verification enabled. Post-agent normalization runs before changed-file diffing (`Normalized GSAP to the verified pinned local asset.`) and the generation prompt documents the HyperFrames lint rules without bypassing them.

On the rebuilt final binary (`sha256 02e8c7c0ac7b78f00b1d9ba5e88a9f5a99a46648f5d8ed08c552a33c8457470e`), real workflows passed:

- **OpenCode E2E:** greeting and continuation completed, Nemotron generated `index.html`, HyperFrames validation returned `valid: true` with no errors or warnings, and rendering completed. FFprobe measured 5.0 s, 1080×1920, 30 fps, H.264. [Log](../test-artifacts/final-regression/logs/opencode-e2e-final3.log)
- **Native HyperFrames UI:** OpenCode generated the pinned local GSAP composition, real HyperFrames CLI lint returned `ok=True errors=0 warnings=5`, Draft and Final rendered (5.0 s, 1080×1920, 30 fps, H.264), and Preview playback/seek and the Draft/Final selector worked. [Screenshots](../test-artifacts/final-regression/open-code-generated.png) · [Draft MP4](../test-artifacts/final-regression/renders/hyperframes-draft.mp4) · [Final MP4](../test-artifacts/final-regression/renders/hyperframes-final.mp4)
- **Native RAEA UI:** a real edit changed `compositions/main.tsx` acid `#C8F650` → `#7DFF6A`, both Draft and Final rendered, and Preview playback and Timeline worked. FFprobe measured 10.0 s, 1920×1080, 30 fps, H.264 + stereo Opus 48 kHz. [Edit](../test-artifacts/final-regression/raea-edit-2.png) · [Playback](../test-artifacts/final-regression/raea-playback.png) · [Timeline](../test-artifacts/final-regression/raea-timeline.png) · [Final MP4](../test-artifacts/final-regression/renders/raea-final.mp4)
- **Custom adapter:** a manifest imported through the Add Agent Wizard without rebuilding became the active `custom_cli` profile, answered `hello from native manifest`, cancelled `hold-open` with SQLite status `cancelled` and no leftover child process, and exported JSON that matched the approved manifest. [Export](../test-artifacts/final-regression/manifest-exported.json) · [Cancelled screenshot](../test-artifacts/final-regression/manifest-cancelled.png)
- **Project switching and long-session memory:** 24 switches between the two projects plateaued at **565.6 MiB PSS** after both projects' media were loaded (399.5 MiB at start, 503.2 at switch 6, 507.1 at switch 12, 567.7 at switch 18, 565.6 settled); the growth is WebKitWebProcess media/front-end state plus a smaller backend rise, not per-switch growth. Post-cancel sample was 579.4 MiB. [Driver log](../test-artifacts/final-regression/logs/native-driver-5-12.log) · [UI state](../test-artifacts/final-regression/after-project-churn.png)
- **Idle memory:** matched benchmarks measured the final binary at **212.7–215.8 MiB PSS** versus **206.6–208.0 MiB** for the stabilization baseline under the same procedure. The earlier 167–168 MiB number was not reproduced by rerunning that baseline; the ~+6–8 MiB delta is mostly WebKitWebProcess plus ~1.5 MiB backend. Only three idle processes exist, and the fresh profile held 0 projects/sessions/messages, one default profile, a 614 B OpenCode log, a 1.5 MB GStreamer registry, and no persistent adapter processes or clients. [Final samples](../test-artifacts/final-regression/memory-final-binary.jsonl) · [Audit](../test-artifacts/final-regression/idle-profile-audit.json)
- **Preserved agents:** Codex and Antigravity model discovery succeeded (`entries=9` and `entries=23`); live chat/generation re-runs were blocked by external quota/credits (`UNVERIFIED`, not a FrameBridge error), while adapter parsing, streaming, permission handling, and cancellation contracts remain covered by passing automated tests and the earlier live evidence under `test-artifacts/universal-agents/`.
- **Automated checks:** Rust passed 24 library + 5 E2E + media transport + PTY tests (31 passing, 1 opt-in ignored); frontend typecheck/build and 15 unit tests in 7 files passed. [Rust log](../test-artifacts/final-regression/logs/cargo-test-full.log) · [Frontend log](../test-artifacts/final-regression/logs/frontend-check.log)
- **Packages:** DEB and RPM were rebuilt with Tauri; the AppImage was repacked with the final binary from the GStreamer-enabled AppDir and runtime. All three payloads contain the 9,397,656-byte executable, all mapped a native window, and the AppImage extract-and-run log no longer reported a missing `appsink`. `(cd dist-packages && sha256sum -c SHA256SUMS)` passed. Cleanup reclaimed **2.59 GiB** of reproducible caches while preserving packages and source. [DEB witness](../test-artifacts/final-regression/package-deb.png) · [RPM witness](../test-artifacts/final-regression/package-rpm.png) · [AppImage witness](../test-artifacts/final-regression/package-appimage.png) · [Checksums](../dist-packages/SHA256SUMS) · [Cleanup log](../test-artifacts/final-regression/logs/cleanup.log)

## Acceptance status

| Check | Status | Evidence and limits |
| --- | --- | --- |
| HyperFrames E2E | PASS | Real desktop prompt, generated code and audio, browser validation, draft and revised final export after recovery from the initial timeout. Final regression also passed real OpenCode E2E and native UI generation with pinned local GSAP, HyperFrames validation, Draft/Final render and Preview/Timeline checks. |
| RAEA E2E | PASS | Real desktop prompts, selected skill, generated code and audio, recovered from the engine’s readability refusal, then rendered, played and exported in FrameBridge. Final regression re-ran a real edit, Draft/Final render, Preview playback and Timeline on the final binary. |
| Custom adapter manifest flow | PASS | Approved manifest imported via UI without rebuild, completed chat, cancelled long run with no lingering child, exported JSON round-trip matched. |
| Mech Pixel | UNVERIFIED | Detected and selected with HyperFrames, and included in the skill context for a workflow that rendered. The resulting source does not independently demonstrate specifically Mech Pixel-authored motion. |
| Real agent generation and dynamic model selection | PASS | OpenCode discovered and invoked a real provider/model and passed real generation/validation/rendering on the final binary; custom manifest CLI was exercised via native UI. The configured unavailable model and its provider error were reproduced. Codex/Antigravity live chat/generation reruns on the final binary were blocked by provider quota/credits (`UNVERIFIED`), while their model discovery passed and earlier live evidence is retained. |
| Video and audio playback | PASS | Native WebKitGTK playback, advancing image and active unmuted audio for both engines. |
| Timeline synchronization | PASS | Playing and paused previews tracked the ruler. Forward and reverse seeks displayed distinct expected scenes. RAEA showed an actual decoded waveform. |
| Revision and final MP4 export | PASS | In-place revisions preserved source project context and produced distinct verified outputs. |
| Interactive terminal | PASS | Native OpenCode TUI, two shell tabs, actual project working directory, PTY resizing, collapse retention, Ctrl+C and a real terminal-based source edit. Native permission prompts and agent model switching inside the TUI were not verified. |
| AppImage | PASS | Launched via the AppImage runtime’s extract-and-run mode, played the generated file with audio, and detected both CLI engines. FUSE launch was not tested. |
| DEB and RPM | PASS | Extracted package binaries launched natively and played with audio. Both CLI engines were visible in diagnostics. System-wide installation and Fedora-specific testing were not performed. |
| Performance | PASS for empty-launch sample | 73 ms warm map, 163 ms backend setup and about 62 settled frame callbacks per second. Rendering and interaction frame times were not instrumented. |
| Active memory | FAIL against the 300 MiB target on this project | The release build with revised 1080p media loaded measured 348.6 MiB PSS, with 263.4 MiB attributed to WebKit’s web process. This is a single paused-media sample. |
| Long-run leak and failure matrix | PASS for targeted final matrix; exhaustive matrix UNVERIFIED | 24 project switches plateaued at ~565.6 MiB PSS after both projects' media loaded; manifest cancellation left no child and DB status `cancelled`. Exhaustive native testing of missing codecs, other timeouts, authentication failures and abruptly killed subprocess trees remains pending. Automated cases cover cancellation, permission denied, unchanged source and crash recovery. |

- [Forward seek in the optimized release](../test-artifacts/stabilization/102-release-forward-seek.png)
- [Backward seek in the optimized release](../test-artifacts/stabilization/103-release-backward-seek.png)
- [Expanded native OpenCode TUI](../test-artifacts/stabilization/121-terminal-expanded-actual-tui.png)
- [Terminal-based composition edit](../test-artifacts/stabilization/124-terminal-agent-source-modification.png)
- [Active release memory sample](../test-artifacts/stabilization/active-release-process-memory.txt)

## Linux packages

The final rebuilt AppImage is **162.24 MiB** (170,117,624 bytes, `sha256 90987edbb233cd11062d076fac8e76b36a7884510ca28f6c324ebd9d8afeb603`). Media bundling includes the plugin scanner, `appsink` (`libgstapp.so`) and the libav decoder plugin. DEB and RPM are **4.29 MiB** each (4,493,208 and 4,501,205 bytes) and use the host media framework. The final universal packages contain the 9,397,656-byte executable (AppImage payload `sha256 02e8c7c0ac7b78f00b1d9ba5e88a9f5a99a46648f5d8ed08c552a33c8457470e`; DEB/RPM carry Tauri's per-format metadata patch at the same size). The earlier universal AppImage measured 81.6 MiB and its extracted log reported a missing `appsink`; the final repack resolves that omission.

- [AppImage](../dist-packages/framebridge-rust-studio_1.0.0_amd64.AppImage)
- [DEB](../dist-packages/framebridge-rust-studio_1.0.0_amd64.deb)
- [RPM](../dist-packages/framebridge-rust-studio-1.0.0-1.x86_64.rpm)
- [SHA-256 checksums](../dist-packages/SHA256SUMS)
- [AppImage native playback](../test-artifacts/stabilization/package-verification/appimage-native-preview-advanced.png)
- [AppImage native engine discovery](../test-artifacts/stabilization/package-verification/appimage-native-engine-settings.png)
- [AppImage media payload audit](../test-artifacts/stabilization/package-verification/appimage-media-payload.txt)

The dry-run and cleanup commands are `pnpm clean:cache --dry-run` and `pnpm clean:cache --yes`. The final regression cleanup reclaimed **2.59 GiB** (2,781,722,138 B) of debug and packaging intermediates while preserving the release binary, packages, source, docs, and lockfiles; published packages passed checksum verification again afterward. Earlier stabilization cleanup reclaimed about 4.36 GiB. The stabilization packages are retained in `dist-packages/stabilization/` alongside the final universal packages in `dist-packages/`.

- [Native light mode and Vietnamese labels](../test-artifacts/stabilization/127-native-theme-language-check.png)
- [Cleanup output](../test-artifacts/stabilization/cleanup.log)
