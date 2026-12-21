# Multimodal Agent Verification (`v1.3.0`)

## Live verification matrix

| Agent / transport | Model | Capability detection | Live check | Status |
| --- | --- | --- | --- | --- |
| Codex CLI | `gpt-6.2-sol` | `imageInput=true`, `imageDelivery=image_attachments`, `modelImageSupport=supported` (heuristic family), source `heuristic`, `liveVerified=false` in static detection | Direct image probe; NLE live multimodal review/refine; RAEA live multimodal review/refine | **PASS** |
| OpenCode CLI | `google/gemini-3.1-flash-lite` | `imageInput=true` (opencode `-f` + gemini vision heuristic) | Provider returned 401 invalid API key | **BLOCKED** (provider auth) |
| OpenCode CLI | `openrouter/google/gemini-2.5-flash-lite` | `imageInput=true` | Provider returned 402 in-flight credit budget exhausted | **BLOCKED** (provider quota) |
| Fake Codex protocol fixture (NLE) | — | Codex `-i` flags verified in logged args pointing to real JPEG attachments | Structured JSON review parsed, `multimodal_completed`, 1 finding | **PASS** (protocol fixture, not live model) |
| Fake Codex protocol fixture (Studio) | — | same for real RAEA-style artifact frames; `deepseek-v3` refused without `allow_text_only` | Structured review stored, attachments verified JPEG magic | **PASS** (protocol fixture) |
| Text-only model detection | `deepseek/deepseek-v3`, unknown model | `image_input=false`, `model_image_support=unsupported|unknown` | Unit tests + `VISUAL_REVIEW_UNAVAILABLE` refusal tests | **PASS** |

## Evidence chain for live Codex

- `run_cli_review` builds Codex command via existing `codex.rs` adapter: `exec -C <project_dir> --sandbox read-only --json --skip-git-repo-check [-m model] -i <attachment>... -- <prompt>`.
- `measurements.visualReview.attachmentsSent` lists real JPEG paths; each was read and verified to begin with JPEG SOI `FF D8`.
- Fixture process in protocol test logged its argv confirming `-i` and attachment path; live Codex response accurately described randomized colours/positions and clipping that existed only in the rendered pixels.
- Reports record `reviewer_profile_id`, `reviewer_model_id`, `visual_review_status`, prompt byte size, raw response preview and limitations; confidence remains `null`; static capability `liveVerified` remains false (evidence lives in verification docs, not self-asserted capability).

## Capability API

- `agent_model_capabilities(profile_id, model_id)` (Tauri command) returns `ModelModalityCapability`.
- `nle_review_capabilities` and `studio_review_capabilities` return domain capabilities + optional selected model capability.
- `model-capabilities.json` override format documented in `modality.rs`; overrides cannot fabricate image transport for adapters that do not send attachments.
- Custom CLI manifest (`AdapterOptions.attachmentArgs`) is optional/backward-compatible; custom CLI agents without it are reported as `file_references_only`.

## Limitations

- Only Codex CLI was live-verified with a vision model in this session; other providers remain UNVERIFIED or BLOCKED and are not advertised as live-capable.
- Video/audio model inputs are detected fields but no adapter currently transports video/audio model inputs; effective `video_input`/`audio_input` are false unless explicitly overridden and adapter transport exists.

## Final stabilization update (pass 2)

Codex multimodal real-image review is verified on final source for NLE, RAEA and HyperFrames (154.92 s HyperFrames live E2E with 7 real JPEG attachments). Earlier OpenCode 401/402 rows were an earlier model attempt; OpenCode 2.6.5 live chat/resume and HyperFrames generation PASS now, but its multimodal review/refinement remains UNVERIFIED. See `RELEASE_VERIFICATION.md` agent matrix.
