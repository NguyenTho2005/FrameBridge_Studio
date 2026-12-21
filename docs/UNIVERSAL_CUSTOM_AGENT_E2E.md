# Universal Custom Agent E2E Report (`v1.2.0`)

## Objective
Verify that previously unknown compatible custom agents can be discovered/configured, receive the auto-generated Video Editor skill automatically, pass read + reversible-edit onboarding probes, and mutate real NLE timelines without recompiling FrameBridge.

## Test Evidence

1. **Unknown Custom CLI Adapter (`nle_agent_onboarding::unknown_custom_test_adapter_auto_onboards_and_edits_without_recompilation`)**: **`PASS`**
   - Created a brand-new runtime Python executable (`custom_cli`) with zero hardcoded knowledge in FrameBridge source code.
   - `detect_agent_editing_protocols` honestly selected `structured_json_plan` and reported `model_discovery_supported: false` and `structured_plan_editing_supported: true`.
   - `run_agent_onboarding_test` created a disposable `__nle_onboarding_test_<uuid>` project, verified Step 4 (`read_project`: `PASS`) and Step 5 (`reversible_edit` + checkpoint rollback: `PASS`, `rollback_verified: true`), and removed the disposable project cleanly via RAII drop guard.
   - A follow-up persistent edit mutated a real NLE project (`rev 1 → 2`, `9:16` aspect, `cinematic` color filter, Vietnamese captions) and persisted across reopen.
2. **Controlled Loopback Custom HTTP Agent (`nle_release_e2e::e2e_custom_agent_protocols_and_skill_routing`)**: **`PASS`**
   - Local OpenAI-compatible HTTP endpoint registered as `custom_http`.
   - Protocol selector chose `http`; Step 4 (`read_project`) and Step 5 (`reversible_edit` + rollback) both passed over real TCP loopback.
3. **CLI Bridge & MCP Server on Packaged AppImage**: **`PASS`**
   - `APPIMAGE_EXTRACT_AND_RUN=1 ./dist-packages/framebridge-rust-studio_1.2.0_amd64.AppImage --nle-tools` → `exit 0`, **91** live `editor.*` tool definitions.
   - `--nle-capabilities` → `exit 0`, `schemaVersion: "1.0"`.
   - `--nle-skill minimal` → `exit 0`, `2,464` characters.
   - `mcp::handle_mcp_request` verified `initialize`, `tools/list` (91 tools), and `tools/call` for `editor.get_capability_registry` and `editor.get_editor_skill`.
4. **Live External CLI (`codex`)**: **`PASS`** — see [`docs/AI_TIMELINE_EDITING_E2E.md`](file:///home/tho/VIDEO-EDITOR/FrameBridge_studio/docs/AI_TIMELINE_EDITING_E2E.md).
5. **Compatibility Wizard UI**: **`PASS`** — 6-step wizard (`AgentCompatibilityWizard.tsx`) supports Detected CLIs, Custom CLI, and Custom HTTP, persists via existing `save_agent_profile` (no duplicate store).
