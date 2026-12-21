# AI Visual Review Verification (`v1.3.0`)

## 1. Live multimodal NLE review — PASS

- **Agent/model:** Codex CLI (`adapter_kind=codex`), model `gpt-6.2-sol`, capability detection: vision-family heuristic + verified Codex image transport (`-i`), `liveVerified=false` in static detection (live evidence below), `imageInput=true`, `imageDelivery=image_attachments`.
- **Test:** `src-tauri/tests/live_review_e2e.rs::live_codex_nle_visual_review_and_self_refinement` (run with `--ignored`).
- **Fixture:** randomized at runtime (palette + quadrant chosen by UUID bytes; ground truth never placed in prompt, filenames or metadata). Result: background `0x2D7A4A` (green), shape `0xE04A8A` (pink) at lower-left (x=50,y=190), white title `LIVE REVIEW TITLE` at font 92 x=0.38 (clipped at right edge).
- **Actual rendered frames:** 1 contact sheet + 5 individual frames extracted from the low-res timeline preview via FFmpeg, passed to Codex with `-i <path>`; all attachments verified as real JPEG files (magic `FF D8`) and present in report `measurements.visualReview.attachmentsSent`.
- **Model visual description (verbatim):** “all six sampled frames show a solid dark green background with a bright pink rectangle in the lower-left area. a two-line white title with a dark outline and shadow overlays the background in the upper-right area. the title and rectangle do not overlap. the right edge of the frame cuts off the title.”
- **Ground-truth checks:** background color recognized = true; shape/position recognized = true; readability/clipping recognized = true.
- **Structured reviewer findings:** returned and stored with `source=reviewer_visual`, `confidence=null`, classification/evidence/suggested correction preserved. Report `visual_review_status=multimodal_completed`; report revision matched timeline revision.
- **Evidence:** `docs/verification/v1.3.0/live-nle-review-refinement.json`, `nle-live-observed-frame.jpg`, `nle-live-contact-sheet.jpg`, `nle-live-before-refinement.jpg`, `nle-live-after-refinement.jpg`, `nle-live-refined-export.mp4`.

## 2. Technical visual defect fixture — PASS

- Generated real FFmpeg fixture (teal background, loud clipped sine audio, white title font 90 x=0.42, rectangle mask feather 0, colour saturation grade 1.9, audio volume 3.0).
- Real technical review detected: `text_safe_area:t1` (major), `mask_feather:v1:m1` (minor), `color_excessive:v1:saturation` (minor), `audio_clipping` (major/mixed WAV PCM), `audio_loudness`, `audio_envelope`; rendered frames analyzed (contact sheet + frames), real WAV observation stored. All confidence values null; no heuristic rating generated.
- Source revision change invalidated cache: new capture used new revision directory and new observation id; observation from old source/render is explicitly labelled `stale=true` (Studio) and NLE cache keys embed revision+digest.
- Out-of-range timestamps rejected; invalid artifact paths rejected (`artifact_data_url` containment); MCP/CLI review tools exposed (29 `review.*` tools).
- Tests: `video_editor::review::tests::*` (6 tests, all pass) and `studio_review::tests::*` (4 tests, all pass).

## 3. Studio (HyperFrames/RAEA) visual review — mixed

| Engine | Status | Evidence |
| --- | --- | --- |
| RAEA | **PASS** live | Live Codex review of real RAEA draft render (`compositions/main.tsx` magenta fixture). Description: “a solid, vivid magenta background fills the frame. a mustard-gold horizontal rectangle sits near the upper left, above the bold white uppercase title ‘framebridge review.’ … layout appears unchanged across all six standalone frames and the six contact-sheet tiles.” 1 contact sheet + 5 frames attached and verified real JPEGs; structured findings stored; `visual_review_status=multimodal_completed`. Evidence: `docs/verification/v1.3.0/live-raea-studio-review-refinement.json`, `raea-live-*.jpg`. |
| HyperFrames | **PASS** (final stabilization pass 2) | Official desktop-bundled headless CLI wrapper `~/.config/HyperFrames/agent-cli/bin/hyperframes` v0.10.28 auto-detected; live Codex generation → lint validation → draft render → preview → multimodal review → source refinement → comparison → final MP4 → revert PASS (154.92 s). See `HYPERFRAMES_SELF_REFINEMENT.md`. |

## 4. Text-only and unavailable-model honesty — PASS

- `modality::tests::text_only_models_never_claim_image_input`: `deepseek/deepseek-v3` → `model_image_support=unsupported`, `image_input=false`; unknown model → `unknown`, `image_input=false`.
- `modality::tests::adapters_without_attachment_flags_report_file_references_only`: Claude/Gemini adapters without attachment flags report `file_references_only`; only real transport adapters report `image_attachments`.
- Both NLE and Studio reviewer entry points return `VISUAL_REVIEW_UNAVAILABLE` for non-vision-capable/unsupported configurations unless `allow_text_only` is explicitly enabled; text-only reports are labelled `technical_text_only` and never `multimodal_completed`.
- Protocol fixture tests (`fake-codex.sh`) verified actual `-i` image args pointing to real JPEGs for both NLE (`multimodal_adapter_fixture_proves_real_image_delivery_and_structured_findings`) and Studio (`studio_multimodal_reviewer_fixture_receives_real_frames_and_text_only_is_refused`), including refusal of `deepseek-v3` for Studio.
- Live provider probes: OpenCode `google/gemini-3.1-flash-lite` returned HTTP 401 (`API key not valid`); OpenRouter `openrouter/google/gemini-2.5-flash-lite` returned HTTP 402 (in-flight credit budget exhausted). Both are reported **BLOCKED**, not model failures of FrameBridge.

## Final optimized release note (`v1.3.0` RC)

Live Codex NLE visual review was re-run on the final optimized source (18.5 s, PASS; fresh randomized green background / orange rectangle / clipped title recognized with real JPEG attachments). Package optimization (Rust opt-level z, AppImage GStreamer subset pruning) does not alter this code path; final package native smokes and pruned AppImage playback verified separately. See `PACKAGE_SIZE_OPTIMIZATION.md` and `verification/final/`.

## Final stabilization update (pass 2)

HyperFrames headless CLI was recovered (`~/.config/HyperFrames/agent-cli/bin/hyperframes` v0.10.28); live HyperFrames multimodal review/refinement E2E PASS (see `HYPERFRAMES_SELF_REFINEMENT.md` and `docs/verification/v1.3.0/live-hyperframes-generation-review-refinement.json`). NLE and RAEA live Codex review/refinement were re-run on final source and PASS (16.28 s / 142.16 s). Older OpenCode 401/402 notes above refer to an earlier provider/model attempt; OpenCode 2.6.5 chat/resume now PASS via its configured free model (see `RELEASE_VERIFICATION.md` agent matrix).
