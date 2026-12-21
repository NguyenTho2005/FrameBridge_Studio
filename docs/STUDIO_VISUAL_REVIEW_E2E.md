# Video Studio (HyperFrames / RAEA) Visual Review E2E (`v1.3.0`)

## Implemented architecture

- Render artifact registry (`studio_render_artifacts`) automatically populated by `RenderManager` on every render start/update and by the synchronous CLI render helper. Artifacts store engine, quality, job id, output path, source revision id/digest, status.
- Source-only revision snapshots (`studio_source_revisions`) in `<data_dir>/studio-review/projects/<id>/revisions/<rev>/source`, manifest with file hashes/sizes. Media binaries, node_modules, `.git`, build outputs, RAEA `review/` output and `.raea/.hyperframes` are excluded. Unified diffs via `git diff --no-index` (fallback hash/size description when git absent).
- Observation engine (`studio_review/observe.rs`): real frames at timestamp, frame sequences, scene-aware contact sheets (FFmpeg scene-cut detection + anchors), segments (≤30 s), frame comparison across artifacts, metadata; every `StudioObservation` includes project id, engine id, source revision/digest, render job/artifact id, timestamp, resolution, frame dimensions, observation type, capture status, source, SHA-256, stale flag (source changed since render).
- Technical analysis (`analysis.rs`): video metadata via ffprobe, scene timing, rendered visual stats/black frames/saturation/highlight/shadow clipping/contrast, audio PCM peak/RMS/clipping/silence/loudness/balance, consecutive-frame motion/freezes (scene cuts excluded from abrupt-jump findings), OCR edge-touching text via tesseract, and existing engine `validate_project`.
- Reviewer adapter (`run_studio_agent_review`): same honest capability detection as NLE; real rendered frames attached through verified transport only; structured `StudioQualityReport` 1.0 stored in SQLite.
- 32 `studio.*` tools exposed via Tauri commands, CLI `--studio-tools/--studio-exec/--studio-capabilities/--studio-skill`, and contextual Video Studio prompt injection.
- UI: lazy-loaded `StudioReviewPanel` with `AI Review` button near preview actions, real observation thumbnails/contact sheet, findings with seek, reviewer/coding agent/model selectors, capability honesty indicator, budget, plan instructions, refinement verification, source diff, before/after side-by-side & split comparison, history, undo/accept, EN/VI.

## Verification results

| Check | Status | Evidence |
| --- | --- | --- |
| Registry: 32 studio tools, capabilities schema 1.0, no partial render claim | PASS | `studio_review::tests::studio_tool_registry_and_custom_engine_artifact_registration` |
| Artifact registration links render to source snapshot; media binaries excluded | PASS | same test + live RAEA test |
| Real frame/contact-sheet extraction + invalid timestamp rejection + stale labeling | PASS | `studio_technical_review_observes_real_rendered_fixture_and_rejects_stale_or_invalid` |
| Technical defects: black frame, saturation, audio clipping/loudness, source validation | PASS | above real FFmpeg fixture test |
| Reviewer image delivery protocol fixture + text-only refusal | PASS | `studio_multimodal_reviewer_fixture_receives_real_frames_and_text_only_is_refused` |
| Full source refinement with fake coding agent: edit → diff → validation → draft render → verify → accept → revert → manual-edit conflict | PASS | `studio_refinement_agent_edit_validate_render_verify_accept_revert_and_conflict` |
| Native panel opens in final DEB/RPM/AppImage packages | PASS | `docs/verification/final/native-{deb,rpm,appimage}/02-studio-review-panel-en-dark.png` + OCR reports |
| Live RAEA review + refinement | **PASS** (final source: saturation 0.9439→0.6825, all targets resolved) | `RAEA_SELF_REFINEMENT.md` |
| Live HyperFrames render/review/refinement | **PASS** (final stabilization pass 2) | `HYPERFRAMES_SELF_REFINEMENT.md`; headless CLI wrapper auto-detected, live Codex E2E PASS |

## Notes

- `StudioReviewPanel` supports `Review Draft`, `Review Current Preview`, `Review Scene`, `Review Final Export`, `Multimodal Review`, `Create Refinement Plan`, `Improve Video`, `Auto-Refine`, `Compare Revisions`, `Show Source Diff`, `Undo Refinement`, `Accept Result`, `Stop`.
- `Generate + Review + Refine` automatic continuation is not wired into ordinary chat; users invoke explicit Improve/Auto-Refine actions after generation. This is a scope limitation, reported honestly.

## Final stabilization update (pass 2)

| Live HyperFrames render/review/refinement | **PASS** | `HYPERFRAMES_SELF_REFINEMENT.md`; live Codex E2E 154.92 s; packaged AppImage `--studio-exec` validation/draft render PASS |

Final AppImage includes restored HEVC/AV1/ProRes GStreamer decoders and canonical desktop/metainfo metadata; all final package and native checks are in `RELEASE_VERIFICATION.md`.
