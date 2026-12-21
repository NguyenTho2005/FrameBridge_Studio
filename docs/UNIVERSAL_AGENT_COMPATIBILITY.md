# Universal Agent & Multimodal Compatibility (`v1.3.0`)

## 1. Adapter image-delivery matrix (from actual command builders)

| Adapter | Image attachment transport | Effective image input condition |
| --- | --- | --- |
| OpenCode (`opencode`) | Yes — `-f <path>` per attachment | known vision model family or explicit override + live verification recommended |
| Codex CLI (`codex`) | Yes — `-i <path>` for PNG/JPG/JPEG/WEBP | same; **live verified in v1.3** (`gpt-6.2-sol`) |
| xKiro Code (`xkiro`) | Yes — `--attach <path>` | heuristic only in v1.3 (not live tested) |
| Custom CLI (`custom_cli`) | Yes when manifest declares `attachmentArgs` containing `{attachment}` (e.g. `["--image","{attachment}"]`); otherwise file references only | explicit override needed for unknown model |
| Claude Code / Gemini / Agy / custom RPC/HTTP/PTY | No verified image attachment flag in current adapter builders → `file_references_only` | never claims image delivery; text-only review requires explicit `allow_text_only` |

`src-tauri/src/modality.rs` exposes `ModelModalityCapability` (text, image, multiple images, video, audio, tool calling, structured output, local file attachments, context window, media limits, model-side support, delivery, source, liveVerified, notes). It is returned by `agent_model_capabilities`, `nle_review_capabilities`, `studio_review_capabilities` and `studio.get_capabilities`. Explicit overrides live in `<data_dir>/model-capabilities.json`; an override cannot enable image input when the adapter lacks verified transport.

## 2. Live external agent verification (this session)

| Agent | Live status | Evidence / limitation |
| --- | --- | --- |
| Codex CLI (`/home/tho/.nvm/versions/node/v24.20.0/bin/codex`) | **PASS** | Direct image probe + NLE live review/refinement + RAEA live review/refinement; model `gpt-6.2-sol` authenticated via ChatGPT account; `-i` attachments received. |
| OpenCode CLI | Models discovered (`opencode models`); providers with configured keys present | Live `google/gemini-3.1-flash-lite` call returned HTTP 401 invalid API key; OpenRouter `gemini-2.5-flash-lite` returned HTTP 402 in-flight credit budget exhausted → live model call **BLOCKED** (provider quota/auth), adapter protocol tests PASS. |
| Antigravity / Gemini / Claude Code / xKiro | Profiles/discovery preserved; not live-tested in v1.3 | **UNVERIFIED** in this round (no live quota/auth claim); prior v1.2 evidence remains historical only. |
| Custom CLI / HTTP / RPC / MCP | Protocol fixture tests pass (`tests/live_review_e2e.rs` fixtures, `nle_release_e2e`, `nle_agent_onboarding`) | No recompilation needed for new custom agent manifests; `attachmentArgs` manifest extension is backward-compatible optional field. |

## 3. Tool/protocol discoverability

- NLE: `--nle-tools` / `--nle-capabilities` / `--nle-skill [minimal|contextual|full]` / `--nle-exec` / `--nle-mcp` (stdio JSON-RPC MCP). Skill generator produces tool docs from the live registry; contextual routing injects `review_*` categories only for review/quality/visual keywords or mode Review.
- Video Studio: `--studio-tools` (32 tools) / `--studio-exec` / `--studio-capabilities` / `--studio-skill`; `studio_review_prompt_context` injects review tools only for review/quality/edit-relevant prompts, empty for ordinary chat.
- Reviewer output schema is versioned (`QualityReport` 1.0 for NLE; `StudioQualityReport` 1.0 for Studio) with strict JSON extraction; invalid responses are recorded as `multimodal_failed`/`partial` with raw preview and limitations, never as success.
- No duplicate credential store: existing `SecretStore` and Universal Agent Manager profiles are reused unchanged.

## Final stabilization update (pass 2)

OpenCode 2.6.5 live chat/resume PASS on its configured free model (`opencode/nemotron-3.5-lightning-free`), catalog 591, and HyperFrames generation/validation/draft render PASS (10 s duration vs requested 5 s assertion FAIL); the earlier 401/402 result was model-specific. Codex and Antigravity live chat/resume and generation PASS; xKCode paid-plan entitlement BLOCKED; Claude signed out BLOCKED. Full matrix in `RELEASE_VERIFICATION.md`.
