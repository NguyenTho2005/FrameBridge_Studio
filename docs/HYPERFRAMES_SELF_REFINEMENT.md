# HyperFrames Self-Refinement Verification (`v1.3.0` final stabilization)

## Status: PASS (live E2E)

Test: `src-tauri/tests/live_review_e2e.rs::live_codex_hyperframes_generation_validation_preview_review_refinement_export`
(re-run on final source, `--ignored`, 154.92 s, 2026-12-21).

### Root cause of previous blocker

`/usr/bin/hyperframes` is the Electron desktop GUI (`/opt/hyperframes/HyperFrames`); the installed
HyperFrames package also provides the official headless CLI wrapper at
`~/.config/HyperFrames/agent-cli/bin/hyperframes` (v0.10.28, invoking the desktop-bundled Node
runtime + `~/.config/HyperFrames/runtimes/cli/hyperframes.mjs`). FrameBridge's engine detection only
searched `PATH`, project `node_modules/.bin` and `FRAMEBRIDGE_HYPERFRAMES_CLI`, none of which
included the agent-cli directory. The GUI binary stayed untouched; detection was fixed to check the
official wrapper and add `.config/HyperFrames/agent-cli/bin` to the enriched child PATH
(`src-tauri/src/engines/hyperframes.rs`, `src-tauri/src/paths.rs`). Unit regression
`bundled_agent_cli_wrapper_is_discovered_outside_gui_launcher` PASS. Detection now reports:
`cliPath=/home/tho/.config/HyperFrames/agent-cli/bin/hyperframes`, `version=0.10.28`,
`studioGuiPath=/usr/bin/hyperframes`.

### Live E2E evidence

Evidence JSON: `docs/verification/v1.3.0/live-hyperframes-generation-review-refinement.json`.
Artifacts: `hyperframes-live-draft.mp4`, `hyperframes-live-refined-draft.mp4`,
`hyperframes-live-refined-final.mp4`, initial/reviewed/refined contact sheets, compare before/after
JPEGs.

1. **AI generation**: Codex `gpt-6.2-sol` `TaskMode::Generate` wrote `index.html` (from the
   HyperFrames starter) with pinned local GSAP, 2 s 640×360 24 fps magenta composition
   (`#FF00FF` background, `#E0A020` rectangle, white `FRAMEBRIDGE` title).
2. **Validation**: `HyperFramesAdapter::validate_project` → real `hyperframes lint` passed, 0
   errors/warnings; `inspect_composition` = 640×360, 24 fps, 2.0 s.
3. **Draft render**: real `render_project_blocking("draft")` artifact
   `srender_5032b64eee324793b0d266ba2fa9e4a5`, 2.0 s H.264 MP4; `inspect_composition` exposes the
   latest output for preview.
4. **Preview**: final packaged AppImage launched via direct FUSE rendered the real HyperFrames output
   in Video Studio preview (frames decoded, non-black; seek moved UI timecode to 00:01.04/00:02.00).
5. **Actual multimodal review**: Codex received 1 contact sheet + 6 real JPEG frames via `-i`;
   `visual_review_status=multimodal_completed`; description: “all six standalone frames show a vivid
   magenta background, a solid mustard-gold rectangle near the upper-left corner, and a bold white
   uppercase framebridge title centered horizontally in the lower portion… all six contact-sheet
   tiles show the same layout…” (7 attachments, 2 reviewer findings).
6. **Agent source refinement**: autonomous `run_studio_refinement_controller`
   (`auto_fix_technical`) → Codex `TaskMode::Edit` changed `index.html` background `#FF00FF` →
   `#D651D6`; source diff captured; post-edit HyperFrames lint passed; draft re-rendered; technical
   after-review measured mean HSV saturation **0.9553 → 0.7061**.
7. **Verification**: targeted `rendered_saturation` + reviewer finding resolved
   (`remainingKeys=[]`), `objectiveVerified=true`, `improvementDetected=true`; refinement accepted
   (controller stopped at `iteration_limit_reached`, 1 iteration, status `accepted`).
8. **Before/after comparison**: `studio.compare_renders` at 1.0 s → mean absolute pixel diff
   **37.258/255**, max channel diff 107, **91.8%** pixels changed; before/after JPEGs saved.
9. **Final MP4 export**: 2.0 s, 640×360, 24 fps, H.264, 10,223 B; saved.
10. **Revert**: `revert_studio_refinement` restored the generated source byte-identically.

### Packaged-binary verification

Final AppImage `--studio-exec` (no `FRAMEBRIDGE_HYPERFRAMES_CLI`): `studio.get_engine_capabilities`
detected the wrapper v0.10.28; `studio.validate_composition` returned valid with
`HyperFrames lint passed.`; `studio.request_draft_render` produced a real playable MP4. Evidence:
`docs/verification/final/fuse-hyperframes-preview/fuse-hyperframes-report.json`.

### Other agents

OpenCode 2.6.5 and Antigravity 1.6.1 also completed live HyperFrames generation → validation →
draft render through the live harness (see `docs/RELEASE_VERIFICATION.md` agent matrix; OpenCode's
output kept the 10 s starter duration instead of the requested 5 s, which failed the harness's
duration assertion while app validation/render succeeded). Refinement/multimodal live runs were
performed with Codex; other agents' refinement remains UNVERIFIED.
