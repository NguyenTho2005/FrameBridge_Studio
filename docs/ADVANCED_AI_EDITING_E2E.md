# Advanced AI editing E2E

**Release gate FAIL.** The development build has partial advanced editing coverage. The mandatory 60-second Vietnamese master scenario, its five-system follow-up, and full manual/AI consistency remain unverified. Release bundles and cache cleanup are gated on those results.

| Scenario | Evidence | Status |
| --- | --- | --- |
| Natural-language scale, position, rotation, and opacity animation | Codex and Gemini created real keyframes through validated structured plans. The fixture checked timestamps and values. | PASS for the timeline |
| Targeted keyframe follow-up and rollback | Codex and Gemini moved the final scale keyframe to 5 seconds, set the final rotation to −10°, and left the semantic timelines otherwise identical. Both follow-ups produced six-second H.264 MP4s. Decoded color samples confirmed the opening fade on both exports. Checkpoint restore returned each timeline to its first edit. | PASS |
| Custom Bézier animation | FFmpeg MP4 sampling checked position, animated scale, rotation, and opacity. Native preview seek checked title motion separately. Graph editing and matching preview and export frames for the same source remain unverified. | PASS for sampled export |
| Speed curve | Rust and JavaScript exact integration. Five sample points in the muted-video export matched source-frame index within three frames. | PASS for forward video; audio retiming unsupported |
| Masks and effect stacks | Shared typed timeline mutations for create/update/remove mask and effect instance updates, reordering, disabling, and removal. FFmpeg mask alpha sampled before encode. | PASS for these contracts |
| Audio pan and fades | Decoded 48 kHz stereo samples verified a 2:1 pan gain ratio and the expected half-gain points within the one- and two-second fades. | PASS for the fixture |
| Full transition, grade, dynamics, ducking, typography, and template workflows | Existing basic transaction and render integration covers a subset. Full professional parity remains open. | UNVERIFIED |
| Custom agent | Existing disposable CLI/HTTP/JSON-RPC/MCP fixtures passed. | PASS for protocol fixtures |
| Tracking, auto transcription, voiceover, upscale, background removal | Tool handlers are absent. Installed-provider probing alone cannot execute the workflow. | BLOCKED |
| Master, follow-up, and manual/AI mixed editing | Needs missing operations and an interactive native E2E run through export. | UNVERIFIED |

The live clients used separate CLI invocations with a fresh snapshot of the same project for the follow-up. They used structured JSON plans and default model selection. Both traces contain the generated prompts, the model-generated transaction operations, validation results, and timelines before and after. Raw CLI output is excluded to limit collection of private provider data. [Codex trace](verification/advanced-ai-editing/live-keyframes-codex.json), [Gemini trace](verification/advanced-ai-editing/live-keyframes-gemini.json), [Codex MP4](verification/advanced-ai-editing/live-keyframes-codex.mp4), [Gemini MP4](verification/advanced-ai-editing/live-keyframes-gemini.mp4), [decoded pixel samples](verification/advanced-ai-editing/live-export-pixel-samples.json)

The new exports use original deterministic synthetic media. The transform fixture is six seconds at 320×180/24 fps and uses a red rectangle on the project background. The speed fixture is four seconds at 320×180/24 fps and encodes the source frame number as luma. The mask test samples raw alpha of two intersecting normalized shapes. Each fixture is generated with FFmpeg in an isolated temporary project. [Transform export](verification/advanced-ai-editing/bezier-position.mp4), [speed-curve export](verification/advanced-ai-editing/speed-curve.mp4)

See the [operation inventory](verification/advanced-ai-editing/editor-tool-coverage.json), [keyframe and speed results](KEYFRAME_AND_SPEED_CURVE_VERIFICATION.md), [mask and effect results](MASKING_AND_EFFECTS_VERIFICATION.md), [preview parity limits](PREVIEW_RENDER_PARITY.md), and [agent compatibility](ADVANCED_AGENT_COMPATIBILITY.md).


## Native workspace and regression

A current Tauri development executable ran in WebKitGTK with a private XDG profile and its own Vite server. The NLE database was absent before opening the editor. Opening the editor created its separate database and displayed the workspace. Window mapping took 115 ms and process-tree PSS was 278.33 MiB before opening and 301.97 MiB after opening. This is an idle desktop sample. It does not establish 1080p or 4K interactive performance. [Desktop measurements](verification/advanced-ai-editing/native-desktop-result.json), [Video Editor](verification/advanced-ai-editing/native-video-editor.png), [Script Studio](verification/advanced-ai-editing/native-script-studio.png)

The full regression run passed 76 Rust tests, with four opt-in live tests ignored by the default command. The frontend passed 26 Vitest tests and its production build. Codex and Gemini passed the separately invoked live test. The existing Rust suites exercise project persistence, engines, rendering and cancellation, host discovery, PTY, custom adapters, workspace storage, and skill routing. The package-level HyperFrames/RAEA live production workflows, Mech Pixel workflow, and complete Script Studio generation, rewrite, and production-package workflow were not replayed. The desktop launch used the development executable. No final AppImage, DEB, RPM, or checksum manifest was produced for these changes.

The controlled native preview harness applied a CLI transaction to a separate project and sampled a keyframed title before and after seeking. Its movement was 264.04 px with a 264 px reference and an 8 px tolerance. [Native preview measurements](verification/advanced-ai-editing/native-animation-result.json)
