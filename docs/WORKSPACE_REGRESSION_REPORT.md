# Workspace Regression Report (`v1.3.0`)

## 1. Automated regression

- Rust default suite (final stabilization pass 2): **91 passed, 0 failed, 7 ignored** (61 lib unit tests incl. HyperFrames wrapper detection + 1 main + 5 e2e_acceptance + 1 media_pipeline_regression + 1 media_transport + 11 nle_advanced_contract + 3 nle_agent_onboarding + 1 nle_e2e_acceptance + 6 nle_release_e2e + 1 pty_stream). Live review tests executed separately: 3 passed (NLE, RAEA, HyperFrames); 4 historical live tests exercised separately as recorded in `FULL_APPLICATION_REGRESSION.md`.
- Frontend Vitest: **13 files / 29 tests passed**, including new NLE review EN/VI translation parity and review workspace isolation tests.
- `pnpm typecheck` and `pnpm build` pass; lazy chunks: `ReviewPanel` 28.26 kB (7.50 kB gzip), `StudioReviewPanel` 33.89 kB (8.97 kB gzip), `VideoEditorWorkspace` 142.68 kB (41.32 kB gzip), main bundle 348.43 kB (106.38 kB gzip; +2.4 kB vs v1.2 main).
- Release metadata test updated to `1.3.0` and verifies application ID/binary and metainfo history (`1.3.0`, `1.2.0`, `1.1.0`, `1.0.0`).

## 2. Native package smoke (extracted DEB 1.3.0, isolated XDG, Xephyr + metacity)

Evidence: `docs/verification/v1.3.0/native-package/native-review-report.json` + 7 screenshots.

| Check | Result |
| --- | --- |
| Window mapped / backend setup | 110 ms mapped; backend init ~124–143 ms (log) |
| Project list + seeded project loaded in Video Studio | PASS (`studio_project_loaded=true`) |
| Studio `AI Review & Auto-Refine` panel opens from preview toolbar | PASS (`studio_review_panel_opened=true`, OCR sample contains capability honesty note) |
| Dashboard tab loads | PASS |
| Script Studio tab loads | PASS |
| Video Editor lazy runtime initialized only after opening tab | PASS |
| NLE `AI Review & Self-Refinement` panel opens | PASS |
| EN→VI switch while NLE panel open | PASS (`nle_review_panel_vi_opened=true`; OCR accents stripped but Vietnamese labels visible) |
| Graceful close / exit code / log panic scan | PASS (`exit_code=0`, no panic) |

## 3. Preserved workspaces / isolation

- Production Hub, Script Studio, Video Studio, HyperFrames, RAEA, Mech Pixel, Universal Agent Manager, custom adapters, model discovery, skill registry, terminal, project storage and existing render engines remain in place; no schema/table renames; main DB migration v3 is additive and backs up pre-v3 database.
- NLE review is exclusive to the Video Editor workspace and uses its own isolated DB/cache/project files; Studio review never invokes NLE timeline transactions (`scripts/review-isolation.test.mjs` asserts source isolation).
- Studio review integration with HyperFrames/RAEA is explicit (user action), not automatic in existing generation chat; ordinary chat gets no review tool context injection.
- Disable switch behavior (`FRAMEBRIDGE_DISABLE_VIDEO_EDITOR=1`) was verified in v1.2; not re-executed natively in v1.3 (runtime code path unchanged) — **UNVERIFIED this session** (prior v1.2 evidence preserved).
- AppImage FUSE was not tested; AppImage was verified via `APPIMAGE_EXTRACT_AND_RUN=1` CLI + version/tool checks. System-wide apt/dnf install/upgrade not performed (no authorized sudo); extracted DEB/RPM package payloads verified.

## 4. Known issues / workarounds

- Debug builds load Vite dev server on :1420 (Tauri devUrl); release/packaged binaries embed `dist/`. Native verification used the release DEB binary.
- RAEA writes `review/` output beside source during render; source snapshot collector now excludes `review` (and `.raea`, `.hyperframes`) so artifacts are not misclassified as source changes (regression found during live test and fixed).
- HyperFrames headless render CLI **recovered** in final stabilization pass 2 (auto-detected `~/.config/HyperFrames/agent-cli/bin/hyperframes` v0.10.28) → live HyperFrames render/review/refine **PASS** (154.92 s).

## Final optimized package regression note

Extracted DEB, extracted RPM and pruned AppImage each independently passed native smoke (project load, Studio AI Review panel, Dashboard, Script Studio, NLE lazy init + AI Review panel, EN/VI switch, graceful exit, no panic). Pruned AppImage additionally passed native H.264/AAC playback (decoded pixels changed, no GStreamer errors). Full details in `verification/final/` and `PACKAGE_SIZE_OPTIMIZATION.md`.

## Final stabilization update (pass 2)

- HyperFrames headless CLI wrapper is auto-detected; live HyperFrames generation/validation/draft render/multimodal review/refinement/comparison/final export PASS.
- Final AppImage native multimedia matrix PASS (13 video formats/containers, 5 audio-only, preview/seek/audio stream); desktop metadata canonical (`io.framebridge.ruststudio.desktop`), launcher and FUSE direct launch PASS; final package sizes/checksums in `RELEASE_VERIFICATION.md`.
