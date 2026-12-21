# FrameBridge Studio `v1.3.0` — AI Visual Review & Self-Refinement Architecture

## 1. Two isolated review domains

| Domain | Backend module | Storage | Mutation path |
| --- | --- | --- | --- |
| NLE Video Editor | `src-tauri/src/video_editor/review/` (`mod`, `observe`, `inspect`, `refine`, `agent_review`) | `video-editor/nle.db` + lightweight JSON reports/plans/refinements in the NLE project folder; review preview cache under `<cache>/framebridge-rust-studio/video-editor/reviews/<project>/rev<rev>-<digest>/` | Existing validated `EditorTransaction` API only (`commit_transaction` / `preview_transaction`); no direct SQLite writes |
| Video Studio (HyperFrames / RAEA) | `src-tauri/src/studio_review/` (`mod`, `sources`, `observe`, `analysis`, `refine`, `tools`) | Main SQLite schema v3 additive tables (`studio_render_artifacts`, `studio_source_revisions`, `studio_review_reports`, `studio_refinements`) + source-only snapshots under `<data_dir>/studio-review/` | Existing configured coding-agent bridge edits project text/source files inside the authorized project directory; engine validation and existing render pipeline are re-used. **No NLE timeline commands are ever applied to code-to-video projects.** |

Shared helpers (`ffmpeg` extraction, SHA-256, pixel statistics, audio PCM stats, image decoding) are reused across domains as engine-independent services; no duplicate video renderer/compositor exists.

## 2. NLE review flow

1. `review.run_technical_review` renders the current timeline through the existing single-FFmpeg timeline composer (`build_ffmpeg_command_args`, now range-aware) into a bounded low-resolution preview (max edge budget, default 480, and a lossless mixed-timeline WAV when audio exists). Cache keys include project revision + timeline JSON + asset paths/sizes/mtimes; stale frames are never returned and are explicitly labelled if an artifact is older than the working state.
2. `observe.rs` extracts real JPEG frames/contact sheets/segments from the rendered preview; every `Observation` carries `projectId`, `timelineRevision`, `timestampUs`, resolution, frame dimensions, preview quality, rendering status, observation source, SHA-256 and cache/stale flags.
3. `inspect.rs` runs objective checks: missing media, timeline gaps/overlaps, aspect mismatch, text layout safe areas, subtitle timing/overflow/overlap, mask feather/bounds, effect/colour extreme values, keyframe hold/abruptness, speed-curve jumps, rendered black frames/exposure/saturation/clipping, PCM audio peak/RMS/clipping/silence/loudness/envelope/balance, consecutive-frame motion differences, and OCR (tesseract when installed). `confidence` is always `null`; no aesthetic score is fabricated.
4. Multimodal reviewer (`agent_review.rs`) uses existing Universal Agent Manager profiles. Images are attached only through adapters that actually forward flags (OpenCode `-f`, Codex `-i`, xKiro `--attach`, custom CLI `attachmentArgs`). Text-only models receive measurements only and never claim visual inspection.
5. Refinement plans (`refine.rs`) select objective open findings with proposed operations, combine/dedupe operations, reject non-allowlisted/destructive ops, validate via `preview_transaction(policy=AllowRoutine)`, guard against revision conflicts and identical-plan oscillation, apply with a pre-refinement checkpoint, then re-render and verify targeted keys plus metric checks and rendered pixel changes.
6. Tools: 29 `review.*` tools exposed through `editor.*` registry, `--nle-tools/--nle-exec/--nle-capabilities/--nle-skill/--nle-mcp`, and contextual skill routing (review tools excluded from ordinary chat).
7. UI: lazy-loaded `src/features/video-editor/review/ReviewPanel.tsx` (collapsible drawer) with modes, reviewer profile/model, budget, real observation thumbnails, severity filter, click-to-seek, plan diff/apply, verification checks, before/after side-by-side and split comparison, history, revert/accept, EN/VI, light/dark/system tokens.

## 3. Video Studio review flow

1. Every render through `RenderManager` (and the synchronous CLI render helper) registers a `studio_render_artifacts` row keyed to a lightweight source-only snapshot (`studio_source_revisions`). Snapshots include UTF-8 source/config files ≤1 MiB (total ≤8 MiB, ≤600 files) and exclude media binaries, `node_modules`, `.git`, `out`, `dist`, `renders`, `artifacts`, `review` (RAEA render output), `.raea`, `.hyperframes`, build caches.
2. Observations are extracted directly from the registered rendered MP4 (no placeholders). Scene-aware sampling uses FFmpeg scene detection plus opening/mid/closing anchors and budget limits.
3. `inspect_render` measures video metadata, scene timing, rendered visual stats/black frames/saturation/clipping, audio PCM/loudness/clipping/balance, consecutive-frame motion, OCR edge-touching text, and runs the existing engine adapter `validate_project` (HyperFrames GSAP integrity/RAEA check). Reports are labelled `technical_only` until a real multimodal reviewer completes.
4. Refinement (`refine.rs`): source conflict check → coding-agent edit (engine-aware prompt with pinned GSAP rules for HyperFrames or RAEA structure rules + selected skill context) → new source-only snapshot + unified diff → existing engine validation → draft render through `RenderManager` → after technical review (and optional multimodal reviewer) → targeted key/metric verification → accept / revert. Bounded controller enforces iteration/agent-call/runtime budgets, stops on partial improvement for user review and auto-restores failed/validation-failed/no-improvement revisions.
5. Tools: 32 `studio.*` tools through CLI `--studio-tools/--studio-exec/--studio-capabilities/--studio-skill` and Tauri commands; contextual tool summary is injected for Video Studio review/refine prompts and omitted for ordinary chat.
6. UI: lazy-loaded `src/components/studio/StudioReviewPanel.tsx` opened from a compact `AI Review` button near preview/render controls; shows real frames, reviewer/coding agent/model selectors, capability status, findings, source diff, before/after compare, history, undo/accept, budget, EN/VI.

## 4. Multimodal capability detection (`src-tauri/src/modality.rs`)

`ModelModalityCapability` reports text/image/multiple images/video/audio/tool-calling/structured-output/local-file-attachments/context limits and separates model-side hints (`supported|unsupported|unknown`) from adapter delivery (`image_attachments|file_references_only|none`). Effective `imageInput` requires a verified adapter transport **and** a known vision model family or an explicit `model-capabilities.json` override; overrides cannot fabricate missing adapter transport. `liveVerified` stays false in detection and is only evidence-backed in verification reports.

## 5. Budgets, caching, resource cleanup

Default NLE budget: 2 refinement passes, 18 sampled frames, 480 px preview edge, 180 s runtime, 256 MiB temp quota; Studio: 2 iterations, 4 agent calls, 18 frames, 480 px, 600 s, 512 MiB. NLE review cache prunes oldest content-addressed revision directories beyond the configured quota. Preview verification frames are small JPEGs; no uncompressed video is sent through IPC (UI receives small base64 JPEG data URLs only; agents receive file paths). Review workers are created only per invocation and media/image buffers are dropped after analysis.

## 6. Known limitations

- No partial composition/preview re-render is claimed for HyperFrames/RAEA; refinements use the installed engine's full draft render.
- NLE typography safe-area findings use timeline text layout metrics (not OCR); Studio OCR depends on local `tesseract`.
- Confidence values are `null`; no calibrated confidence source exists. Reviewer findings are labelled subjective/heuristic unless evidence supports objective classification.
- HyperFrames live render could not be executed in this verification environment (headless CLI unavailable); see `HYPERFRAMES_SELF_REFINEMENT.md`.
- "Generate + Review + Refine" is exposed as explicit Review/Improve/Auto-Refine actions; automatic post-generation continuation is not wired into ordinary chat.
